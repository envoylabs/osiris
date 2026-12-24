//! Where the home directory is, and that a configured path's leading
//! `~/` is the home directory: the one statement of each, for every
//! place that needs the directory or reads such a path.

use std::path::{Path, PathBuf};

/// The home directory, as the environment gives it in `HOME`.
pub fn dir() -> Option<PathBuf> {
    named(std::env::var_os("HOME"))
}

/// The home directory that `HOME`'s value names: `None` where it is
/// unset, and where it is set to nothing, which names no directory.
fn named(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    value.filter(|h| !h.is_empty()).map(PathBuf::from)
}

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

/// `path`, which names a directory, written out as [`under`] does, with
/// a bare `~` being the home directory itself.
pub fn at_or_under(path: &str, home: Option<&Path>) -> Option<PathBuf> {
    match path {
        "~" => home.map(Path::to_path_buf),
        _ => under(path, home),
    }
}

#[cfg(test)]
#[path = "tests/home.rs"]
mod tests;
