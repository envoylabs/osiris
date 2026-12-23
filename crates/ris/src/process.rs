//! How `ris down --now` ends a seat's run and the workers that do the
//! work of `ris done` and `ris merge` apart from the command
//! (`crate::work`): each ends itself (D-285). As it begins, each starts
//! a thread ([`end_on_stop`]) that follows the log and, once the log has
//! the seat it runs for brought down at once ([`stopped_now`]), kills
//! the process group it is in, with itself and what it started: the
//! agent of a run, the checks of a worker. The stop of a run is then
//! recorded by the supervisor, as for any run whose process is gone.
//!
//! No `ris` process signals another by a number it has read. A seat's
//! sandbox may write nearly every file under `.osiris/`
//! (`crate::runner::writable`), the store among them, and an entry the
//! log's chain accepts needs no secret
//! (`ris_core::event::hash_event`), so a seat can add an entry to the
//! log as it can write a file. A process id read from either could be
//! aimed at a process group that is not ris's own: the person's shell,
//! another seat's run, the supervisor. An entry a seat adds can at most
//! record a stop, which ends the runs and the work of the seat it names
//! and no process outside them.
//!
//! Each run and each worker still names its own process in the log as
//! it begins ([`own`]): a record of it, which nothing signals by.

use std::ops::ControlFlow::{Break, Continue};
use std::path::Path;
use std::time::Instant;

use ris_core::ids::AgentName;
use ris_core::primitives::{Process, StopAt};
use ris_core::state::State;
use rustix::process::Pid;

use crate::project::{CliError, Project};

/// This process, as it names itself in the log: its process id and the
/// process group it is in.
pub fn own() -> Process {
    Process {
        id: rustix::process::getpid()
            .as_raw_nonzero()
            .get()
            .cast_unsigned(),
        group: rustix::process::getpgrp()
            .as_raw_nonzero()
            .get()
            .cast_unsigned(),
    }
}

/// Whether the log, as `state` holds it, has `seat` brought down at once
/// (`ris down --now`): what ends each run and worker of the seat's.
pub fn stopped_now(state: &State, seat: &AgentName) -> bool {
    state.stop_at(seat) == Some(StopAt::Now)
}

/// The process that ends itself on its seat's stop, by the way it was
/// started, which says what its process group holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    /// A seat's run, `ris seat start`, which the supervisor starts
    /// leading a group of its own (`cmd::supervise::spawn`) that holds it
    /// and the agent it runs. One started by hand inside another's group
    /// does not lead it, and ends nothing.
    Run,
    /// A worker, which `crate::work::start` starts through a shell in a
    /// group of its own; the shell leads the group and exits, and the
    /// group holds the worker and the checks it runs.
    Work,
}

/// Start the thread that ends this process, of the kind `ends`, with its
/// process group, once the log of the project at `root` has `seat`
/// brought down at once. Where it cannot follow the log, or the group is
/// not one to end, it says why on standard error and ends nothing.
pub fn end_on_stop(root: &Path, seat: &AgentName, ends: Ends) {
    let (root, seat) = (root.to_path_buf(), seat.clone());
    std::thread::spawn(move || {
        let fault = match until_stopped(&root, &seat) {
            Ok(()) => match group_to_end(ends, own()) {
                Ok(group) => crate::checks::kill_group(group),
                Err(why) => Some(why),
            },
            Err(e) => Some(format!("the log could not be followed ({e})")),
        };
        if let Some(why) = fault {
            eprintln!("ris down --now does not end this process: {why}");
        }
    });
}

/// Wait until the log of the project at `root` has `seat` brought down
/// at once.
fn until_stopped(root: &Path, seat: &AgentName) -> Result<(), CliError> {
    let p = Project::open(root)?;
    crate::repeat::try_until_break((), |()| {
        stopped_at_a_look(&p, seat).map(|stopped| stopped.map_or(Continue(()), Break))
    })
}

/// One look at whether the log of `p` has `seat` brought down at once;
/// where not, wait until the log moves or [`crate::wake::SAFETY`]
/// passes, and say nothing.
fn stopped_at_a_look(p: &Project, seat: &AgentName) -> Result<Option<()>, CliError> {
    let l = p.load()?;
    if stopped_now(&l.state, seat) {
        return Ok(Some(()));
    }
    crate::log_wait::past(p, l.state.len, Some(Instant::now() + crate::wake::SAFETY))?;
    Ok(None)
}

/// The process group that `me`, a process of the kind `ends`, ends with
/// itself: the one it is in, where that is greater than 1 and, for a
/// run, the one it leads. Otherwise why none is ended.
fn group_to_end(ends: Ends, me: Process) -> Result<Pid, String> {
    let Process { id, group } = me;
    if ends == Ends::Run && id != group {
        return Err(format!(
            "this run, process {id}, does not lead its process group {group}, as one started by \
             hand inside another's group does not; nothing was signalled"
        ));
    }
    pid(group).filter(|_| group > 1).ok_or_else(|| {
        format!("process group {group} is not one ris starts; nothing was signalled")
    })
}

/// The process id `n` is, where it is one: a positive number the
/// system's type holds.
fn pid(n: u32) -> Option<Pid> {
    i32::try_from(n).ok().and_then(Pid::from_raw)
}

#[cfg(test)]
#[path = "tests/process.rs"]
mod tests;
