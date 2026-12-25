//! Asking a seat's agent tool for its account's usage windows apart from
//! a run, for a tool whose run output does not report them
//! (`crate::adapter::Adapter::usage_asker`), so that a threshold holds
//! the seat back (`crate::hold_back`) as it does a seat whose tool does.
//!
//! The process that follows a seat's run (`ris seat start`) asks, outside
//! the seat's sandbox, where the seat's own commands have no network:
//! once as the run starts, and again each time the log has the seat put
//! an item down ([`mark`]), on the moves of the log it already waits for
//! and by no timer ([`follow`]). Each asking leaves a note beside the
//! seat's report ([`Asked`]): how long the log was when it asked and,
//! where the tool gave no report, the tool's words, in which case the
//! report before is removed, so that nothing holds the seat back on
//! figures that are no longer the latest.
//!
//! A claim by such a seat waits for a note taken since its mark
//! ([`awaited`]), within a bound: so a claim made straight after an item
//! was put down is held to the answer that followed, not the report
//! before it. Where no note comes, the claim goes through.

use std::ops::ControlFlow::Continue;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, AgentName, ItemId};
use serde::{Deserialize, Serialize};

use crate::adapter::UsageAsker;
use crate::project::{CliError, Project};
use crate::usage_windows::{self, Report};

/// How long one asking of the tool may take before it is given up. A
/// bound on a hang, chosen and not measured: how long the tool's app
/// server takes to start and answer under a login has not been seen.
pub const BOUND: Duration = Duration::from_secs(20);

/// How long a claim waits for the asking it is held to: a little past
/// [`BOUND`], so that an asking given up leaves its note in time.
pub const WAITED: Duration = Duration::from_secs(25);

/// The note of a seat's latest asking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// How many events the log held when the tool was asked: the answer
    /// is the tool's after every one of them.
    pub at: u64,
    /// Where the tool gave no report, its words, or what went wrong in
    /// asking; `None` where the report was kept.
    pub unread: Option<String>,
}

/// The file of `seat`'s note in the project at `root`, beside its report.
fn note_file(root: &Path, seat: &str) -> PathBuf {
    usage_windows::dir(root).join(format!("{seat}.asked.json"))
}

/// `seat`'s latest note; `None` where its tool has not been asked, or
/// the file cannot be read as one.
pub fn note(root: &Path, seat: &str) -> Option<Asked> {
    let text = std::fs::read_to_string(note_file(root, seat)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keep `asked` as `seat`'s note. A failure is passed over: a claim that
/// waits for it goes through at its bound.
fn keep_note(root: &Path, seat: &str, asked: &Asked) {
    let _ = std::fs::create_dir_all(usage_windows::dir(root))
        .and_then(|()| serde_json::to_vec(asked).map_err(std::io::Error::other))
        .and_then(|bytes| crate::whole::put(&note_file(root, seat), &bytes));
}

/// The point in `log` after which `seat`'s usage is to be asked again:
/// the latest event since its run started (`started`, the run's start
/// event) by which it put an item down, handing it over (`ris done`),
/// releasing it, or having it set aside by a substantive decision while
/// it held it; the run's start where there is none.
pub fn mark(log: &[Event], seat: &AgentName, started: u64) -> u64 {
    log.iter()
        .enumerate()
        .rev()
        .take_while(|(_, e)| e.seq > started)
        .find(|(i, e)| puts_down(&log[..*i], &e.structure, seat))
        .map_or(started, |(_, e)| e.seq)
}

/// Whether `event`, after the events `before`, has `seat` put an item
/// down.
fn puts_down(before: &[Event], event: &Structure, seat: &AgentName) -> bool {
    match event {
        Structure::ItemHandedOver { by, .. } => by == seat,
        Structure::ItemReady {
            by: Some(Actor::Agent(by)),
            ..
        } => by == seat,
        Structure::ItemBlocked { item, .. } => claimer(before, *item) == Some(seat),
        _ => false,
    }
}

/// The seat that last claimed `item` in the events `before`.
fn claimer(before: &[Event], item: ItemId) -> Option<&AgentName> {
    before.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemClaimed { item: i, agent } if *i == item => Some(agent),
        _ => None,
    })
}

/// Ask `seat`'s tool, the program `program`, by `asker`, the log being
/// `at` events long, and keep what it gave: its report, or, where it
/// gave none, no report and its words. The report is kept before the
/// note, so that a claim that sees the note reads the report it notes.
pub fn ask_once(root: &Path, seat: &str, asker: UsageAsker, program: &str, at: u64) {
    let unread = match asker(program, BOUND) {
        Ok(windows) => {
            let report = Report {
                read_at: crate::project::now_millis(),
                windows,
            };
            usage_windows::keep(root, seat, &report);
            None
        }
        Err(words) => {
            usage_windows::forget(root, seat);
            Some(words)
        }
    };
    keep_note(root, seat, &Asked { at, unread });
}

/// Start the thread that asks `seat`'s tool for its usage, by `asker`,
/// for the run of the project at `root` that `started` began: at once,
/// and each time the log has moved past the seat's [`mark`]. It lives as
/// long as the process; where it cannot follow the log, it says why on
/// standard error and asks no more.
pub fn follow(root: &Path, seat: &AgentName, started: u64, asker: UsageAsker, program: String) {
    let (root, seat) = (root.to_path_buf(), seat.clone());
    std::thread::spawn(move || {
        if let Err(e) = asking(&root, &seat, started, asker, &program) {
            eprintln!(
                "ris no longer asks {seat}'s tool for its usage: the log could not be followed ({e})"
            );
        }
    });
}

/// The loop of [`follow`]: each pass, ask where the tool has not been
/// asked since the seat's mark, then wait for the log to move.
fn asking(
    root: &Path,
    seat: &AgentName,
    started: u64,
    asker: UsageAsker,
    program: &str,
) -> Result<(), CliError> {
    let p = Project::open(root)?;
    crate::repeat::try_until_break(None, |asked: Option<u64>| {
        let l = p.load()?;
        let due = mark(&l.log, seat, started);
        let asked = if asked.is_none_or(|at| at < due) {
            ask_once(root, &seat.0, asker, program, l.state.len);
            Some(l.state.len)
        } else {
            asked
        };
        crate::log_wait::until_past(&p, l.state.len)?;
        Ok(Continue(asked))
    })
}

/// What a claim found of the asking it is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Awaited {
    /// The seat's tool is not asked apart from a run, the seat has no
    /// threshold, or no run of it is alive to ask: its report stands as
    /// it is.
    NotAsked,
    /// The tool was asked since the seat's mark, and its report, or its
    /// having none, is the answer's.
    Answered,
    /// No asking since the seat's mark noted itself within [`WAITED`]:
    /// the claim goes through without its report.
    Unanswered,
}

/// For a claim by `seat` of the project `p`, wait until `deadline` for
/// its tool to have been asked since the seat's [`mark`], where its tool
/// is asked apart from a run, it has a threshold, and a run of it is
/// alive. A claim waits until [`WAITED`] from when it is made.
pub fn awaited(p: &Project, seat: &str, deadline: Instant) -> Result<Awaited, CliError> {
    let Some(cfg) = p.config.agents.get(seat) else {
        return Ok(Awaited::NotAsked);
    };
    let asked = crate::adapter::named(cfg.runner.as_deref()).and_then(|a| a.usage_asker());
    if cfg.hold_back.is_empty() || asked.is_none() {
        return Ok(Awaited::NotAsked);
    }
    let l = p.load()?;
    let name = AgentName(seat.to_owned());
    let Some(&started) = l.state.running.get(&name) else {
        return Ok(Awaited::NotAsked);
    };
    if !crate::status::run_alive(p, seat) {
        return Ok(Awaited::NotAsked);
    }
    let due = mark(&l.log, &name, started);
    Ok(match noted_since(&p.root, seat, due, deadline)? {
        Some(_) => Awaited::Answered,
        None => Awaited::Unanswered,
    })
}

/// Block until `seat`'s note in the project at `root` was taken with the
/// log at least `due` events long, or until `deadline` passes: the note,
/// or `None` at the deadline.
pub fn noted_since(
    root: &Path,
    seat: &str,
    due: u64,
    deadline: Instant,
) -> Result<Option<Asked>, CliError> {
    crate::wake::until(&[usage_windows::dir(root)], Some(deadline), || {
        Ok(note(root, seat).filter(|n| n.at >= due))
    })
}

#[cfg(test)]
#[path = "tests/usage_ask.rs"]
mod tests;
