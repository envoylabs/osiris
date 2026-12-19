//! The locks processes hold on files, and the probes of them: a seat's
//! run and its wait, a command's work, the merge. An owner holds its
//! lock exclusively for as long as it lives, and the operating system
//! frees it however the process ends, so a lock that is owned says a
//! process is alive.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

/// What came of one try at a process's lock, which its owner holds
/// exclusively for as long as it lives and which a probe ([`owned`])
/// only ever holds shared, for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The lock is now held through the file.
    Taken,
    /// Another process owns it: it is held exclusively.
    Owned,
    /// Only a probe holds it, so it is free in a moment.
    Probed,
}

/// One try at the lock on `file`: taken, owned by another process, or
/// held shared by a probe only. A probe never holds it exclusively, so a
/// lock that can be held shared has no owner.
pub fn try_hold(file: &File) -> std::io::Result<Hold> {
    match file.try_lock() {
        Ok(()) => return Ok(Hold::Taken),
        Err(TryLockError::Error(e)) => return Err(e),
        Err(TryLockError::WouldBlock) => {}
    }
    match file.try_lock_shared() {
        Ok(()) => {
            file.unlock()?;
            Ok(Hold::Probed)
        }
        Err(TryLockError::WouldBlock) => Ok(Hold::Owned),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Take the lock on `file` for a process that owns it while it lives:
/// `false` when another process owns it. A probe that holds it at the
/// moment is waited out, since a probe holds it only to look.
pub fn hold(file: &File) -> std::io::Result<bool> {
    loop {
        match try_hold(file)? {
            Hold::Taken => return Ok(true),
            Hold::Owned => return Ok(false),
            Hold::Probed => std::thread::yield_now(),
        }
    }
}

/// Own the lock on the file at `path`, made if it is not there, and
/// name this process in it, for as long as the file returned is held;
/// `None` when another process owns it, whose file is left as it is.
pub fn own(path: &Path) -> std::io::Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    if !hold(&file)? {
        return Ok(None);
    }
    std::fs::write(path, format!("{}\n", std::process::id()))?;
    Ok(Some(file))
}

/// Let go of the lock held through `file`, in a process that lives on:
/// the lock is free when this returns. Closing the file is not enough
/// for that. The lock belongs to the open file and not to the handle,
/// and a child process that another thread is starting holds a copy of
/// every open file from its start until it runs its own program, so a
/// lock that was only closed stays held for that long, and a probe made
/// at once finds it held. Unlocking frees it for every copy. A process
/// that ends cannot do this, and a child it was starting may hold its
/// lock a moment longer.
pub fn let_go(file: File) -> std::io::Result<()> {
    file.unlock()
}

/// Whether the lock on the file at `path` is owned by a process, probed
/// shared so that the probe never keeps its owner from taking it; `None`
/// when the file cannot be opened or the lock cannot be tried.
pub fn owned(path: &Path) -> Option<bool> {
    let file = OpenOptions::new().read(true).open(path).ok()?;
    match file.try_lock_shared() {
        // The probe's own hold is let go of, not left to the closing of
        // its file ([`let_go`]).
        Ok(()) => let_go(file).ok().map(|()| false),
        Err(TryLockError::WouldBlock) => Some(true),
        Err(TryLockError::Error(_)) => None,
    }
}

/// Whether any process holds the lock on the file at `path`, shared or
/// exclusively: for a lock its holders take shared, which [`owned`]
/// would find free. The probe holds it exclusively for a moment, which
/// a process beginning to hold it just waits out, and lets go of
/// ([`let_go`]) so that it is not left held by the probe. No file is no
/// holder.
pub fn held(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    match file.try_lock() {
        // Where the probe's hold cannot be let go of, the lock is held.
        Ok(()) => let_go(file).is_err(),
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

#[cfg(test)]
#[path = "tests/lock.rs"]
mod tests;
