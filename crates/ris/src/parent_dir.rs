//! Making the directory a file is to go in, before the file is made or
//! opened.

use std::path::Path;

/// Make the directory `path` is in, and every directory above it, where
/// they are not there; nothing where `path` has no directory.
pub fn made(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/parent_dir.rs"]
mod tests;
