//! The processes `ris` stops (`ris down --now`): a seat's run, and the
//! workers that do the work of `ris done` and `ris merge` apart from
//! the command (`crate::work`). Each names itself in the log as it
//! begins ([`own`]): a run in its `RunStarted`, which only the person's
//! command records, and a worker in a `WorkBegun`.
//!
//! Only a process the log names is ever signalled. A seat's sandbox may
//! write nearly every file under `.osiris/` (`crate::runner::writable`),
//! so a process id read from one of them could be aimed by a seat at a
//! process group that is not its own: the person's shell, another
//! seat's run, the supervisor. The log is a chain, which shows what was
//! changed in it, and a `ris` command puts no process in it but its own.
//!
//! A process id the log names may since have been given to another
//! process. The group is therefore signalled only while the recorded
//! process is found in the recorded group ([`killable`]), and each
//! caller first looks at a lock the process holds for as long as it
//! lives.

use std::path::Path;

use ris_core::primitives::Process;
use rustix::process::Pid;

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

/// Stop the process group of `recorded`, a process the log names.
/// `None` when nothing of it runs any more; otherwise why it may still,
/// worded to follow the name of what was to be stopped.
pub fn stop(recorded: Process) -> Option<String> {
    stop_with(recorded, crate::checks::kill_group)
}

/// [`stop`], killing a group by `kill`, which a test replaces to see
/// whether anything was signalled. The group is killed only when
/// [`killable`] finds the recorded process in it.
fn stop_with(recorded: Process, kill: impl Fn(Pid) -> Option<String>) -> Option<String> {
    // A number that is no process id names no process that runs.
    let found = pid(recorded.id)
        .ok_or(rustix::io::Errno::SRCH)
        .and_then(|p| rustix::process::getpgid(Some(p)));
    match killable(recorded, found) {
        Ok(group) => kill(group),
        Err(why) => Some(why),
    }
}

/// Stop a seat's run: the process group led by the process its
/// `RunStarted` names (`recorded`), which is its `ris seat start`,
/// started in a group of its own (`cmd::supervise::spawn`), with the
/// agent it runs. `lock` is the run's lock file, which that process
/// holds for as long as it lives; what the file says is not read.
/// `None` when nothing of the run runs any more; otherwise why it may
/// still. Nothing is signalled once the lock is free, where the log
/// names no process for the run, or where the process named does not
/// lead its group, as one started by hand inside another's group does
/// not.
pub fn stop_run(lock: &Path, recorded: Option<Process>) -> Option<String> {
    if crate::lock::owned(lock) == Some(false) {
        return None;
    }
    match leader(recorded) {
        Ok(process) => stop(process),
        Err(why) => Some(why),
    }
    .map(|why| format!("the run {why}"))
}

/// The process of a run that may be stopped with its group: the one the
/// log names, where it led its group as it began. Otherwise why not,
/// worded to follow the run's name.
fn leader(recorded: Option<Process>) -> Result<Process, String> {
    match recorded {
        None => Err(
            "has no process recorded in the log, where a run names its own as it starts; \
             nothing was signalled"
                .to_owned(),
        ),
        Some(p) if p.id != p.group => Err(format!(
            "is recorded as process {} in process group {}, which it does not lead; nothing was \
             signalled",
            p.id, p.group
        )),
        Some(p) => Ok(p),
    }
}

/// The process id `n` is, where it is one: a positive number the
/// system's type holds.
fn pid(n: u32) -> Option<Pid> {
    i32::try_from(n).ok().and_then(Pid::from_raw)
}

/// Whether the group of `recorded` may be killed: it is greater than 1,
/// and the recorded process runs in it, as `found`, the system's answer
/// for that process's group, says. The group to kill, or why not,
/// worded to follow the name of what was to be stopped.
fn killable(recorded: Process, found: rustix::io::Result<Pid>) -> Result<Pid, String> {
    let Process { id, group } = recorded;
    let Some(to_kill) = pid(group).filter(|_| group > 1) else {
        return Err(format!(
            "is recorded in process group {group}, which ris never starts; nothing was signalled"
        ));
    };
    match found {
        Ok(found) if found == to_kill => Ok(to_kill),
        Ok(found) => Err(format!(
            "is recorded in process group {group}, but its process {id} runs in group {found}; \
             nothing was signalled"
        )),
        Err(rustix::io::Errno::SRCH) => Err(format!(
            "is recorded as process {id}, which no longer runs; group {group} was not signalled"
        )),
        Err(e) => Err(format!(
            "could not read the group of its process {id} ({e}); group {group} was not signalled"
        )),
    }
}

#[cfg(test)]
#[path = "tests/process.rs"]
mod tests;
