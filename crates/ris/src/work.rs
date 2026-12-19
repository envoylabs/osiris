//! Work apart from the command that asked for it (D-229): the checks
//! and then the merge of an item handed over by `ris done`, and the
//! checks and the merge of `ris merge`, run in a process of ris's own, a
//! worker, so that the end of the command, of the agent tool's command
//! that ran it or of the seat's session does not end them. The command
//! starts the worker and returns at once (D-247, D-242); what the worker
//! records in the log is its outcome, and what it prints stays in its
//! directory, where a seat's inbox reads it after a failure. The same
//! command run again for the item while the worker runs starts no
//! second.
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
//! - `seat`: the seat whose command started it, written before the
//!   worker runs, which `ris down` and `ris status` look for.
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
//!
//! The worker names its process and its process group, which holds the
//! checks it runs, in the log as it begins (`WorkBegun`), and `ris down
//! --now` stops that group ([`stop`]). No file of the directory says
//! which process to stop: a seat's sandbox may write them all
//! (`crate::process`).

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, ItemId};
use ris_core::primitives::Process;

use crate::project::{CliError, DIR, PERSON};

/// The argument, given before the command's own, that makes a `ris`
/// process the worker whose directory follows it.
pub const FLAG: &str = "--work-in";

const OUT: &str = "out";
const ERR: &str = "err";
const EXIT: &str = "exit";
const SEAT: &str = "seat";
const START: &str = "start.lock";
const WAITING: &str = "waiting";

/// The command whose work runs apart.
pub use ris_core::primitives::WorkKind as Kind;

/// The name a work directory's `seat` file gives `actor`, whose command
/// started the work.
pub fn seat_name(actor: &Actor) -> &str {
    match actor {
        Actor::Agent(name) => &name.0,
        Actor::Person => PERSON,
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
    match fs::remove_file(dir.join(EXIT)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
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

/// The work that makes an item's merge: that of its `ris merge`, and
/// that of its hand-over (`ris done`), which makes the merge once the
/// item's checks pass.
pub const MAKES_MERGE: [Kind; 2] = [Kind::Merge, Kind::Done];

/// Whether the merge of `item` in the project at `root` is being worked
/// on: whether a worker of [`MAKES_MERGE`] runs for it. A merge that was
/// asked for and whose worker does not run is gone from the line of
/// merges ([`crate::merge_line`]).
pub fn merging(root: &Path, item: ItemId) -> bool {
    MAKES_MERGE
        .into_iter()
        .any(|kind| stands(&dir(root, item, kind)) == Stands::Running)
}

/// Whether any command waits for the work in `dir`: whether its
/// waiting lock, which each holds shared, is held. Since `ris done` and
/// `ris merge` return at once (D-247, D-242), no command of this ris
/// waits; a command of an earlier one may.
pub fn waited(dir: &Path) -> bool {
    crate::lock::held(&dir.join(WAITING))
}

/// What the work in `dir` printed to its error output, with when it last
/// wrote there, where its worker ended without success: exited non-zero,
/// or died. `None` while it runs, where it succeeded, or where none ran.
pub fn failed(dir: &Path) -> Option<(std::time::SystemTime, String)> {
    match stands(dir) {
        Stands::Ended(0) | Stands::Running | Stands::Never => None,
        Stands::Ended(_) | Stands::Died => {
            let err = dir.join(ERR);
            let at = fs::metadata(&err).and_then(|m| m.modified()).ok()?;
            Some((at, fs::read_to_string(err).unwrap_or_default()))
        }
    }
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

/// Stop `work`, which runs for its seat: kill the process group of the
/// worker `log` names for it, with the checks it runs. `None` when it
/// is stopped; otherwise why it may still run. `work` is found running
/// by its lock, which its worker holds for as long as it lives.
pub fn stop(work: &Running, log: &[Event]) -> Option<String> {
    match worker(log.iter().rev().map(|e| &e.structure), work) {
        Ok(process) => crate::process::stop(process),
        Err(why) => Some(why),
    }
    .map(|why| format!("{} of {} {why}", work.kind.word(), work.item))
}

/// The worker to stop for `work`: the first of `records`, the log's
/// from its latest back, to say one began for its item and command,
/// where it began for the seat the work is said to run for. Otherwise
/// why none is stopped, worded to follow the work's name. A work
/// directory made or changed by a seat names no process this way, and
/// names for another seat only that seat's own worker.
fn worker<'a>(
    records: impl IntoIterator<Item = &'a Structure>,
    work: &Running,
) -> Result<Process, String> {
    let begun = records.into_iter().find_map(|record| match record {
        Structure::WorkBegun {
            item,
            kind,
            by,
            process,
        } if *item == work.item && *kind == work.kind => Some((by, *process)),
        _ => None,
    });
    match begun {
        None => Err("has no worker recorded in the log; nothing was signalled".to_owned()),
        Some((by, _)) if seat_name(by) != work.seat => Err(format!(
            "is recorded in the log as begun for {}, not for {}; nothing was signalled",
            seat_name(by),
            work.seat
        )),
        Some((_, process)) => Ok(process),
    }
}

#[cfg(test)]
#[path = "tests/work.rs"]
mod tests;
