//! Work apart from the command that asked for it (D-229): the checks of
//! `ris done`, and the checks and the merge of `ris merge`, run in a
//! process of ris's own, a worker, so that the end of the command, of
//! the agent tool's command that ran it or of the seat's session does
//! not end them. The command starts the worker, waits for it through
//! the wait port ([`crate::wake`]), and prints what the worker printed
//! with the worker's exit code; the same command run again for the item
//! while the worker runs joins it rather than starting a second.
//!
//! A worker is the same `ris` binary run with the command's own
//! arguments behind [`FLAG`], which names its directory under
//! `.osiris/work/`, one for each item and command. In it are:
//!
//! - `out` and `err`: what the worker prints. The command that starts
//!   the worker takes an exclusive lock on `out` before it starts it and
//!   hands the worker the file as its standard output, so the lock is
//!   held through the worker's own descriptor for exactly as long as the
//!   worker lives. A probe holds it shared, for a moment
//!   ([`crate::lock::owned`]). There is no window in which a worker
//!   that runs has not taken its lock, and a process id that the system
//!   has given to another process is never mistaken for the worker.
//! - `exit`: the worker's exit code, put in place as its last act. A
//!   worker whose lock is free and which left no exit code died.
//! - `seat`: the seat whose command started it, which `ris down` and
//!   `ris status` look for.
//! - `group`: the worker's process group, which holds the checks it
//!   runs and which `ris down` stops.
//! - `pid`: the worker's process id, put in place before `group`.
//!   `ris down` kills the recorded group only while that process runs
//!   and is in it, and never group 1, so a file another process wrote
//!   cannot aim its kill at a group ris did not start ([`stop`]).
//! - `start.lock`: held while a command looks for a worker and starts
//!   one, so two commands at once start one worker between them.
//! - `waiting`: held shared by each command that waits for the worker,
//!   for as long as it waits, so that work no command waits for, its
//!   commands all cut off, is told apart.
//!
//! The worker is started through `sh`, which puts it in the background
//! and exits: the worker is no child of the command and in a process
//! group of its own, so neither a stop of the command's process group
//! nor of the processes the command started reaches it.

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use ris_core::ids::ItemId;
use rustix::process::Pid;

use crate::project::{CliError, DIR};

/// The argument, given before the command's own, that makes a `ris`
/// process the worker whose directory follows it.
pub const FLAG: &str = "--work-in";

const OUT: &str = "out";
const ERR: &str = "err";
const EXIT: &str = "exit";
const SEAT: &str = "seat";
const GROUP: &str = "group";
const PID: &str = "pid";
const START: &str = "start.lock";
const WAITING: &str = "waiting";

/// The command whose work runs apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Done,
    Merge,
}

impl Kind {
    /// The command's name, as `ris` is given it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Merge => "merge",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "done" => Some(Self::Done),
            "merge" => Some(Self::Merge),
            _ => None,
        }
    }
}

/// The directory of all work under the project at `root`.
pub fn root_dir(root: &Path) -> PathBuf {
    root.join(DIR).join("work")
}

/// The directory of the work of `kind` on `item`.
pub fn dir(root: &Path, item: ItemId, kind: Kind) -> PathBuf {
    root_dir(root).join(name(item, kind))
}

/// The name of the directory of the work of `kind` on `item`.
pub fn name(item: ItemId, kind: Kind) -> String {
    format!("{item}.{}", kind.word())
}

/// The item and command a work directory's name gives.
pub fn parse_name(name: &str) -> Option<(ItemId, Kind)> {
    let (item, kind) = name.rsplit_once('.')?;
    Some((item.parse().ok()?, Kind::from_word(kind)?))
}

/// Where a piece of work stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// None has been started.
    Never,
    /// Its worker runs.
    Running,
    /// Its worker ended with this exit code.
    Ended(u8),
    /// Its worker ended without an exit code: it was stopped or killed,
    /// failed to start, or panicked.
    Died,
}

/// Where work stands, from whether its lock is owned (`None`: there is
/// no `out` file, so none was started) and what its `exit` file holds.
/// The lock is looked at first: a worker puts its exit code in place
/// before its lock is freed, so a free lock and no exit code is a death.
pub fn stands_from(owned: Option<bool>, exit: Option<&str>) -> Stands {
    match owned {
        None => Stands::Never,
        Some(true) => Stands::Running,
        Some(false) => match exit.and_then(|e| e.trim().parse().ok()) {
            Some(code) => Stands::Ended(code),
            None => Stands::Died,
        },
    }
}

/// Where the work in `dir` stands.
pub fn stands(dir: &Path) -> Stands {
    let owned = crate::lock::owned(&dir.join(OUT));
    let exit = fs::read_to_string(dir.join(EXIT)).ok();
    stands_from(owned, exit.as_deref())
}

/// Start the work in `dir` unless it runs already: the worker runs
/// `args`, a `ris` command's own arguments, in `cwd`, for `seat`.
/// Returns whether one was started; `false` when one was running, to be
/// joined.
pub fn start(dir: &Path, cwd: &Path, seat: &str, args: &[OsString]) -> Result<bool, CliError> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    fs::create_dir_all(dir)?;
    let start = File::create(dir.join(START))?;
    start.lock()?;
    if stands(dir) == Stands::Running {
        return Ok(false);
    }
    for stale in [EXIT, GROUP] {
        match fs::remove_file(dir.join(stale)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    fs::write(dir.join(SEAT), seat)?;
    let out = File::create(dir.join(OUT))?;
    out.lock()?;
    let err = File::create(dir.join(ERR))?;
    let exe = std::env::current_exe()?;
    let launched = Command::new("sh")
        .args(["-c", "\"$@\" &", "sh"])
        .arg(exe)
        .arg(FLAG)
        .arg(dir)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err)
        .process_group(0)
        .status()?;
    if !launched.success() {
        return Err(CliError::Other(format!(
            "the work in {} did not start: sh exited {launched}",
            dir.display()
        )));
    }
    Ok(true)
}

/// Block until the work in `dir` ends, through the wait port: its exit
/// code, or `None` when its worker died without one. Holds the waiting
/// lock shared meanwhile. What the worker puts in its error output is
/// given to `relay` as it comes, the whole of it by the time this
/// returns, so a line the worker says while it waits, such as the merge
/// it waits for, reaches the command's reader while it waits.
pub fn wait(dir: &Path, relay: impl Fn(&[u8])) -> Result<Option<u8>, CliError> {
    use std::ops::ControlFlow::{Break, Continue};
    let waiting = File::create(dir.join(WAITING))?;
    waiting.lock_shared()?;
    let change = crate::wake::Change::watch(&[dir.to_path_buf(), dir.join(ERR)]);
    let ended = std::iter::repeat(()).try_fold(0, |shown, ()| {
        // Where the work stands is looked at before its error output is
        // read, so the output read after an end is the whole of it.
        let stands = stands(dir);
        let shown = relay_err(dir, shown, &relay);
        match stands {
            Stands::Running => {
                change.wait(None);
                Continue(shown)
            }
            Stands::Ended(code) => Break(Some(code)),
            Stands::Died | Stands::Never => Break(None),
        }
    });
    crate::lock::let_go(waiting)?;
    // The fold over an endless run of wakes ends only by a break.
    Ok(ended.break_value().flatten())
}

/// Give `relay` what the work in `dir` has put in its error output past
/// the first `shown` bytes, and return how many it has now been given.
fn relay_err(dir: &Path, shown: usize, relay: &impl Fn(&[u8])) -> usize {
    let err = fs::read(dir.join(ERR)).unwrap_or_default();
    match err.get(shown..) {
        Some(fresh) if !fresh.is_empty() => {
            relay(fresh);
            err.len()
        }
        _ => shown,
    }
}

/// Whether the merge of `item` in the project at `root` is being worked
/// on: whether the worker of its `ris merge` runs. A merge that was
/// asked for and whose worker does not run is gone from the line of
/// merges ([`crate::merge_line`]).
pub fn merging(root: &Path, item: ItemId) -> bool {
    stands(&dir(root, item, Kind::Merge)) == Stands::Running
}

/// Whether any command waits for the work in `dir`: whether its
/// waiting lock, which each holds shared, is held.
pub fn waited(dir: &Path) -> bool {
    crate::lock::held(&dir.join(WAITING))
}

/// What the work in `dir` printed to its standard output. Its error
/// output is given as it comes, by [`wait`].
pub fn printed(dir: &Path) -> Vec<u8> {
    fs::read(dir.join(OUT)).unwrap_or_default()
}

/// For the worker, as it begins: record its process id, then its
/// process group, which `ris down` stops.
pub fn begun(dir: &Path) -> std::io::Result<()> {
    let pid = rustix::process::getpid();
    put(dir, PID, &pid.as_raw_nonzero().to_string())?;
    let group = rustix::process::getpgrp();
    put(dir, GROUP, &group.as_raw_nonzero().to_string())
}

/// For the worker, as its last act: put its exit code in place.
pub fn ended(dir: &Path, code: u8) -> std::io::Result<()> {
    put(dir, EXIT, &code.to_string())
}

/// Put `text` in `dir/name` whole, by a rename, so a reader never sees
/// half of it, and a wait following `dir` is told.
fn put(dir: &Path, name: &str, text: &str) -> std::io::Result<()> {
    crate::whole::put(&dir.join(name), text.as_bytes())
}

/// One piece of work whose worker runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub item: ItemId,
    pub kind: Kind,
    /// The seat whose command started it.
    pub seat: String,
    /// Whether a command waits for it; none does once every command
    /// that waited was cut off.
    pub waited: bool,
    pub dir: PathBuf,
}

/// The work under the project at `root` whose workers run, by item.
pub fn running(root: &Path) -> Vec<Running> {
    let Ok(entries) = fs::read_dir(root_dir(root)) else {
        return Vec::new();
    };
    let mut all: Vec<Running> = entries
        .flatten()
        .filter_map(|e| {
            let (item, kind) = parse_name(&e.file_name().to_string_lossy())?;
            let dir = e.path();
            (stands(&dir) == Stands::Running).then(|| Running {
                item,
                kind,
                seat: fs::read_to_string(dir.join(SEAT)).unwrap_or_default(),
                waited: waited(&dir),
                dir,
            })
        })
        .collect();
    all.sort_by_key(|r| (r.item, r.kind.word()));
    all
}

/// Stop `work`: kill its worker's process group, with the checks it
/// runs. `None` when it is stopped; otherwise why it may still run.
pub fn stop(work: &Running) -> Option<String> {
    stop_with(work, crate::checks::kill_group)
}

/// [`stop`], killing a group by `kill`, which a test replaces to see
/// whether anything was signalled. The group is killed only when
/// [`killable`] finds it is the recorded worker's own.
fn stop_with(work: &Running, kill: impl Fn(Pid) -> Option<String>) -> Option<String> {
    let group = recorded(&work.dir, GROUP);
    let worker = recorded(&work.dir, PID);
    let worker_group = worker.map(|w| rustix::process::getpgid(Some(w)));
    match killable(group, worker, worker_group) {
        Ok(g) => kill(g),
        Err(why) => Some(format!("{} of {} {why}", work.kind.word(), work.item)),
    }
}

/// Stop the process group led by the process that holds the lock on
/// `file` and named itself in it (`crate::lock::own`): a seat's run, its
/// `ris seat start` being started in a group of its own
/// (`cmd::supervise::spawn`), with the agent it runs. `None` when
/// nothing of it runs any more; otherwise why it may still. The group is
/// killed only while the lock is held, so that a process id left in the
/// file by a run that has ended, and since given to another process, is
/// never signalled, and only when [`killable`] finds the process leads it.
pub fn stop_lock_holder(file: &Path) -> Option<String> {
    if crate::lock::owned(file) == Some(false) {
        return None;
    }
    let leader = pid_in(file);
    let group = leader.map(|l| rustix::process::getpgid(Some(l)));
    match killable(leader, leader, group) {
        Ok(g) => crate::checks::kill_group(g),
        Err(why) => Some(format!("the run {why}")),
    }
}

/// The process id in `dir/name`: a positive number, or nothing.
fn recorded(dir: &Path, name: &str) -> Option<Pid> {
    pid_in(&dir.join(name))
}

/// The process id in the file at `path`: a positive number, or nothing.
fn pid_in(path: &Path) -> Option<Pid> {
    fs::read_to_string(path)
        .ok()
        .and_then(|n| n.trim().parse::<i32>().ok())
        .filter(|n| *n > 0)
        .and_then(Pid::from_raw)
}

/// Whether the recorded `group` may be killed: it is greater than 1,
/// and the recorded `worker` runs in it, as `worker_group`, the
/// system's answer for the worker's group, says. The group to kill,
/// or why not, worded to follow the work's name.
fn killable(
    group: Option<Pid>,
    worker: Option<Pid>,
    worker_group: Option<rustix::io::Result<Pid>>,
) -> Result<Pid, String> {
    let Some(group) = group else {
        return Err("has recorded no process group to stop".to_string());
    };
    if group.as_raw_nonzero().get() <= 1 {
        return Err(format!(
            "has recorded process group {group}, which ris never starts; nothing was signalled"
        ));
    }
    let (Some(worker), Some(found)) = (worker, worker_group) else {
        return Err(format!(
            "has recorded no worker process, so its group {group} cannot be checked; nothing was signalled"
        ));
    };
    match found {
        Ok(found) if found == group => Ok(group),
        Ok(found) => Err(format!(
            "has recorded process group {group}, but its worker {worker} runs in group {found}; nothing was signalled"
        )),
        Err(rustix::io::Errno::SRCH) => Err(format!(
            "has recorded worker {worker}, which no longer runs; group {group} was not signalled"
        )),
        Err(e) => Err(format!(
            "could not read the group of its worker {worker} ({e}); group {group} was not signalled"
        )),
    }
}

#[cfg(test)]
#[path = "tests/work.rs"]
mod tests;
