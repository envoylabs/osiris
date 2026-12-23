//! Whether a process holds a file's lock, as a test finds out without
//! taking the lock from the process that owns it.

use std::fs;
use std::path::Path;

/// Whether a process holds the lock on the file at `path` exclusively,
/// as its owner does: a probe that asks for it shared cannot take it,
/// and never keeps the owner from it. `None` where the file cannot be
/// opened or the lock cannot be tried.
pub fn lock_owned(path: &Path) -> Option<bool> {
    let file = fs::File::open(path).ok()?;
    match file.try_lock_shared() {
        Ok(()) => Some(false),
        Err(fs::TryLockError::WouldBlock) => Some(true),
        Err(fs::TryLockError::Error(_)) => None,
    }
}

/// [`lock_owned`], where a file that cannot be probed is one nothing
/// holds.
pub fn locked(path: &Path) -> bool {
    lock_owned(path) == Some(true)
}
