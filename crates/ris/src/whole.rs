//! Putting a file in place whole: it is written under a name of its
//! own beside where it goes and renamed there, so a reader never sees
//! half of it, and a wait following the directory is told once, by the
//! rename.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Put `bytes` in place at `path`, whole.
pub fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    put_with(path, |file| (&*file).write_all(bytes)).map(drop)
}

/// Put a file in place at `path`, whole, as `fill` leaves it: `fill` is
/// given the file under its own name, to write and, where the file is
/// to be in place already locked, to lock. Returns the file, still open,
/// so a lock taken on it is held on.
pub fn put_with(
    path: &Path,
    fill: impl FnOnce(&File) -> std::io::Result<()>,
) -> std::io::Result<File> {
    let fresh = fresh_name(path, std::process::id());
    let file = File::create(&fresh)?;
    fill(&file)?;
    std::fs::rename(&fresh, path)?;
    Ok(file)
}

/// The name a file bound for `path` is written under by process `pid`:
/// beside it, so the rename stays within one directory, hidden, and no
/// other process's.
fn fresh_name(path: &Path, pid: u32) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{pid}"))
}

#[cfg(test)]
#[path = "tests/whole.rs"]
mod tests;
