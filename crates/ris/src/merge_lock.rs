//! The merge lock and the record of who holds it.
//!
//! Every merge onto a branch the seats share, an item's or a phase's
//! closing one, is made under one lock, so one moves the branch at a
//! time (`ris_store_sqlite::MergeLock`). A merge that takes it records
//! beside it what it merges and for which seat, in `merge.holder`, and
//! holds that file's own lock exclusively for as long as it holds the
//! merge lock. The operating system frees both when the holder dies, so
//! a record whose lock is free names no one: a reader trusts the record
//! only while its lock is owned, as `ris status` reads a worker's
//! (`crate::status::owned`).
//!
//! A merge that finds the lock held says once, in one line, which merge
//! it waits for, and then waits for as long as that one holds it.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use crate::project::{CliError, DIR};

/// The lock's own file, under the project's state.
const LOCK: &str = "merge.lock";
/// The record of who holds it.
const HOLDER: &str = "merge.holder";

/// What holds the merge lock: the item it merges, or the phase it
/// closes, and the seat it does so for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// An item's id, or a phase's for a closing merge.
    pub of: String,
    pub seat: String,
}

/// Where the record of the holder is kept in the project at `root`.
pub fn holder_file(root: &Path) -> PathBuf {
    root.join(DIR).join(HOLDER)
}

/// The record's text for `holder`: its id and its seat, on one line.
pub fn record_text(holder: &Holder) -> String {
    format!("{} {}\n", holder.of, holder.seat)
}

/// The holder a record's text names, or `None` for text that names none.
pub fn parse(text: &str) -> Option<Holder> {
    match text.split_whitespace().collect::<Vec<_>>().as_slice() {
        [of, seat] => Some(Holder {
            of: (*of).to_owned(),
            seat: (*seat).to_owned(),
        }),
        _ => None,
    }
}

/// The merge that holds the lock in the project at `root`, as its record
/// names it while the record's lock is owned; `None` when no live merge
/// has recorded holding it.
pub fn holder(root: &Path) -> Option<Holder> {
    let file = holder_file(root);
    if crate::status::owned(&file) != Some(true) {
        return None;
    }
    parse(&fs::read_to_string(file).ok()?)
}

/// The line a merge prints when it finds the lock held by `holder`, or
/// by a merge that has recorded nothing.
pub fn waiting_line(holder: Option<&Holder>) -> String {
    match holder {
        Some(h) => format!(
            "waiting for the merge lock: {} ({}) is merging; this merge goes on when it ends",
            h.of, h.seat
        ),
        None => "waiting for the merge lock: another merge holds it; this merge goes on when it \
                 ends"
            .to_owned(),
    }
}

/// The merge lock, held with the record that names its holder. Dropped,
/// the record goes first and then the lock, so no record outlives the
/// lock it names a holder of.
pub struct Held {
    record: PathBuf,
    _record_lock: File,
    _lock: ris_store_sqlite::MergeLock,
}

impl Drop for Held {
    fn drop(&mut self) {
        // A record left behind names no one once its lock is free, so a
        // failure to remove it misleads no reader.
        let _ = fs::remove_file(&self.record);
    }
}

/// Take the merge lock in the project at `root` for `me`. Where another
/// merge holds it, `say` is given the line naming that merge, once, and
/// the lock is waited for, for as long as it is held.
pub fn take(root: &Path, me: &Holder, say: impl FnOnce(&str)) -> Result<Held, CliError> {
    let path = root.join(DIR).join(LOCK);
    let lock = match ris_store_sqlite::MergeLock::try_acquire(&path)? {
        Some(lock) => lock,
        None => {
            say(&waiting_line(holder(root).as_ref()));
            ris_store_sqlite::MergeLock::acquire(&path, std::time::Duration::from_secs(60))?
        }
    };
    let record = holder_file(root);
    let record_lock = put_record(&record, me)?;
    Ok(Held {
        record,
        _record_lock: record_lock,
        _lock: lock,
    })
}

/// Put the record naming `me` in place at `record`, whole and already
/// locked: it is written and locked under a name of its own and renamed
/// over `record`, so a reader that finds the record owned reads it
/// whole. Returns the file whose lock is to be held.
fn put_record(record: &Path, me: &Holder) -> Result<File, CliError> {
    use std::io::Write;
    let fresh = record.with_extension(format!("holder.{}", std::process::id()));
    let file = File::create(&fresh)?;
    file.lock()?;
    (&file).write_all(record_text(me).as_bytes())?;
    fs::rename(&fresh, record)?;
    Ok(file)
}

#[cfg(test)]
#[path = "tests/merge_lock.rs"]
mod tests;
