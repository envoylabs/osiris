//! The one way a ris process waits for another to change the project's
//! files: the log, which the store writes under `.osiris/`, and a run's
//! output, under `.osiris/runs/`. A wait subscribes to the operating
//! system's notice of a change to those files (through the notify
//! crate, D-212), checks its condition once subscribed, so that a
//! change made before it subscribed is not missed, and checks again on
//! each notice. Behind the notices a slow re-check ([`SAFETY`]) runs
//! all the same, so a notice the system drops, or a system that gives
//! none, delays a wait and never ends it; and a caller's deadline is
//! kept to.
//!
//! On macOS the notices come from kqueue and not from FSEvents: an
//! FSEvents stream cannot be started from inside the sandbox a seat runs
//! in, and a seat is where most waits are. kqueue sees a write to a file
//! it watches, and a file added to or taken from a directory it
//! watches, but not a write to a file inside a watched directory; so a
//! wait names the files it follows as well as their directories, and
//! renews its watches every time it wakes, so that a file removed and
//! made again is followed, and so is a file or a directory that was not
//! there when the wait began.
//!
//! The store's own files are never watched. kqueue watches a file
//! through a descriptor open on it, and on a Unix system closing any
//! descriptor to a SQLite database releases every lock the process
//! holds on it, which SQLite's documentation lists among the ways to
//! corrupt one. So a process that appends to the log says so in the
//! directory instead ([`log_moved`]), by putting a small file in place,
//! and a wait for the log follows the directory.
//!
//! What a caller waits for is the caller's; how ris learns that a file
//! changed is this module's alone.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::project::{CliError, DIR, Project};

/// How long a wait goes with no notice before it checks again anyway.
pub const SAFETY: Duration = Duration::from_secs(1);

/// The paths a wait on a project follows: the directory the store is
/// in, where an append to the log is said ([`log_moved`]), and the
/// directory of the runs, where a run's output file is made.
pub fn paths(p: &Project) -> Vec<PathBuf> {
    let osiris = p.root.join(DIR);
    vec![osiris.join("runs"), osiris]
}

/// The file in the store's directory that a process which appended to
/// the log puts in place, so that a wait following the directory is
/// told. What it holds means nothing; that it was put there is the
/// notice.
pub const MOVED: &str = "log-moved";

/// Say that the log under `root` has moved: put [`MOVED`] in place by a
/// rename, which every system reports as a change to the directory. A
/// failure is passed over: a wait still finds the move at its next slow
/// re-check.
pub fn log_moved(root: &Path) {
    let dir = root.join(DIR);
    let fresh = dir.join(format!(".{MOVED}.{}", std::process::id()));
    if std::fs::write(&fresh, b"").is_ok() {
        let _ = std::fs::rename(&fresh, dir.join(MOVED));
    }
}

/// A subscription to changes to some files and directories. Made
/// before a condition is first checked, so that nothing between the
/// check and the wait is missed.
pub struct Change {
    /// `None` where the system would not give one, and the wait is by
    /// [`SAFETY`] alone. In a cell because notify's `Watcher::watch`
    /// and `Watcher::unwatch` take `&mut self` ([`Change::watching`]);
    /// nothing else of a subscription changes once it is made.
    watcher: Option<RefCell<RecommendedWatcher>>,
    notices: Receiver<()>,
    followed: Vec<PathBuf>,
}

impl Change {
    /// Subscribe to changes to each of `paths`: a file's writes, and a
    /// directory's files coming and going. A path not there yet, file
    /// or directory, is watched once it is there and the wait next
    /// wakes.
    pub fn watch(paths: &[PathBuf]) -> Self {
        let (tx, notices) = channel();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok_and(|e| changes(&e.kind)) {
                let _ = tx.send(());
            }
        })
        .ok()
        .map(RefCell::new);
        let change = Self {
            watcher,
            notices,
            followed: paths.to_vec(),
        };
        change.renew();
        change
    }

    /// Subscribe to the changes a wait on `p` follows ([`paths`]).
    pub fn of(p: &Project) -> Self {
        Self::watch(&paths(p))
    }

    /// Follow `path` as well, from now and for as long as what is there
    /// lasts: it is watched now and is not among the paths a wake
    /// renews, so a caller that wants it followed once it is removed
    /// and made again follows it again.
    pub fn follow(&self, path: &Path) {
        self.watching(path, false);
    }

    /// Block until a change is noticed, [`SAFETY`] passes, or
    /// `deadline` does; every notice waiting is taken, so one check
    /// follows any number of changes. The watches are renewed before it
    /// returns, so the caller's next check is covered.
    pub fn wait(&self, deadline: Option<Instant>) -> Woke {
        let pause = match deadline {
            None => SAFETY,
            Some(at) => match at.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => left.min(SAFETY),
                _ => return Woke::Deadline,
            },
        };
        let woke = match self.notices.recv_timeout(pause) {
            Ok(()) => Woke::Changed,
            Err(RecvTimeoutError::Timeout) => Woke::Recheck,
            // No watcher: the pause is the wait.
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(pause);
                Woke::Recheck
            }
        };
        self.renew();
        while self.notices.try_recv().is_ok() {}
        woke
    }

    /// Watch each path given when the subscription was made. A file is
    /// watched afresh, so one removed and made again since it was
    /// watched is followed. A directory is asked for again as it is:
    /// one already watched keeps its watch, and one that was not there
    /// when last asked for is watched from now. A path still not there
    /// is asked for again at the next wake.
    fn renew(&self) {
        for path in &self.followed {
            self.watching(path, !path.is_dir());
        }
    }

    /// Have the watcher watch `path`, `afresh` by dropping its watch on
    /// the path first. A path the watcher will not take, one not there
    /// among them, is passed over.
    fn watching(&self, path: &Path, afresh: bool) {
        let Some(watcher) = &self.watcher else {
            return;
        };
        // notify's `Watcher::unwatch` and `Watcher::watch` take
        // `&mut self`: these two borrows are the mutable references
        // that interface demands, and the only ones here.
        if afresh {
            let _ = watcher.borrow_mut().unwatch(path);
        }
        let _ = watcher
            .borrow_mut()
            .watch(path, RecursiveMode::NonRecursive);
    }
}

/// Why a [`Change::wait`] returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    /// A followed file or directory changed.
    Changed,
    /// [`SAFETY`] passed with no notice: check again all the same.
    Recheck,
    /// The caller's deadline had passed; it is done waiting.
    Deadline,
}

/// Whether an event is a change to a file. Reading one is not: on some
/// systems opening and closing a file is reported, and a wait that woke
/// for its own reads of the store would never rest.
fn changes(kind: &EventKind) -> bool {
    !matches!(kind, EventKind::Access(_))
}

/// Block until `ready` gives a value, checking it once subscribed to
/// changes to `paths` and again on each change; `None` once `deadline`
/// passes with none given.
pub fn until<T>(
    paths: &[PathBuf],
    deadline: Option<Instant>,
    ready: impl Fn() -> Result<Option<T>, CliError>,
) -> Result<Option<T>, CliError> {
    let change = Change::watch(paths);
    loop {
        if let Some(value) = ready()? {
            return Ok(Some(value));
        }
        if change.wait(deadline) == Woke::Deadline {
            return Ok(None);
        }
    }
}

/// Pass `state` through `look` now and after each change to `paths`,
/// and at least every `every`, until `stop` is set: the loop a window's
/// follower runs, each look given what the look before it left.
pub fn follow<S>(
    paths: &[PathBuf],
    every: Duration,
    stop: &AtomicBool,
    state: S,
    look: impl Fn(S) -> S,
) {
    let change = Change::watch(paths);
    std::iter::repeat(())
        .take_while(|()| !stop.load(Ordering::Relaxed))
        .fold(state, |state, ()| {
            let next = look(state);
            change.wait(Some(Instant::now() + every));
            next
        });
}

#[cfg(test)]
#[path = "tests/wake.rs"]
mod tests;
