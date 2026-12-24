//! A configured path's leading `~/` is the home directory: the one
//! statement of it, for every place that reads such a path.

use std::path::{Path, PathBuf};

/// `path` with a leading `~/` written out under `home`, and a path
/// with none as it is. `None` where the path has one and there is no
/// home directory to write it out under.
pub fn under(path: &str, home: Option<&Path>) -> Option<PathBuf> {
    match path.strip_prefix("~/") {
        Some(rest) => Some(home?.join(rest)),
        None => Some(PathBuf::from(path)),
    }
}

/// `path` with a leading `~/` written out under `home` ([`under`]), and
/// as it is written where there is no home directory.
pub fn expanded(path: &str, home: Option<&Path>) -> PathBuf {
    under(path, home).unwrap_or_else(|| PathBuf::from(path))
}

#[cfg(test)]
#[path = "tests/home.rs"]
mod tests;
