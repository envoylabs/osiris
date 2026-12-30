//! `ris supervise`: the supervisor's process (D-238), and the way a ris
//! command starts another in the background.
//!
//! One supervisor lives for a project at a time, holding its lock
//! (`ris::status::supervisor_lock_file`); `ris up` starts it where none
//! is alive. It is the only thing that starts a seat's run, and records
//! the stop of a run whose process is gone. At each look it asks the
//! rules (`ris::supervise::plan`) what to do, does it, and waits until
//! the log moves or the plan's time to look again comes. Nothing is sent
//! to it: every command already writes to the log, and a write wakes it
//! (`ris::log_wait`).
//!
//! It keeps nothing the log does not hold, so it can be killed and
//! started again and carry on. It ends when another supervisor is
//! alive, when nothing is left that it could do until `ris up` (the
//! plan's `end`, `ris::supervise::Plan`), when the log cannot be read, or by handing
//! itself over to the installed ris (`ris::newer`) on meeting an event
//! of a kind it does not know, which then carries on from the log.

use std::ops::ControlFlow::{Break, Continue};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Instant;

use ris::log_wait::Moved;
use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::supervise::{Act, AfterMerge, Happened, Looks, Plan, Rule};
use ris_core::command::Command;
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName};
use ris_core::primitives::SupervisorEnd;

/// The arguments the supervisor is started with, and carries on with
/// when it hands itself over.
pub(crate) const ARGS: [&str; 1] = ["supervise"];

/// `ris supervise`: be the project's supervisor until the log cannot be
/// read or a newer ris takes over; at once where another supervisor is
/// alive. Handed over from the supervisor whose run started at event
/// `previous`, it first records that run's end: handed over, or, where
/// this build refuses the arguments it was handed (`unknown` among
/// them), the refusal, so that the run does not end with no record. The
/// handing build cannot record it: every append reads the log first
/// (`Project::run_after`), and the read fails on the event it does not
/// know.
pub(crate) fn supervise(
    p: &Project,
    actor: &Actor,
    handed_over: bool,
    previous: Option<u64>,
    unknown: &[String],
) -> Result<Output, CliError> {
    ris_core::command::require_seat_control(actor)?;
    let given = arguments_given(handed_over, previous, unknown);
    // The supervisor resumes its loop on hand-over, so its writes stand alone.
    if handed_over {
        p.run(&Command::SupervisorEnded {
            started: previous,
            reason: given.as_ref().err().map_or(SupervisorEnd::HandedOver, |e| {
                SupervisorEnd::Error(e.kind())
            }),
        })?;
    }
    given?;
    let lock = ris::status::supervisor_lock_file(p);
    let (started, result) = rounds(p, &lock, &|held, n| round(actor, held, &p.root, n));
    let ended = result.map_err(|error| handed_on(error, started));
    if let Some(reason) = end_record(&ended)
        && let Err(error) = p.run(&Command::SupervisorEnded { started, reason })
    {
        if ended.is_ok() {
            return Err(error);
        }
        eprintln!("supervisor: could not record exit {reason:?}: {error}");
    }
    let (text, why) = ended_said(&ended?);
    Ok(Output::of(
        text.to_owned(),
        &schema::Supervised {
            ended: why.to_owned(),
        },
    ))
}

/// Whether `ris supervise` takes the arguments it was given: a start
/// (`previous`) only where it was `handed_over`, and nothing this build
/// does not know (`unknown`).
fn arguments_given(
    handed_over: bool,
    previous: Option<u64>,
    unknown: &[String],
) -> Result<(), CliError> {
    if !unknown.is_empty() {
        return Err(CliError::refused(format_args!(
            "`ris supervise` was given {}, which this ris does not know\n  \
             next: `ris up` starts a supervisor with the arguments this ris gives",
            unknown.join(" ")
        )));
    }
    if previous.is_some() && !handed_over {
        return Err(CliError::refused(
            "`--started` is given only by a supervisor handing itself over, with `--handed-over`\n  \
             next: `ris up` starts a supervisor; `ris supervise` is not run by hand",
        ));
    }
    Ok(())
}

/// Take the supervisor's lock for a round and record the round's start
/// under it: the lock held and the start's place in the log, or nothing
/// where another supervisor holds the lock. Every round takes its lock
/// here, so each time the lock is taken the log holds a start for it,
/// later than the start of any supervisor that held the lock before, and
/// `ris::status` can tell the newest owner's end from an earlier one's.
/// The start is said on the supervisor's output too
/// (`ris::supervisor_out::start_line`), so that what it prints after can
/// be found by the start the log records.
fn round_lock(p: &Project, lock: &Path) -> Result<Option<(std::fs::File, u64)>, CliError> {
    std::fs::create_dir_all(p.runs_dir())?;
    let Some(held) = ris::lock::own(lock)? else {
        return Ok(None);
    };
    let (_, events) = p.run(&Command::SupervisorStarted)?;
    let started = events[0].seq;
    say(&ris::supervisor_out::start_line(
        started,
        ris::project::now_millis(),
    ));
    Ok(Some((held, started)))
}

/// A handover is recorded by the installed ris after exec succeeds: this build
/// cannot append to the newer log. A continuing round has no exit to record.
fn end_record(result: &Result<Round, CliError>) -> Option<SupervisorEnd> {
    match result {
        Ok(Round::Again) | Err(CliError::HandOver { .. }) => None,
        Ok(Round::Ended) => Some(SupervisorEnd::NothingLeft),
        Ok(Round::Another) => Some(SupervisorEnd::AnotherAlive),
        Err(error) => Some(SupervisorEnd::Error(error.kind())),
    }
}

/// The supervisor's rounds, each under a lock of its own ([`round_lock`])
/// and run by `round`, which is given the lock held and the round's
/// number from 0, until one does not end by carrying on: how that round
/// ended, with the start recorded for it, which is the start its end
/// cites; no start where the round took no lock.
fn rounds(
    p: &Project,
    lock: &Path,
    round: &dyn Fn(std::fs::File, u64) -> Result<Round, CliError>,
) -> (Option<u64>, Result<Round, CliError>) {
    ris::repeat::until_break(0, |n| {
        let ended = match round_lock(p, lock) {
            Ok(Some((held, started))) => (Some(started), round(held, n)),
            Ok(None) => (None, Ok(Round::Another)),
            Err(error) => (None, Err(error)),
        };
        match ended.1 {
            Ok(Round::Again) => Continue(n + 1),
            _ => Break(ended),
        }
    })
}

/// Why the supervisor ends when nothing is left for it, stated once for
/// both lines of [`ended_said`]: a macro and not a const, since `concat!`
/// takes only literals.
macro_rules! nothing_left {
    () => {
        "nothing is left that it could do until `ris up`"
    };
}

/// What the supervisor says as it ends, after a round that `ended`: the
/// line, and in JSON why.
fn ended_said(ended: &Round) -> (&'static str, &'static str) {
    match ended {
        Round::Another => (
            "supervisor: another is alive; this one ends",
            "another supervisor is alive",
        ),
        _ => (
            concat!("supervisor: ended: ", nothing_left!()),
            nothing_left!(),
        ),
    }
}

/// What round `n` of the supervisor's says once it owns the lock: that
/// the supervisor started, in the first round (0) only; a round after a
/// carry-on says nothing more.
fn owned_said(n: u64) -> Option<&'static str> {
    (n == 0).then_some("supervisor: started")
}

/// How a round of the supervisor's ended.
#[derive(Debug, PartialEq, Eq)]
enum Round {
    /// The last look found something to do: another round.
    Again,
    /// Nothing is left that it could do until `ris up`.
    Ended,
    /// Another supervisor holds the lock.
    Another,
}

/// Round `n`, the first (0) or one after a carry-on: with the lock held, look
/// at the project in `root` and act while there is something to do, then
/// the step after the looks ([`after_looks`]).
fn round(actor: &Actor, held: std::fs::File, root: &Path, n: u64) -> Result<Round, CliError> {
    if let Some(line) = owned_said(n) {
        say(line);
    }
    look_while_due(actor, root)?;
    after_looks(held, root, &last_look)
}

/// The step after the looks end: let go of `held`, the supervisor's
/// lock, and only then look once more at the project in `root` with
/// `look`, which says whether something is left to do. A `ris up` that
/// brought a seat up while the lock was held started no supervisor, and
/// wrote its event before it looked for one, so a look after the lock is
/// let go sees it.
fn after_looks(
    held: std::fs::File,
    root: &Path,
    look: &dyn Fn(&Path) -> Result<bool, CliError>,
) -> Result<Round, CliError> {
    ris::lock::let_go(held)?;
    if look(root)? {
        say("supervisor: there is more to do since it planned its end; it carries on");
        Ok(Round::Again)
    } else {
        Ok(Round::Ended)
    }
}

/// The supervisor's last look at the project in `root`: whether
/// something is left that it could do.
fn last_look(root: &Path) -> Result<bool, CliError> {
    let look = Look::of(root, Happened::Log)?;
    Ok(!plan_of(&look).end)
}

/// Look at the project in `root` and act, each look giving the next,
/// until one finds nothing left that the supervisor could do, or fails.
fn look_while_due(actor: &Actor, root: &Path) -> Result<(), CliError> {
    let first = Look::of(root, Happened::Log)?;
    ris::repeat::try_until_break(first, |look| {
        next_look(actor, look).map(|next| next.map_or(Break(()), Continue))
    })
}

/// One look at the project: the project, its configuration as it was
/// read for the look, the log as it was read, and what happened that it
/// is looked at for.
struct Look {
    p: Project,
    l: Loaded,
    happened: Happened,
}

impl Look {
    /// A look after `happened` at the project in `root`, opened afresh so
    /// that its configuration is as the person left it.
    fn of(root: &Path, happened: Happened) -> Result<Self, CliError> {
        let p = Project::open(root)?;
        let l = p.load()?;
        Ok(Self { p, l, happened })
    }
}

/// Act on what the rules say at `look`, saying what came of each act,
/// then wait until the log moves past what `look` read, or the plan's
/// time to look again comes: the next look; none where the plan says the
/// supervisor ends.
fn next_look(actor: &Actor, look: Look) -> Result<Option<Look>, CliError> {
    let plan = plan_of(&look);
    if plan.end {
        return Ok(None);
    }
    plan.acts.iter().try_for_each(|act| {
        say(&act_on(&look.p, actor, &look.l, act)?);
        Ok::<(), CliError>(())
    })?;
    let deadline = plan.look_again.map(|d| Instant::now() + d);
    Ok(Some(
        match ris::log_wait::past(&look.p, look.l.state.len, deadline)? {
            Moved::To(_) => Look::of(&look.p.root, Happened::Log)?,
            Moved::Deadline => Look {
                happened: if plan.every_rule_again {
                    Happened::Log
                } else {
                    Happened::Time
                },
                ..look
            },
        },
    ))
}

/// What the rules say at `look`, asking the outside what they need of
/// it: whether a run's process is alive, and why a run stopped.
fn plan_of(look: &Look) -> Plan {
    let p = &look.p;
    let alive = |s: &AgentName| ris::status::run_alive(p, &s.0);
    let working = |s: &AgentName| ris::status::working(p, &s.0);
    let stopped = ris::status::stop_reason_in(p);
    let merging = |item: ris_core::ids::ItemId| ris::work::merging(&p.root, item);
    let checks = p.checks.after_merge();
    // The head is read only where a check runs after merges.
    let tip = (!checks.is_empty() && look.l.state.open_phase().is_some())
        .then(|| ris::review::tip(p, &look.l))
        .flatten();
    let now = ris::project::now_millis();
    let held = |s: &AgentName| ris::hold_back::at(p, &s.0, now).map(|h| h.until);
    ris::supervise::plan(
        &look.l,
        &ris::status::supervised(p),
        p.config.runner.wait_for_work,
        look.happened,
        &Looks {
            alive: &alive,
            working: &working,
            stopped: &stopped,
            merging: &merging,
            after_merge: AfterMerge {
                checks: &checks,
                tip: tip.as_ref(),
                running: ris::status::after_merge_running(p),
            },
            now,
            held: &held,
        },
    )
}

/// Do `act`, with the log as `l` held it when the act was planned: the
/// line that says what came of it. A failure that is the seat's alone (a
/// refusal, a start that could not be made) is in the line and the
/// supervisor goes on; a log it cannot read is the error.
fn act_on(p: &Project, actor: &Actor, l: &Loaded, act: &Act) -> Result<String, CliError> {
    let (seat, rule, done) = match act {
        Act::LeaveLine(asked, rule) => (
            &asked.seat,
            rule,
            p.run(&Command::MergeLeft { item: asked.item })
                .map(|_| ris::render::merge_line::gone(asked.item, &asked.seat)),
        ),
        Act::RunAfterMerge => {
            return Ok(match start_after_merge(p) {
                Ok(()) => "after merges: a run of the checks started".to_owned(),
                Err(e) => format!("after merges: the run could not be started: {e}"),
            });
        }
        Act::RecordStop(seat, rule) => (
            seat,
            rule,
            super::seat::record_gone_stop(p, actor, l, &seat.0)
                .map(|()| "its run's stop recorded".to_owned()),
        ),
        Act::Start(seat, rule) => (seat, rule, start(p, seat, *rule, l.state.len)),
    };
    match done {
        Ok(what) => Ok(format!("{seat}: {what} ({})", rule.said())),
        Err(e) if e.newer_log().is_some() || matches!(e, CliError::Store(_)) => Err(e),
        Err(e) => Ok(format!("{seat}: {e} ({})", rule.said())),
    }
}

/// Start `ris after-merge` in the background, which runs the checks
/// that run after merges on the head of the open phase's work and
/// records each run; what it prints goes to its file in the runs
/// directory. Its process is reaped by a thread of its own when it
/// ends. The supervisor does not wait for it: a run that ends writes
/// the log, and while it goes its lock is held, which the next look
/// reads (`ris::status::after_merge_running`). One started again before
/// the first holds the lock finds the head's checks run, or the lock
/// held, and runs nothing. It runs only the checks not run on the head
/// yet: one that failed there is run again by the person alone.
fn start_after_merge(p: &Project) -> Result<(), CliError> {
    // Mutable by interface: `std::process::Child` is waited on, by
    // `wait`, through `&mut self`.
    let mut child = spawn(
        p,
        &["after-merge", "--unrun-only"],
        afresh(&p.runs_dir().join("after-merge.out"))?,
    )?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// What a start of a seat came to.
enum Begun {
    /// Its run's start is in the log.
    Started,
    /// Its `ris seat start` ended without starting a run.
    Failed,
}

/// Start `seat` by running `ris seat start` for it in the background,
/// by `rule`, the log having held `from` events before, and wait until
/// its run's start is in the log or the process has ended without one,
/// so that the next look sees the seat running ([`start_args`]). A
/// start that ends without a run is recorded as a setup fault of the
/// seat, with the first line it printed, so that it is not tried again
/// until the person brings the seat up again; the words said of it.
fn start(p: &Project, seat: &AgentName, rule: Rule, from: u64) -> Result<String, CliError> {
    let out_file = start_file(p, &seat.0);
    // Mutable by interface: `std::process::Child` is waited on, by
    // `try_wait` and `wait`, through `&mut self`.
    let mut child = spawn(p, &start_args(seat, rule), afresh(&out_file)?)?;
    let begun = begun(p, seat, from, &mut child);
    // Waited on in a thread of its own for as long as the run goes, so
    // that its process is reaped when it ends.
    std::thread::spawn(move || child.wait());
    match begun? {
        Begun::Started => Ok("started".to_owned()),
        Begun::Failed => {
            let printed = std::fs::read_to_string(&out_file).unwrap_or_default();
            let first = printed.lines().next().unwrap_or("").trim();
            let what = p
                .text("what", &format!("its start failed before its run: {first}"))
                .or_else(|_| {
                    p.text(
                        "what",
                        &format!(
                            "its start failed before its run; .osiris/runs/{seat}.start says why"
                        ),
                    )
                })?;
            // A start that failed is about no item: what failed is the
            // seat's setup, which only the person can put right.
            p.run(&Command::SetupFault {
                seat: seat.clone(),
                what,
                about: None,
            })?;
            Ok(format!("failed to start: {first}"))
        }
    }
}

/// The arguments of the `ris seat start` that starts `seat` by `rule`:
/// a start by [`Rule::LimitReset`] is recorded as one at a reset
/// (`--at-reset`), and a start by any other rule is not.
fn start_args(seat: &AgentName, rule: Rule) -> Vec<&str> {
    ["seat", "start", &seat.0, "--quiet"]
        .into_iter()
        .chain((rule == Rule::LimitReset).then_some("--at-reset"))
        .collect()
}

/// Look until `seat`'s run has started after event `from`, or the `ris
/// seat start` that `child` is has ended without starting it.
// Mutable by interface: `std::process::Child` is waited on, by
// `try_wait`, through `&mut self`.
fn begun(p: &Project, seat: &AgentName, from: u64, child: &mut Child) -> Result<Begun, CliError> {
    ris::repeat::try_until_break(child, |child| {
        begun_at_a_look(p, seat, from, child).map(|begun| begun.map_or(Continue(child), Break))
    })
}

/// One look at whether `seat`'s run has started after event `from`, or
/// its `child` ended without starting it; where neither, wait until the
/// log moves or [`ris::wake::SAFETY`] passes, and say nothing.
// Mutable by interface: `std::process::Child` is waited on, by
// `try_wait`, through `&mut self`.
fn begun_at_a_look(
    p: &Project,
    seat: &AgentName,
    from: u64,
    child: &mut Child,
) -> Result<Option<Begun>, CliError> {
    // Asked before the log is read, so that a process that has ended has
    // written all it will by the read.
    let ended = child.try_wait()?.is_some();
    let l = p.load()?;
    if started_after(&l, seat, from) {
        return Ok(Some(Begun::Started));
    }
    if ended {
        return Ok(Some(Begun::Failed));
    }
    ris::log_wait::a_while(p, l.state.len)?;
    Ok(None)
}

/// Whether `l` records a start of `seat`'s run after event `from`.
fn started_after(l: &Loaded, seat: &AgentName, from: u64) -> bool {
    l.log.iter().any(|e| {
        e.seq > from && matches!(&e.structure, Structure::RunStarted { seat: s, .. } if s == seat)
    })
}

/// The file what the `ris seat start` of `seat` prints goes to.
pub(crate) fn start_file(p: &Project, seat: &str) -> PathBuf {
    p.runs_dir().join(format!("{seat}.start"))
}

/// The file at `out` made afresh, empty, its directory made where there
/// is none: for the output of a process whose whole output is read.
pub(crate) fn afresh(out: &Path) -> std::io::Result<std::fs::File> {
    ris::parent_dir::made(out)?;
    std::fs::File::create(out)
}

/// Start `ris <args>` in the background as the person, in the project's
/// root and in a process group of its own, so that it outlives the
/// command that started it and the terminal's interrupt does not reach
/// it; what it prints goes to `file`, opened as the caller needs
/// ([`afresh`], or appended to by `ris::supervisor_out::open`).
pub(crate) fn spawn(p: &Project, args: &[&str], file: std::fs::File) -> Result<Child, CliError> {
    use std::os::unix::process::CommandExt;
    Ok(std::process::Command::new(std::env::current_exe()?)
        .args(args)
        .current_dir(&p.root)
        .env(ris::project::AGENT_VAR, ris::project::PERSON)
        .stdin(std::process::Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file)
        .process_group(0)
        .spawn()?)
}

/// Where the log holds an event a newer build wrote, the
/// supervisor hands itself over to the installed ris, with the
/// arguments it was started with ([`ARGS`]): it carries on from the log,
/// and what this one appended is not appended again. Any other error is
/// `e`.
pub(crate) fn handed_on(e: CliError, started: Option<u64>) -> CliError {
    if matches!(e, CliError::HandOver { .. }) {
        return e;
    }
    let Some((unknown, seq)) = e.newer_log().map(|met| (met.unknown.clone(), met.seq)) else {
        return e;
    };
    CliError::HandOver {
        unknown,
        seq,
        args: ARGS
            .iter()
            .map(|a| (*a).to_owned())
            .chain(started.map(|seq| format!("--started={seq}")))
            .collect(),
    }
}

/// Say `line` on the supervisor's output.
fn say(line: &str) {
    println!("{line}");
}

#[cfg(test)]
#[path = "tests/supervise.rs"]
mod tests;
