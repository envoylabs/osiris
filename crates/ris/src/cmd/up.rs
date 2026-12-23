//! `ris up` and `ris down`: the harness made to match the
//! configuration, and brought down without losing work.

use std::collections::BTreeMap;
use std::path::Path;

use itertools::Itertools;

use ris::config::{AgentConfig, Role, RunnerConfig};
use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::{ItemState, MessageKind, StopAt};

use super::action::{self, close_checked};
use super::git::{git, git_identity_missing, rules_changed};
use super::merge::{RebaseOutlook, rebase_outlook};
use super::seat::{Outcome, Start, names_in_log, start_of};
use super::setup::{make_worktree, preflight, shown_beside};

/// `ris up`: make the harness match the configuration, doing only the
/// difference. Each named seat (or every seat) gets the worktree it
/// needs, brought up to the phase branch when idle and behind it, is
/// resumed if paused, and is started in the background if its
/// agent is not running. Seats in the log but not in the file are
/// reported and left alone. With `finish`, each seat is brought up to
/// finish what it holds and take nothing new, and is not resumed: its
/// bringing up lifts its pause for that run alone (`SeatUp` with
/// `finish`); a seat that holds nothing, or whose agent is running, is
/// not started, and the line says why.
pub(crate) fn up(
    p: &mut Project,
    actor: &Actor,
    named: &[String],
    finish: bool,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Refused(
            ris_core::Refusal::SeatControlIsForThePerson,
        ));
    }
    let seats = seats_named(&p.config.agents, named)?;
    // Before anything changes: is each seat's agent tool there, where
    // its adapter has that looked for?
    let path = std::env::var("PATH").ok();
    let absent = tools_missing(&p.config.agents, &p.config.runner, &seats, path.as_deref());
    if !absent.is_empty() {
        return Err(CliError::Config(tools_missing_said(&absent)));
    }
    // Before any seat starts: can the writing seats run the checks?
    // A seat that cannot would find out mid-item, unattended.
    if seats
        .iter()
        .any(|s| p.config.agents[s].start && p.config.agents[s].role.writes())
    {
        let missing = preflight(p);
        if !missing.is_empty() {
            return Err(CliError::Config(ris::preflight::render(&missing)));
        }
    }
    let mut changed: Vec<String> = close_checked(p, actor)?
        .into_iter()
        .filter(|c| c.outcome == action::Outcome::Closed)
        .map(|c| c.line)
        .collect();
    let l = p.load()?;
    changed.extend(leave_phase_branch(p, &l)?);
    let made = make_worktrees(p, &seats);
    changed.extend(made.lines);
    // A seat with nowhere to work is not started; the others are.
    // An attended seat has its worktree and nothing more: the person
    // running it decides when it moves, pauses and runs.
    let (seats, attended): (Vec<String>, Vec<String>) = seats
        .into_iter()
        .filter(|s| !made.unplaced.contains(s))
        .partition(|s| p.config.agents[s].start);
    // A seat with nothing to read files with is named and left alone;
    // the others start.
    let unread = cannot_read(&p.config.agents, &p.config.runner, &seats);
    let seats: Vec<String> = seats
        .into_iter()
        .filter(|s| !unread.iter().any(|(u, _)| u == s))
        .collect();
    changed.extend(unread.into_iter().map(|(_, said)| said));
    let (seats, finish_lines) = if finish {
        to_finish(p, &l, seats)
    } else {
        (seats, Vec::new())
    };
    changed.extend(finish_lines);
    if !finish {
        changed.extend(resume_paused(p, actor, &l, &seats)?);
    }
    changed.extend(gone_lines(p, &l, &seats));
    changed.extend(bring_up_to_phase(p, &l, &seats));
    // The supervisor starts each seat brought up; this command watches
    // the log for what came of it.
    let asked = not_running(p, &l, &seats);
    let from = bring_up(p, actor, &asked, finish)?;
    changed.extend(start_supervisor(p)?);
    let starts = watch_starts(p, from, &asked)?;
    let running = starts
        .iter()
        .filter(|s| s.outcome == Outcome::Running)
        .count();
    changed.extend(held_lines(&p.config.agents, &starts));
    let retired: Vec<String> = names_in_log(&l.state)
        .into_iter()
        .filter(|n| !p.config.agents.contains_key(n))
        .collect();
    let behind = skills_behind(p);
    let mut text = said(
        &changed,
        &retired,
        &attended,
        running,
        cfg!(feature = "window"),
    );
    if let Some(line) = ris::skills::behind_line(&behind) {
        text.push('\n');
        text.push_str(&line);
    }
    Ok(Output::of(
        text,
        &schema::Up {
            changed,
            not_in_file: retired,
            attended,
            skills_behind: behind
                .iter()
                .map(|t| schema::SkillTool::of(t, &[]))
                .collect(),
        },
    ))
}

/// The agent tools found on PATH whose user skills folder lacks a skill
/// osiris ships or holds one not as shipped, the same check as `ris
/// skill --install --check`. It writes nothing, and says nothing where
/// the home directory is unknown or a folder cannot be read: `ris skill
/// --install --check` says why.
fn skills_behind(p: &Project) -> Vec<ris::skills::ToolSkills> {
    let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) else {
        return Vec::new();
    };
    let path = std::env::var("PATH").ok();
    ris::skills::check(Path::new(&home), &p.config.runner, path.as_deref())
        .map(|tools| {
            tools
                .into_iter()
                .filter(|t| t.found && !t.current())
                .collect()
        })
        .unwrap_or_default()
}

/// The seats a command is for: those `named`, each of which must be a
/// seat in the configuration, or every seat there when none is named.
fn seats_named(
    agents: &BTreeMap<String, AgentConfig>,
    named: &[String],
) -> Result<Vec<String>, CliError> {
    for n in named {
        if !agents.contains_key(n) {
            return Err(CliError::UnknownAgent(n.clone()));
        }
    }
    Ok(if named.is_empty() {
        agents.keys().cloned().collect()
    } else {
        named.to_vec()
    })
}

/// A seat `ris up` would start whose agent tool is not there: the seat,
/// its runner adapter's name and the program that adapter starts.
#[derive(Debug, PartialEq, Eq)]
struct ToolMissing {
    seat: String,
    runner: &'static str,
    program: String,
}

/// The `seats` that `ris up` starts (not the attended ones) whose
/// agent tool's program is not found on `path`, for each adapter that
/// has it looked for before anything starts
/// (`Adapter::found_before_start`).
fn tools_missing(
    agents: &BTreeMap<String, AgentConfig>,
    runner: &RunnerConfig,
    seats: &[String],
    path: Option<&str>,
) -> Vec<ToolMissing> {
    seats
        .iter()
        .filter_map(|seat| {
            let cfg = agents.get(seat).filter(|cfg| cfg.start)?;
            let adapter =
                ris::adapter::named(cfg.runner.as_deref()).filter(|a| a.found_before_start())?;
            let program = adapter.program(runner);
            (!ris::preflight::on_path(&program, path)).then(|| ToolMissing {
                seat: seat.clone(),
                runner: adapter.name(),
                program,
            })
        })
        .collect()
}

/// The `seats` on an agent tool that reads files by shell command with
/// no command allowed them to read with (`ris::adapter::reads_nothing`),
/// each with the line `ris up` says of it: such a seat is not started,
/// since it could read nothing of the tree.
fn cannot_read(
    agents: &BTreeMap<String, AgentConfig>,
    runner: &RunnerConfig,
    seats: &[String],
) -> Vec<(String, String)> {
    seats
        .iter()
        .filter_map(|seat| {
            let cfg = agents.get(seat)?;
            let adapter = ris::adapter::named(cfg.runner.as_deref())?;
            ris::adapter::reads_nothing(adapter, &runner.read_entries(cfg)).then(|| {
                let said = ris::adapter::reads_nothing_said(seat, adapter.name());
                (seat.clone(), format!("{seat}: not started: {said}"))
            })
        })
        .collect()
}

/// The refusal for seats whose agent tool is not there, with what to do
/// next.
fn tools_missing_said(absent: &[ToolMissing]) -> String {
    let mut text = String::new();
    for m in absent {
        text.push_str(&format!(
            "seat {} has runner = \"{}\", whose program `{}` is not on PATH\n",
            m.seat, m.runner, m.program
        ));
    }
    text.push_str(
        "  next: install it, or take the runner line off the seat in .osiris/config.toml, \
         then `ris up`",
    );
    text
}

/// The lines `ris up` printed about starting seats (`starts`), and
/// after the line of each seat that started what holds that seat, where
/// its agent tool does not hold it to the per-role list of commands
/// (`Adapter::held_by`).
fn held_lines(agents: &BTreeMap<String, AgentConfig>, starts: &[Start]) -> Vec<String> {
    let mut out = Vec::new();
    for start in starts {
        out.push(start.line.clone());
        if start.outcome == Outcome::Failed {
            continue;
        }
        let Some(adapter) = ris::adapter::named(agents[&start.seat].runner.as_deref()) else {
            continue;
        };
        for held in adapter.held_by() {
            out.push(format!("{}: on {}: {held}", start.seat, adapter.name()));
        }
    }
    out
}

/// Whether a seat of `role` works in a worktree of its own: a builder
/// always, and the lead too with phase branches on, since the main
/// checkout then holds no phase work.
fn works_in_a_worktree(role: Role, phase_branches: bool) -> bool {
    role == Role::Builder || (role == Role::Lead && phase_branches)
}

/// What `ris up` says: each thing it `changed`, or that there was
/// nothing to do, and once it has started a seat whose agent is
/// `running`, how to watch the work (in a window where this ris has
/// one, `window`); then the seats the log holds that the file does not
/// (`retired`), and the `attended` ones, all of which it left alone.
fn said(
    changed: &[String],
    retired: &[String],
    attended: &[String],
    running: usize,
    window: bool,
) -> String {
    let mut text = if changed.is_empty() {
        "nothing to do: the harness matches .osiris/config.toml".to_owned()
    } else {
        changed.join("\n")
    };
    if running > 0 {
        text.push_str(if window {
            "\n  next: `ris ui` opens a window that follows the work until you close it"
        } else {
            "\n  next: `ris summary` shows where the work stands"
        });
    }
    if !retired.is_empty() {
        text.push_str(&format!(
            "\nin the log but not in the file, left alone: {}",
            retired.join(", ")
        ));
    }
    if !attended.is_empty() {
        text.push_str(&format!(
            "\nattended (start = false), left alone: {}",
            attended.join(", ")
        ));
    }
    text
}

/// D-43: the phase branch is checked out nowhere. A main checkout
/// still on it, from the layout before, goes back to the main line
/// when that loses nothing. The line saying what was done, when the
/// main checkout was on the phase branch.
fn leave_phase_branch(p: &Project, l: &Loaded) -> Result<Option<String>, CliError> {
    let Some(phase) = ris::status::phase_branch(p, l) else {
        return Ok(None);
    };
    if git(&p.root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .ok()
        .as_deref()
        != Some(&phase)
    {
        return Ok(None);
    }
    let main = p.config.main_line.clone();
    let dirty = git(&p.root, &["status", "--porcelain", "--untracked-files=no"])
        .map_err(CliError::Other)?;
    Ok(Some(
        if dirty.is_empty() && git(&p.root, &["switch", "--quiet", &main]).is_ok() {
            format!(
                "main checkout: on {main}; {phase} is checked out nowhere and moves only by merges"
            )
        } else {
            format!(
                "main checkout: left on {phase}, which has uncommitted changes; \
                 seats' merges move it there until it is on {main}"
            )
        },
    ))
}

/// The worktrees `ris up` made, and the seats it could not make one for.
struct Made {
    /// One line per worktree made, or per seat whose worktree could not
    /// be made, saying why.
    lines: Vec<String>,
    /// The seats with nowhere to work, which are not started.
    unplaced: Vec<String>,
}

/// Make the worktree of each of `seats` that works in one
/// ([`works_in_a_worktree`]) and has none
/// ([`ris::status::seat_worktree`]). A seat whose worktree cannot be
/// made is named with why, as a start that fails is, and the others go
/// on.
fn make_worktrees(p: &Project, seats: &[String]) -> Made {
    let trees = ris::status::worktrees(&p.root);
    let (lines, unplaced): (Vec<String>, Vec<Option<String>>) = seats
        .iter()
        .filter(|seat| works_in_a_worktree(p.config.agents[*seat].role, p.config.phase_branches))
        .filter(|seat| ris::status::seat_worktree(p, &trees, seat).is_none())
        .map(|seat| match make_worktree(p, seat) {
            Ok(path) => (
                format!("{seat}: worktree at {}", shown_beside(p, &path)),
                None,
            ),
            Err(e) => (format!("{seat}: failed to start: {e}"), Some(seat.clone())),
        })
        .unzip();
    Made {
        lines,
        unplaced: unplaced.into_iter().flatten().collect(),
    }
}

/// Resume each of `seats` that is paused. One line per seat resumed.
fn resume_paused(
    p: &mut Project,
    actor: &Actor,
    l: &Loaded,
    seats: &[String],
) -> Result<Vec<String>, CliError> {
    let paused: Vec<AgentName> = seats
        .iter()
        .map(|s| AgentName(s.clone()))
        .filter(|s| l.state.paused.contains(s))
        .collect();
    if !paused.is_empty() {
        p.run(&Command::Resume {
            seats: paused.clone(),
            actor: actor.clone(),
        })?;
    }
    Ok(paused.iter().map(|s| format!("{s}: resumed")).collect())
}

/// Whether `seat`'s run is in the log `l` and its process is alive.
fn running_alive(p: &Project, l: &Loaded, seat: &str) -> bool {
    l.state.running.contains_key(&AgentName(seat.to_owned())) && ris::status::run_alive(p, seat)
}

/// A line for each of `seats` whose run the log has as running and whose
/// process is gone: the supervisor records its stop, and starts it again
/// as one brought up.
fn gone_lines(p: &Project, l: &Loaded, seats: &[String]) -> Vec<String> {
    seats
        .iter()
        .filter(|s| l.state.running.contains_key(&AgentName((*s).clone())))
        .filter(|s| !ris::status::run_alive(p, s))
        .map(|s| {
            format!(
                "{s}: its last run ended without being recorded (its process is gone); \
                 the supervisor records its stop"
            )
        })
        .collect()
}

/// Those of `seats` whose agent is not running: not in the log as
/// running, or in it with its process gone.
fn not_running(p: &Project, l: &Loaded, seats: &[String]) -> Vec<String> {
    seats
        .iter()
        .filter(|s| !running_alive(p, l, s))
        .cloned()
        .collect()
}

/// Bring `seats` up, for the supervisor to start each, to `finish` what
/// each holds or not: the log's length before, after which what came of
/// each start is looked for.
fn bring_up(
    p: &mut Project,
    actor: &Actor,
    seats: &[String],
    finish: bool,
) -> Result<u64, CliError> {
    let before = p.load()?.state.len;
    if !seats.is_empty() {
        p.run(&Command::Up {
            seats: seats.iter().map(|s| AgentName(s.clone())).collect(),
            finish,
            actor: actor.clone(),
        })?;
    }
    Ok(before)
}

/// Those of `seats` that `ris up --finish` starts, with the log as `l`
/// holds it, and a line for each seat: what it is started to finish, or
/// why it is not started ([`finish_said`]).
fn to_finish(p: &Project, l: &Loaded, seats: Vec<String>) -> (Vec<String>, Vec<String>) {
    let (started, lines): (Vec<Option<String>>, Vec<String>) = seats
        .into_iter()
        .map(|s| {
            let hand = l.state.held_by(&AgentName(s.clone()));
            match finish_said(&s, &hand, running_alive(p, l, &s)) {
                Ok(line) => (Some(s), line),
                Err(line) => (None, line),
            }
        })
        .unzip();
    (started.into_iter().flatten().collect(), lines)
}

/// What `ris up --finish` says of `seat`, which holds `hand` and whose
/// agent is `running` or not: what it is started to finish, or, as the
/// error, why it is not started.
fn finish_said(seat: &str, hand: &[ItemId], running: bool) -> Result<String, String> {
    if running {
        return Err(format!(
            "{seat}: not started: its agent is running\n  \
             next: `ris down {seat}` stops it once it has merged what it holds"
        ));
    }
    if hand.is_empty() {
        return Err(format!("{seat}: not started: it holds nothing to finish"));
    }
    let items: Vec<String> = hand.iter().map(ItemId::to_string).collect();
    Ok(format!(
        "{seat}: brought up to finish {}; it takes nothing new, and is paused once its run stops",
        items.join(", ")
    ))
}

/// Start the supervisor where none is alive: the line that says so.
fn start_supervisor(p: &Project) -> Result<Option<String>, CliError> {
    if ris::status::supervisor_alive(p) {
        return Ok(None);
    }
    // Not waited on: it outlives this command, which ends first.
    super::supervise::spawn(
        p,
        &super::supervise::ARGS,
        &super::supervise::supervisor_file(p),
    )?;
    Ok(Some(
        "supervisor: started; it starts the seats and starts them again when there is work"
            .to_owned(),
    ))
}

/// How long `ris up` watches the seats it brought up before saying they
/// started: a start that fails (no agent tool, nowhere to work) fails
/// well within it.
const START_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

/// Watch the log after event `from` for [`START_GRACE`], or until each of
/// `seats` has stopped or failed to start, and say for each how its start
/// went.
fn watch_starts(p: &Project, from: u64, seats: &[String]) -> Result<Vec<Start>, CliError> {
    if seats.is_empty() {
        return Ok(Vec::new());
    }
    let deadline = std::time::Instant::now() + START_GRACE;
    let l = watched(p, from, seats, deadline)?;
    Ok(seats
        .iter()
        .map(|seat| {
            let (outcome, said) = start_seen(&l, from, seat);
            let said = match outcome {
                Outcome::Stopped => std::fs::read_to_string(super::supervise::start_file(p, seat))
                    .unwrap_or_default(),
                _ => said,
            };
            start_of(seat, outcome, &said)
        })
        .collect())
}

/// The log once each of `seats` has settled after event `from`
/// ([`settled`]), or as it is at `deadline`.
fn watched(
    p: &Project,
    from: u64,
    seats: &[String],
    deadline: std::time::Instant,
) -> Result<Loaded, CliError> {
    let l = p.load()?;
    if seats.iter().all(|s| settled(p, &l, from, s)) {
        return Ok(l);
    }
    match ris::log_wait::past(p, l.state.len, Some(deadline))? {
        ris::log_wait::Moved::To(_) => watched(p, from, seats, deadline),
        ris::log_wait::Moved::Deadline => Ok(l),
    }
}

/// Whether `seat`'s start after event `from` is settled in `l`: failed,
/// or stopped with its `ris seat start` having printed why, which it
/// does after it records the run's stop.
fn settled(p: &Project, l: &Loaded, from: u64, seat: &str) -> bool {
    match start_seen(l, from, seat).0 {
        Outcome::Running => false,
        Outcome::Failed => true,
        Outcome::Stopped => {
            std::fs::metadata(super::supervise::start_file(p, seat)).is_ok_and(|m| m.len() > 0)
        }
    }
}

/// How `seat`'s start after event `from` stands in `l`: running (or not
/// started yet), stopped, or failed, with the setup fault's words for a
/// start that failed.
fn start_seen(l: &Loaded, from: u64, seat: &str) -> (Outcome, String) {
    use ris_core::event::Structure;
    l.log.iter().filter(|e| e.seq > from).fold(
        (Outcome::Running, String::new()),
        |seen, e| match &e.structure {
            Structure::RunStarted { seat: s, .. } if s.0 == seat => {
                (Outcome::Running, String::new())
            }
            Structure::RunStopped { seat: s, .. } if s.0 == seat => {
                (Outcome::Stopped, String::new())
            }
            Structure::SetupFault { seat: s } if s.0 == seat => {
                (Outcome::Failed, l.text(e.seq, "what").to_owned())
            }
            _ => seen,
        },
    )
}

/// Bring each named writing seat's worktree that is behind the phase
/// branch up to it, so a seat never starts on a stale base. A
/// fast-forward, and only when nothing can be lost: the seat's branch
/// holds no commits of its own, it holds no claimed item, and its
/// worktree has no uncommitted or untracked files. A seat behind that
/// fails one of those is left alone and the line says why. Two kinds
/// of branch with commits of its own are not left: one whose commits
/// are all merged items of phases whose work is on the main line, as
/// after a server's squash or rebase, which is moved to the phase
/// branch since those commits hold nothing that can be lost; and one
/// behind a change to a rules file, which is rebased
/// (`rebase_over_rules`). One line per seat that was behind.
fn bring_up_to_phase(p: &mut Project, l: &ris::project::Loaded, named: &[String]) -> Vec<String> {
    let Some(phase) = ris::status::phase_branch(p, l) else {
        return Vec::new();
    };
    let settled = settled_commits(l);
    let mut lines = Vec::new();
    for s in ris::status::seats(p, l) {
        if !named.contains(&s.seat) || !s.role.writes() {
            continue;
        }
        // Only a seat on its own branch in its own worktree: a lead at
        // width one reports the main checkout, which is not its to move.
        let (Some(dir), true) = (&s.worktree, s.branch.as_deref() == Some(s.seat.as_str())) else {
            continue;
        };
        let behind = s.behind.unwrap_or(0);
        if behind == 0 {
            continue;
        }
        let seat = &s.seat;
        // Commits of its own that are all merged items of phases whose
        // work is on the main line: a server's squash or rebase put
        // their changes there as other commits, so these are ancestors
        // of nothing and hold nothing that can be lost. The seat is
        // moved to the phase's branch, where a fast-forward cannot go.
        let keeps = |past_settled| Keeps {
            ahead: s.ahead.unwrap_or(1),
            claim: s.claim.as_deref(),
            uncommitted: s.uncommitted.unwrap_or(1),
            running: s.running,
            past_settled,
        };
        if s.ahead.unwrap_or(1) > 0
            && let Some((count, phases)) = only_settled(dir, &phase, &settled)
        {
            lines.push(match held_back(seat, &keeps(true)) {
                Some(why) => format!("{seat}: {behind} behind {phase}, left alone: {why}"),
                None => match git(dir, &["checkout", "--quiet", "-B", seat, &phase]) {
                    Ok(_) => format!(
                        "{seat}: moved to {phase}: the {count} commit(s) of its own are merged \
                         items of {phases}, whose work is on {}, so nothing is lost",
                        p.config.main_line
                    ),
                    Err(e) => format!(
                        "{seat}: {behind} behind {phase}, left alone: {}",
                        e.lines().next().unwrap_or("the move failed")
                    ),
                },
            });
            continue;
        }
        // A branch with commits of its own is the seat's to rebase, at
        // its merge. It cannot when the phase branch changed a rules
        // file since, which its sandbox will not let it write: then the
        // rebase is done here, with the person's access.
        if s.ahead.unwrap_or(1) > 0
            && let Some(rules) = rules_changed_since_fork(dir, &phase)
        {
            lines.push(rebase_over_rules(p, dir, &s, &phase, behind, &rules));
            continue;
        }
        let line = match held_back(seat, &keeps(false)) {
            Some(why) => format!("{seat}: {behind} behind {phase}, left alone: {why}"),
            None => match git(dir, &["merge", "--quiet", "--ff-only", &phase]) {
                Ok(_) => format!("{seat}: brought up to {phase} ({behind} commits)"),
                Err(e) => format!(
                    "{seat}: {behind} behind {phase}, left alone: {}",
                    e.lines().next().unwrap_or("the fast-forward failed")
                ),
            },
        };
        lines.push(line);
    }
    lines
}

/// What a seat behind the phase branch holds that a move could lose or
/// pull from under it, as `ris status` reads it.
struct Keeps<'a> {
    /// Commits on its branch not on the phase branch.
    ahead: u32,
    /// The item it has in hand.
    claim: Option<&'a str>,
    /// Files with uncommitted changes in its worktree.
    uncommitted: u32,
    /// Its agent is running.
    running: bool,
    /// The move is to the phase branch past commits of its own that are
    /// all settled (`settled_of`), which checks its worktree out afresh;
    /// otherwise it is a fast-forward.
    past_settled: bool,
}

/// Why `seat`, behind the phase branch, is left where it is, the first
/// that holds; `None` where it is moved. A fast-forward is kept from by
/// commits of its own, an item in hand or uncommitted changes; a move
/// past settled commits, whose commits of its own are what it moves
/// past, by an item in hand, uncommitted changes or its agent running.
fn held_back(seat: &str, k: &Keeps) -> Option<String> {
    if !k.past_settled && k.ahead > 0 {
        Some("its branch holds commits of its own".to_owned())
    } else if let Some(item) = k.claim {
        Some(format!("it holds {item}"))
    } else if k.uncommitted > 0 {
        Some("its worktree has uncommitted changes".to_owned())
    } else if k.past_settled && k.running {
        Some(format!(
            "its agent is running\n  next: `ris up {seat}` once it has stopped"
        ))
    } else {
        None
    }
}

/// The commit of every item merged in a phase whose work the log
/// records on the main line (a `phase_merged` event, written when a
/// phase closes on a merge made elsewhere), with its phase. Such a
/// commit's change is on the main line whether or not the commit is.
fn settled_commits(l: &ris::project::Loaded) -> BTreeMap<String, PhaseId> {
    use ris_core::event::Structure;
    let mut open = None;
    let mut commits = BTreeMap::new();
    for e in &l.log {
        match &e.structure {
            Structure::PhaseOpened { phase } => open = Some(*phase),
            Structure::PhaseClosed { .. } => open = None,
            Structure::ItemMerged { commit, .. } => {
                if let Some(phase) = open.filter(|p| l.state.on_main.contains_key(p)) {
                    commits.insert(commit.0.clone(), phase);
                }
            }
            _ => {}
        }
    }
    commits
}

/// Whether the branch checked out in `dir` holds, beyond `phase`, only
/// commits in `settled`: how many, and the phases they are of. `None`
/// when it holds none, or any other commit.
fn only_settled(
    dir: &Path,
    phase: &str,
    settled: &BTreeMap<String, PhaseId>,
) -> Option<(usize, String)> {
    let own = git(dir, &["rev-list", &format!("{phase}..HEAD")]).ok()?;
    settled_of(own.lines().filter(|c| !c.is_empty()), settled)
}

/// Whether `own`, the commits a seat's branch holds beyond the phase's,
/// are all in `settled`: how many, and the phases they are of, each
/// once, in order. `None` when there are none, or one is not settled.
fn settled_of<'a>(
    own: impl IntoIterator<Item = &'a str>,
    settled: &BTreeMap<String, PhaseId>,
) -> Option<(usize, String)> {
    let phases: Vec<PhaseId> = own
        .into_iter()
        .map(|commit| settled.get(commit).copied())
        .collect::<Option<_>>()?;
    (!phases.is_empty()).then(|| {
        let named = phases.iter().sorted().dedup().join(", ");
        (phases.len(), named)
    })
}

/// The rules files the phase branch has changed since the branch checked
/// out in `dir` left it, as a list for a message; `None` when it has
/// changed none.
fn rules_changed_since_fork(dir: &Path, phase: &str) -> Option<String> {
    let fork = git(dir, &["merge-base", "HEAD", phase]).ok()?;
    let names = rules_changed(dir, &fork, phase).ok()?;
    (!names.is_empty()).then(|| names.lines().collect::<Vec<_>>().join(", "))
}

/// Rebase a seat's branch, which holds commits of its own, onto a phase
/// branch that has changed the rules files `rules` since: the one
/// rebase a seat cannot do for itself. Only when nothing can be lost
/// and nothing is in the way: the worktree has no uncommitted or
/// untracked files and the seat's agent is not running in it. Commits
/// that conflict with the phase branch outside the rules files are
/// handed back to the seat (`hand_back_conflict`), which resolves them
/// itself. The line says what was done, or why the seat was left alone.
fn rebase_over_rules(
    p: &mut Project,
    dir: &Path,
    s: &ris::status::Seat,
    phase: &str,
    behind: u32,
    rules: &str,
) -> String {
    let seat = &s.seat;
    let left = |why: String| {
        format!(
            "{seat}: {behind} behind {phase}, which changed {rules}, a rules file a seat cannot \
             rebase over; left alone: {why}"
        )
    };
    if let Some(why) = rebase_held_back(seat, s.uncommitted.unwrap_or(1), s.running) {
        return left(why);
    }
    if let RebaseOutlook::Conflict(files) = rebase_outlook(dir, phase) {
        // A conflict in a rules file is one the seat cannot resolve
        // either: its sandbox refuses the file. That one is the person's.
        if files
            .iter()
            .any(|f| ris::adapter::rules_files().contains(&f.as_str()))
        {
            return left(format!(
                "its commits conflict with {phase} in a rules file (in {})\n  \
                 next: `git rebase {phase}` in its worktree and resolve, then `ris up {seat}`",
                files.join(", ")
            ));
        }
        return hand_back_conflict(p, dir, s, phase, &files, &left);
    }
    if let Some(why) = git_identity_missing(dir, &format!("the rebase onto {phase}")) {
        return left(format!("{why}, then `ris up {seat}`"));
    }
    match git(dir, &["rebase", "--quiet", phase]) {
        Ok(_) => format!(
            "{seat}: rebased onto {phase} over its change to {rules}; its own commits are kept"
        ),
        Err(e) => {
            let _ = git(dir, &["rebase", "--abort"]);
            left(format!(
                "the rebase failed ({})\n  next: `git rebase {phase}` in its worktree, then `ris up {seat}`",
                e.lines().next().unwrap_or("no reason given")
            ))
        }
    }
}

/// Why `seat`'s rebase over a rules-file change is not begun, with what
/// to do next; `None` where nothing is in the way. Uncommitted changes
/// (`uncommitted` files) would be lost or caught in it, and an agent
/// running in the worktree would have its files moved under it.
fn rebase_held_back(seat: &str, uncommitted: u32, running: bool) -> Option<String> {
    if uncommitted > 0 {
        Some(format!(
            "its worktree has uncommitted changes\n  next: commit or clear them, then `ris up {seat}`"
        ))
    } else if running {
        Some(format!(
            "its agent is running\n  next: `ris up {seat}` once it has stopped"
        ))
    } else {
        None
    }
}

/// The part of a conflicting rebase over a rules-file change that only
/// the person's `ris up` can do. The seat's commits are kept on a branch
/// named for the seat and its head, its worktree is reset to the phase
/// branch (which writes the rules files its sandbox refuses), and the
/// seat is sent a handoff naming the cherry-pick that brings its commits
/// back, so it resolves the conflict in its own worktree, where no rules
/// file is touched. The worktree is clean and its agent stopped, so the
/// kept branch holds everything the reset moves past.
fn hand_back_conflict(
    p: &mut Project,
    dir: &Path,
    s: &ris::status::Seat,
    phase: &str,
    files: &[String],
    left: &dyn Fn(String) -> String,
) -> String {
    let seat = &s.seat;
    let in_files = files.join(", ");
    let fallback = |why: String| {
        left(format!(
            "its commits conflict with {phase} (in {in_files}), and {why}\n  \
             next: `git rebase {phase}` in its worktree and resolve, then `ris up {seat}`"
        ))
    };
    let (Ok(head), Ok(fork)) = (
        git(dir, &["rev-parse", "HEAD"]),
        git(dir, &["merge-base", "HEAD", phase]),
    ) else {
        return fallback("its commits could not be read".to_owned());
    };
    let short = |c: &str| c.chars().take(12).collect::<String>();
    let kept = format!("{seat}-kept-{}", short(&head));
    // The name carries the head, so a branch already there under it from
    // an earlier run holds these same commits.
    let made = git(dir, &["branch", &kept, &head]).is_ok()
        || git(dir, &["rev-parse", &format!("refs/heads/{kept}")]).ok() == Some(head.clone());
    if !made {
        return fallback(format!("the branch {kept} could not be made to keep them"));
    }
    if let Err(e) = git(dir, &["reset", "--quiet", "--hard", phase]) {
        return fallback(format!(
            "the reset to {phase} failed ({}); its commits are on {kept}",
            e.lines().next().unwrap_or("no reason given")
        ));
    }
    // The item the commits are for: the seat's claim, or else the Item
    // trailer of its head commit.
    let item = s
        .claim
        .clone()
        .or_else(|| {
            git(
                dir,
                &[
                    "log",
                    "-1",
                    "--format=%(trailers:key=Item,valueonly)",
                    &head,
                ],
            )
            .ok()
        })
        .and_then(|i| i.trim().parse::<ItemId>().ok());
    let merge = match item {
        Some(i) => format!("`ris done {i}`, which hands it over"),
        None => "`ris done` the item, which hands it over".to_owned(),
    };
    let range = format!("{}..{kept}", short(&fork));
    let body = format!(
        "ris up moved your worktree to {phase}: your commits conflict with it (in {in_files}), \
         and it changed a rules file your sandbox cannot write, so you could not rebase. Your \
         commits are kept on the branch {kept}. Next, in your worktree: `git cherry-pick {range}`, \
         resolve the conflict in {in_files}, `git cherry-pick --continue`, keep one commit, \
         then {merge}."
    );
    let line = format!(
        "{seat}: moved to {phase}; its commits conflict with it (in {in_files}) and are kept on \
         {kept}; the seat cherry-picks them ({range}) and resolves the conflict itself"
    );
    let sent = p
        .load()
        .map(|l| item.filter(|i| l.state.items.contains_key(i)))
        .and_then(|about| {
            let body = p.text("body", &body)?;
            p.run(&Command::MessageSend {
                from: Actor::Person,
                to: AgentName(seat.clone()),
                kind: MessageKind::Handoff,
                about,
                body,
            })
        });
    match sent {
        Ok(_) => format!("{line}; told in its inbox"),
        Err(e) => format!(
            "{line}; the message to it failed ({})\n  next: tell {seat}: {body}",
            e.to_string().lines().next().unwrap_or("no reason given")
        ),
    }
}

/// `ris down`: pause each seat, going as far as `at` says. At its next
/// claim, it finishes and hands over what it holds, which ris checks and
/// merges, and checks or a merge already running go on to their end
/// (D-240). At its commit, it finishes and hands over what it holds, ris
/// runs its checks, and its merge then waits for `ris up`. Now, its
/// agent and any checks or merge of its end themselves on seeing the
/// stop in the log (`ris::process`), and its claims and what it has not
/// committed stay. A seat already paused as far as `at` is left alone;
/// one paused another way is paused again. Each seat's line says what
/// it is doing now and how far it goes.
pub(crate) fn down(
    p: &mut Project,
    actor: &Actor,
    named: &[String],
    at: StopAt,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Refused(
            ris_core::Refusal::SeatControlIsForThePerson,
        ));
    }
    let seats: Vec<AgentName> = seats_named(&p.config.agents, named)?
        .into_iter()
        .map(AgentName)
        .collect();
    let (seats, attended): (Vec<AgentName>, Vec<AgentName>) =
        seats.into_iter().partition(|s| p.config.agents[&s.0].start);
    let attended: Vec<String> = attended.into_iter().map(|s| s.0).collect();
    let note = if attended.is_empty() {
        String::new()
    } else {
        format!(
            "\nattended (start = false), left alone: {}",
            attended.join(", ")
        )
    };
    let l = p.load()?;
    let to_pause: Vec<AgentName> = seats
        .into_iter()
        .filter(|s| l.state.stop_at(s) != Some(at))
        .collect();
    // What each seat is doing is read before its pause is recorded: once
    // it is, a run or a worker brought down at once may end itself
    // before a later look.
    let work = ris::work::running(&p.root);
    let doings: Vec<(&AgentName, Doing)> = to_pause
        .iter()
        .map(|s| (s, doing(p, &l, &work, s)))
        .collect();
    if !to_pause.is_empty() {
        p.run(&Command::Pause {
            seats: to_pause.clone(),
            at,
            actor: actor.clone(),
        })?;
    }
    // A seat brought down at once ends itself, and the supervisor
    // records the stop of its run; its line is not said, since each
    // seat's says it.
    if at == StopAt::Now {
        start_supervisor(p)?;
    }
    if to_pause.is_empty() {
        return Ok(Output::of(
            format!("nothing to do: every seat named is already down{note}"),
            &schema::Down {
                changed: Vec::new(),
                attended,
            },
        ));
    }
    let changed: Vec<String> = doings
        .iter()
        .map(|(s, doing)| down_said(&s.0, at, doing))
        .collect();
    Ok(Output::of(
        format!("{}{note}", changed.join("\n")),
        &schema::Down { changed, attended },
    ))
}

/// How far `ris down` brings the seats down: `--now` or `--at-commit`,
/// or else at each seat's next claim.
pub(crate) fn stop_at(at_commit: bool, now: bool) -> StopAt {
    match (at_commit, now) {
        (_, true) => StopAt::Now,
        (true, false) => StopAt::Commit,
        (false, false) => StopAt::Claim,
    }
}

/// What a seat is doing as `ris down` brings it down.
#[derive(Debug)]
struct Doing {
    /// Its agent is running.
    running: bool,
    /// The item it has in hand, if any, and whether it is done.
    hand: Option<(ItemId, bool)>,
    /// The checks or merge its commands left running apart from them
    /// (`ris::work`), by command and item.
    work: Vec<(ris::work::Kind, ItemId)>,
}

/// What `seat` is doing, with the log as `l` holds it and `work` the
/// work running in the project.
fn doing(p: &Project, l: &Loaded, work: &[ris::work::Running], seat: &AgentName) -> Doing {
    Doing {
        running: running_alive(p, l, &seat.0),
        hand: l
            .state
            .in_hand(seat)
            .next()
            .map(|i| (i.id, matches!(i.state, ItemState::Done { .. }))),
        work: work
            .iter()
            .filter(|w| w.seat == seat.0)
            .map(|w| (w.kind, w.item))
            .collect(),
    }
}

/// Where the work making a seat's merge stands (`ris::work::MAKES_MERGE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Making {
    /// The worker of the item's hand-over runs its checks; the merge
    /// starts once they pass, unless the seat is paused at its commit.
    Checks(ItemId),
    /// The item's merge has started, and goes on to its end.
    Merge(ItemId),
}

/// The work running for the seat `doing` that makes an item's merge, and
/// where it stands: the worker of a hand-over whose item is not done yet
/// runs its checks; any other runs its merge.
fn making_merge(doing: &Doing) -> Option<Making> {
    let (kind, item) = doing
        .work
        .iter()
        .find(|(kind, _)| ris::work::MAKES_MERGE.contains(kind))?;
    Some(
        if *kind == ris::work::Kind::Done && doing.hand != Some((*item, true)) {
            Making::Checks(*item)
        } else {
            Making::Merge(*item)
        },
    )
}

/// What `ris down` says of `seat`, brought down `at` while it is
/// `doing` that: what it is doing now and how far it will go.
fn down_said(seat: &str, at: StopAt, doing: &Doing) -> String {
    let up = format!("`ris up {seat}`");
    match (at, making_merge(doing), doing.hand) {
        (StopAt::Now, _, _) => now_said(seat, doing),
        (StopAt::Claim, Some(Making::Merge(i)), _) => format!(
            "{seat}: paused; its merge of {i} is running and lands, then it stops at its next claim"
        ),
        (StopAt::Commit, Some(Making::Merge(i)), _) => format!(
            "{seat}: paused at its commit; its merge of {i} is running and lands, then it stops \
             at its next claim"
        ),
        (StopAt::Claim, Some(Making::Checks(i)), _) => format!(
            "{seat}: paused; ris runs the checks of {i} and merges it once they pass, and it \
             stops at its next claim"
        ),
        (StopAt::Commit, Some(Making::Checks(i)), _) => format!(
            "{seat}: paused at its commit; ris runs the checks of {i}, and once they pass its \
             merge waits for {up}"
        ),
        (StopAt::Claim, None, Some((i, false))) => format!(
            "{seat}: paused; it finishes and hands over {i}, which ris checks and merges, then it \
             stops at its next claim"
        ),
        (StopAt::Claim, None, Some((i, true))) => format!(
            "{seat}: paused; it hands over {i}, which is done, for ris to merge, then stops at \
             its next claim"
        ),
        (StopAt::Commit, None, Some((i, false))) => format!(
            "{seat}: paused at its commit; it finishes and hands over {i}, which ris checks, and \
             once they pass its merge waits for {up}"
        ),
        (StopAt::Commit, None, Some((i, true))) => {
            format!("{seat}: paused at its commit; {i} is done, and its merge waits for {up}")
        }
        (StopAt::Claim, None, None) if doing.running => {
            format!("{seat}: paused; its agent stops at its next claim")
        }
        (StopAt::Commit, None, None) if doing.running => {
            format!("{seat}: paused at its commit; its agent stops at its next claim")
        }
        (StopAt::Claim, None, None) => format!("{seat}: paused; its agent is not running"),
        (StopAt::Commit, None, None) => {
            format!("{seat}: paused at its commit; its agent is not running")
        }
    }
}

/// What `ris down --now` says of `seat` while it is `doing` that: what
/// ends, each by itself (`ris::process`), and what stays.
fn now_said(seat: &str, doing: &Doing) -> String {
    let ended: Vec<String> = doing
        .running
        .then(|| "its agent".to_owned())
        .into_iter()
        .chain(
            doing
                .work
                .iter()
                .map(|(kind, item)| format!("`ris {} {item}`", kind.word())),
        )
        .collect();
    let kept = match doing.hand {
        Some((i, false)) => format!("; {i} stays claimed"),
        Some((i, true)) => format!("; {i} stays done and not merged"),
        None => String::new(),
    };
    if ended.is_empty() {
        format!("{seat}: paused now; nothing of it is running{kept}")
    } else {
        format!(
            "{seat}: paused now; ris ends {}{kept}, and what is not committed stays in its \
             worktree",
            ended.join(" and ")
        )
    }
}

#[cfg(test)]
#[path = "tests/up.rs"]
mod tests;
