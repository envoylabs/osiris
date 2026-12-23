//! A directory of a test's own, stated once for the library's tests, the
//! program's (`cmd/tests/own.rs`) and those of `ris-window`
//! (`crates/ris-window/src/tests/lib.rs`), so that every test that makes
//! files starts from an empty directory named in its canonical form.

use std::path::PathBuf;

/// An empty directory of the test's own under the system's temporary
/// directory, named in its canonical form. `name` is the test's, and no
/// other test's in this program; the process id keeps two programs, or
/// two runs, apart, and since process ids are reused, what an earlier
/// run left there is removed first.
pub fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's directory is made");
    std::fs::canonicalize(&dir).expect("the directory has a canonical name")
}
