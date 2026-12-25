//! Stand-ins for the programs `ris` runs: an agent tool, a build tool,
//! an installed `ris`.
//!
//! A test says what its stand-in does as a shell script, and
//! [`stand_in`] puts it where the test wants the program: the script
//! beside it, and the program itself as a link to one committed file,
//! `tests/fixtures/stand-in`, which gives the script to `/bin/sh`. No
//! test makes a file executable and has it run, because the operating
//! system holds back the first run of a program file it has not run
//! before, and those holds queue behind one another across the machine,
//! so that on a busy one a stand-in that does nothing does not start
//! within the tests' deadline. `tests/stand_ins.rs` holds the tests to
//! it.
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
//! So the committed file is held back the first time it is run in a
//! checkout, and a script a test wrote and ran itself was held back in
//! every run of the test.

use std::path::{Path, PathBuf};

/// The executable name shared by the runner configuration and its stand-in.
pub const AGENT_PROGRAM: &str = "fake-agent";

/// Where a seat's stop file is, from the project's root, up to the
/// seat's name, which ends it: a literal, so that the script's line
/// ([`until_stopped`]) and the path ([`stop_file`]) are both made of it.
macro_rules! stop_file_before_seat {
    () => {
        ".osiris/stop-"
    };
}

/// A line of a stand-in agent's script that waits until the test tells
/// the seat to stop, by writing its stop file ([`stop_file`]): a literal,
/// so that a script that is a constant is made of it with `concat!`.
macro_rules! until_stopped {
    () => {
        concat!(
            "while [ ! -f \"$RIS_ROOT/",
            $crate::common::stop_file_before_seat!(),
            "$RIS_AGENT\" ]; do sleep 0.05; done\n"
        )
    };
}
pub(crate) use {stop_file_before_seat, until_stopped};

/// The file whose being there tells the stand-in agent of `seat`, in the
/// project at `root`, to stop waiting ([`until_stopped`]).
pub fn stop_file(root: &Path, seat: &str) -> PathBuf {
    root.join(format!(concat!(stop_file_before_seat!(), "{}"), seat))
}

/// A line of a stand-in's script that waits until the shell test `ready`
/// (such as `[ -f "$path" ]`) holds, bounded by the tests' deadline
/// ([`super::DEADLINE`]) as a test's own waits are: when it passes, the
/// stand-in says on standard error that it waited for `what` and exits
/// with status 1. `what` holds no double quote.
pub fn until_ready(ready: &str, what: &str) -> String {
    let deadline = super::DEADLINE;
    let tries = deadline.as_millis() / 50;
    format!(
        "n=0; until {ready}; do if [ $n -ge {tries} ]; then \
         echo \"timed out after {deadline:?} waiting for {what}\" >&2; exit 1; fi; \
         sleep 0.05; n=$((n+1)); done\n"
    )
}

/// The committed file every stand-in is a link to.
const RUNS_ITS_SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/stand-in");

/// Where the script of the stand-in at `at` is kept: beside it, named
/// as it is with `.sh` after. The committed file reads it from there.
fn script_of(at: &Path) -> PathBuf {
    PathBuf::from(format!("{}.sh", at.display()))
}

/// Put a stand-in for a program at `at`, which does what the shell
/// script `body` says when it is run, with the arguments and the
/// environment it was run with. Called again for the same place, it
/// gives the stand-in the new script.
pub fn stand_in(at: &Path, body: &str) {
    let script = script_of(at);
    std::fs::write(&script, body).unwrap_or_else(|e| panic!("writing {}: {e}", script.display()));
    let linked = std::fs::read_link(at).is_ok_and(|to| to == Path::new(RUNS_ITS_SCRIPT));
    if !linked {
        std::os::unix::fs::symlink(RUNS_ITS_SCRIPT, at)
            .unwrap_or_else(|e| panic!("linking {}: {e}", at.display()));
    }
}
