//! A directory of the test's own. No test depends on the machine it
//! runs on, so each makes its own directory and names it in its
//! canonical form: the system's temporary directory may be reached
//! through a link, and git and `ris` print the path the link leads to.

use std::fs;
use std::path::PathBuf;

/// The path of a directory of the tests' own, named for `name` and this
/// process under the system's temporary directory in its canonical form.
/// Nothing is done there: for a path asked for more than once.
pub fn place(name: &str) -> PathBuf {
    std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ris-{name}-{}", std::process::id()))
}

/// [`place`], with nothing there: what an earlier run left is removed,
/// and the directory is not made. For a test whose first step makes it,
/// as a copy of a built project does.
pub fn fresh(name: &str) -> PathBuf {
    let dir = place(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// [`fresh`], made: an empty directory of the test's own.
pub fn scratch(name: &str) -> PathBuf {
    let dir = fresh(name);
    fs::create_dir_all(&dir).unwrap();
    dir
}
