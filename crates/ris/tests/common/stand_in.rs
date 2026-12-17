//! Stand-ins for the programs `ris` runs: an agent tool, a build tool.
//!
//! A stand-in is a script committed under `tests/fixtures/stand-ins`,
//! which a test puts where it wants it as a link ([`stand_in`]). A test
//! does not write a script and have it run, because the operating
//! system holds back the first run of a program file it has not run
//! before, and those holds queue behind one another across the machine,
//! so that on a busy one a stand-in that does nothing does not start
//! within the tests' deadline.
//!
//! Measured on macOS (Darwin 25.5) on 2026-12-17, as the time from
//! starting a script that only exits to its end. A script just written
//! and run by its own path: 222 ms at the least, and 15 to 59 seconds
//! at the worst with nothing else doing the same; with eight threads
//! each running scripts of their own, a median of 16 seconds. The same
//! script run a second time: 3 ms. A script just written and given to
//! `/bin/sh` as an argument: 4 ms. A link just made to a program
//! already run: 1 to 3 ms. A committed script: 21 seconds the first
//! time it was run, 3 ms each time after, and 3 ms through each of
//! sixteen links just made to it.
//!
//! So a committed script is held back the first time it is run in a
//! checkout, and a script a test writes is held back in every run of
//! the test.

use std::path::{Path, PathBuf};

/// Where the committed stand-ins are.
const STAND_INS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/stand-ins");

/// The committed stand-in `name`.
pub fn stand_in_file(name: &str) -> PathBuf {
    Path::new(STAND_INS).join(name)
}

/// Put the committed stand-in `name` at `at`, as a link to it, so that
/// `ris` finds it on a PATH of the test's under the name of the program
/// it stands in for.
pub fn stand_in(name: &str, at: &Path) {
    let file = stand_in_file(name);
    assert!(file.is_file(), "no stand-in {}", file.display());
    std::os::unix::fs::symlink(&file, at)
        .unwrap_or_else(|e| panic!("linking {} to {name}: {e}", at.display()));
}
