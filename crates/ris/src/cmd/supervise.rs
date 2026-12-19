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
//! It keeps nothing the log does not hold that a rule reads, so it can
//! be killed and started again and carry on; from one look to the next
//! it keeps only what it said of the seats it ended, so as not to say it
//! again (`end_said`). It ends when another supervisor is
//! alive, when nothing is left that it could do until `ris up` (the
//! plan's `end`, `ris::supervise::Plan`), when the log cannot be read, or by handing
//! itself over to the installed ris (`ris::newer`) on meeting an event
//! of a kind it does not know, which then carries on from the log.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Instant;

use ris::log_wait::Moved;
use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::supervise::{Act, AfterMerge, Happened, Looks, Plan};
use ris_core::command::Command;
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName};

/// The arguments the supervisor is started with, and carries on with
/// when it hands itself over.
pub(crate) const ARGS: [&str; 1] = ["supervise"];

/// `ris supervise`: be the project's supervisor until the log cannot be
/// read or a newer ris takes over; at once where another supervisor is
/// alive.
pub(crate) fn supervise(p: &Project, actor: &Actor) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Refused(
            ris_core::Refusal::SeatControlIsForThePerson,
        ));
    }
    std::fs::create_dir_all(p.runs_dir())?;
    let lock = ris::status::supervisor_lock_file(p);
    // Each round owns the lock and looks while there is something to do;
    // the rounds end once a last look finds nothing, or another
    // supervisor holds the lock.
    let ended = (0..)
        .map(|n| round(actor, &lock, &p.root, n))
        .find_map(|round| match round {
            Ok(Round::Again) => None,
            other => Some(other),
        })
        .expect("the rounds end only by finding an end")?;
    let (text, why) = ended_said(&ended);
    Ok(Output::of(
        text.to_owned(),
        &schema::Supervised {
            ended: why.to_owned(),
        },
    ))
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

/// Round `n`, the first (0) or one after a carry-on: own the `lock`, look
/// at the project in `root` and act while there is something to do, then
/// the step after the looks ([`after_looks`]).
fn round(actor: &Actor, lock: &Path, root: &Path, n: u64) -> Result<Round, CliError> {
    let Some(held) = ris::lock::own(lock)? else {
        return Ok(Round::Another);
    };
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
    let look = Look::of(root, Happened::Log).map_err(handed_on)?;
    Ok(!plan_of(&look).end)
}

/// Look at the project in `root` and act, each look giving the next,
/// until one finds nothing left that the supervisor could do, or fails.
fn look_while_due(actor: &Actor, root: &Path) -> Result<(), CliError> {
    let first = Look::of(root, Happened::Log).map_err(handed_on)?;
    let ended = std::iter::repeat(()).try_fold(first, |look, ()| match next_look(actor, look) {
        Ok(Some(next)) => ControlFlow::Continue(next),
        Ok(None) => ControlFlow::Break(Ok(())),
        Err(e) => ControlFlow::Break(Err(handed_on(e))),
    });
    match ended {
        ControlFlow::Continue(_) => unreachable!("the looks end only by a break"),
        ControlFlow::Break(result) => result,
    }
}

/// One look at the project: the project, its configuration as it was
/// read for the look, the log as it was read, what happened that it is
/// looked at for, and what came, at the look before, of each seat it
/// ended (`ends`), which this look does not say again ([`end_said`]).
/// The rules read none of it.
struct Look {
    p: Project,
    l: Loaded,
    happened: Happened,
    ends: Vec<Ended>,
}

/// One thing that came of ending a seat: the seat, and the words for its
/// agent or for one piece of its work, saying it ended or why it may not
/// have.
type Ended = (AgentName, String);

/// What came of an act: the line to say of it, where there is one, and,
/// of an end, each thing that came of it.
struct Came {
    said: Option<String>,
    ends: Vec<Ended>,
}

impl Came {
    /// What came of an act that is no end: `line` is said.
    fn said(line: String) -> Self {
        Self {
            said: Some(line),
            ends: Vec::new(),
        }
    }
}

impl Look {
    /// A look after `happened` at the project in `root`, opened afresh so
    /// that its configuration is as the person left it, with no look
    /// before it.
    fn of(root: &Path, happened: Happened) -> Result<Self, CliError> {
        let p = Project::open(root)?;
        let l = p.load()?;
        Ok(Self {
            p,
            l,
            happened,
            ends: Vec::new(),
        })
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
    let ends = plan
        .acts
        .iter()
        .map(|act| {
            let came = act_on(&look.p, actor, &look.l, act, &look.ends)?;
            came.said.iter().for_each(|line| say(line));
            Ok(came.ends)
        })
        .collect::<Result<Vec<Vec<Ended>>, CliError>>()?
        .concat();
    let deadline = plan.look_again.map(|d| Instant::now() + d);
    Ok(Some(
        match ris::log_wait::past(&look.p, look.l.state.len, deadline)? {
            Moved::To(_) => Look {
                ends,
                ..Look::of(&look.p.root, Happened::Log)?
            },
            Moved::Deadline => Look {
                happened: if plan.every_rule_again {
                    Happened::Log
                } else {
                    Happened::Time
                },
                ends,
                ..look
            },
        },
    ))
}

/// The line said of an end of `seat` by `rule`, which `came` to these
/// things, `before` being what the ends of the look before came to: the
/// things that did not come of that look's, and no line where there is
/// none. An end writes nothing to the log, so a seat that stays to be
/// ended (work of its that cannot be stopped, an agent that may still
/// run) is ended again at every look: each thing that comes of it is
/// said at the look it first comes, and not at each look after.
fn end_said(
    seat: &AgentName,
    rule: ris::supervise::Rule,
    came: &[Ended],
    before: &[Ended],
) -> Option<String> {
    let new: Vec<&str> = came
        .iter()
        .filter(|ended| !before.contains(ended))
        .map(|(_, what)| what.as_str())
        .collect();
    (!new.is_empty()).then(|| format!("{seat}: {} ({})", new.join("; "), rule.said()))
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
    ris::supervise::plan(
        &look.l,
        &ris::status::supervised(p),
        p.config.runner.wait_for_work,
        p.config.spot_check.scope,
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
        },
    )
}

/// Record `command` in the log of the project in `root`. The project's
/// way to append (`Project::run`) takes the project mutably; it is
/// opened for this write alone, so that the supervisor holds no mutable
/// value of its own.
pub(crate) fn record(root: &Path, command: &Command) -> Result<(), CliError> {
    Project::open(root)?.run(command).map(|_| ())
}

/// Do `act`, with the log as `l` held it when the act was planned: what
/// came of it, with the line that says so; of an end, the line says only
/// what did not come of the ends of the look before (`ends`,
/// [`end_said`]). A failure that is the seat's alone (a refusal, a start
/// that could not be made) is in the line and the supervisor goes on; a
/// log it cannot read is the error.
fn act_on(
    p: &Project,
    actor: &Actor,
    l: &Loaded,
    act: &Act,
    ends: &[Ended],
) -> Result<Came, CliError> {
    let (seat, rule, done) = match act {
        Act::LeaveLine(asked, rule) => (
            &asked.seat,
            rule,
            record(&p.root, &Command::MergeLeft { item: asked.item })
                .map(|()| ris::render::merge_line::gone(asked.item, &asked.seat)),
        ),
        Act::RunAfterMerge => {
            return Ok(Came::said(match start_after_merge(p) {
                Ok(()) => "after merges: a run of the checks started".to_owned(),
                Err(e) => format!("after merges: the run could not be started: {e}"),
            }));
        }
        Act::RecordStop(seat, rule) => (
            seat,
            rule,
            super::seat::record_gone_stop(p, actor, l, &seat.0)
                .map(|()| "its run's stop recorded".to_owned()),
        ),
        Act::Start(seat, rule) => (seat, rule, start(p, seat, l.state.len)),
        Act::End(seat, rule) => {
            let came = end(p, l, seat);
            return Ok(Came {
                said: end_said(seat, *rule, &came, ends),
                ends: came,
            });
        }
    };
    match done {
        Ok(what) => Ok(Came::said(format!("{seat}: {what} ({})", rule.said()))),
        Err(e) if e.newer_log().is_some() || matches!(e, CliError::Store(_)) => Err(e),
        Err(e) => Ok(Came::said(format!("{seat}: {e} ({})", rule.said()))),
    }
}

/// End `seat`'s run, where the log as `l` holds it has one, with the
/// agent it runs, and every piece of work its commands left running
/// apart from them (`ris::work`): what came of each. Its stop is
/// recorded at a later look, as for any run whose process is gone; what
/// it held stays held, and what it had not committed stays in its
/// worktree.
fn end(p: &Project, l: &Loaded, seat: &AgentName) -> Vec<Ended> {
    let run = l.state.running.get(seat).map(|at| {
        let lock = ris::status::run_lock_file(p, &seat.0);
        match ris::process::stop_run(&lock, run_process(l, *at)) {
            None => "its agent ended".to_owned(),
            Some(fault) => format!("its agent may still run: {fault}"),
        }
    });
    run.into_iter()
        .chain(stop_work(p, l, &seat.0))
        .map(|what| (seat.clone(), what))
        .collect()
}

/// The process the run whose `RunStarted` is the event at `at` named as
/// its own: none where it names none, as one written before the field
/// existed does not.
fn run_process(l: &Loaded, at: u64) -> Option<ris_core::primitives::Process> {
    match l.event(at).map(|e| &e.structure) {
        Some(Structure::RunStarted { process, .. }) => *process,
        _ => None,
    }
}

/// Stop the work `seat` left running apart from its commands, each by
/// the worker the log as `l` holds it names: words for each piece,
/// saying it stopped or why it may not have.
fn stop_work(p: &Project, l: &Loaded, seat: &str) -> Vec<String> {
    ris::work::running(&p.root)
        .iter()
        .filter(|w| w.seat == seat)
        .map(|w| {
            let what = format!("`ris {} {}`", w.kind.word(), w.item);
            match ris::work::stop(w, &l.log) {
                None => format!("{what} stopped; run it again to start it afresh"),
                Some(fault) => format!("{what} may still run: {fault}"),
            }
        })
        .collect()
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
        &p.runs_dir().join("after-merge.out"),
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
/// the log having held `from` events before, and wait until its run's
/// start is in the log or the process has ended without one, so that
/// the next look sees the seat running. A start that ends without a run
/// is recorded as a setup fault of the seat, with the first line it
/// printed, so that it is not tried again until the person brings the
/// seat up again; the words said of it.
fn start(p: &Project, seat: &AgentName, from: u64) -> Result<String, CliError> {
    let out_file = start_file(p, &seat.0);
    // Mutable by interface: `std::process::Child` is waited on, by
    // `try_wait` and `wait`, through `&mut self`.
    let mut child = spawn(p, &["seat", "start", &seat.0, "--quiet"], &out_file)?;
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
            record(
                &p.root,
                &Command::SetupFault {
                    seat: seat.clone(),
                    what,
                },
            )?;
            Ok(format!("failed to start: {first}"))
        }
    }
}

/// Look until `seat`'s run has started after event `from`, or the `ris
/// seat start` that `child` is has ended without starting it.
// Mutable by interface: `std::process::Child` is waited on, by
// `try_wait`, through `&mut self`.
fn begun(p: &Project, seat: &AgentName, from: u64, child: &mut Child) -> Result<Begun, CliError> {
    std::iter::repeat(())
        .map(|()| begun_at_a_look(p, seat, from, child))
        .find_map(Result::transpose)
        .expect("the looks end only when one finds")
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
    ris::log_wait::past(p, l.state.len, Some(Instant::now() + ris::wake::SAFETY))?;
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

/// The file what the supervisor prints goes to.
pub(crate) fn supervisor_file(p: &Project) -> PathBuf {
    p.runs_dir().join("supervisor.out")
}

/// Start `ris <args>` in the background as the person, in the project's
/// root and in a process group of its own, so that it outlives the
/// command that started it and the terminal's interrupt does not reach
/// it; what it prints goes to the file `out`, made afresh.
pub(crate) fn spawn(p: &Project, args: &[&str], out: &Path) -> Result<Child, CliError> {
    use std::os::unix::process::CommandExt;
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::File::create(out)?;
    Ok(std::process::Command::new(std::env::current_exe()?)
        .args(args)
        .current_dir(&p.root)
        .env("RIS_AGENT", ris::project::PERSON)
        .stdin(std::process::Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file)
        .process_group(0)
        .spawn()?)
}

/// Where the log holds an event of a kind this build does not know, the
/// supervisor hands itself over to the installed ris, with the
/// arguments it was started with ([`ARGS`]): it carries on from the log,
/// and what this one appended is not appended again. Any other error is
/// `e`.
fn handed_on(e: CliError) -> CliError {
    if matches!(e, CliError::HandOver { .. }) {
        return e;
    }
    let Some((kind, seq)) = e.newer_log().map(|met| (met.kind.to_owned(), met.seq)) else {
        return e;
    };
    CliError::HandOver {
        kind,
        seq,
        args: ARGS.iter().map(|a| (*a).to_owned()).collect(),
    }
}

/// Say `line` on the supervisor's output.
fn say(line: &str) {
    println!("{line}");
}

#[cfg(test)]
#[path = "tests/supervise.rs"]
mod tests;
