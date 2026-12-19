//! `common::first_run` makes a program's first run once per test binary
//! and gives every caller its outcome, a failure included: a run that
//! does not end fails each caller after one bound, not one bound each.
//!
//! Each test runs `/bin/sh` through a link of its own, since the first
//! run is kept per program path; a link to a program already run starts
//! at once. The script appends a line to a file each time it runs, so
//! the number of lines is the number of runs.

use crate::common;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

/// A directory of the test's own, named in its canonical form, holding
/// a link to `/bin/sh` named `sh`. The directory and the link.
fn shell_link(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ris-first-run-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(dir).unwrap();
    let sh = dir.join("sh");
    std::os::unix::fs::symlink("/bin/sh", &sh).unwrap();
    (dir, sh)
}

/// How many times the script has run: the lines in `runs`.
fn runs(dir: &std::path::Path) -> usize {
    fs::read_to_string(dir.join("runs"))
        .unwrap_or_default()
        .lines()
        .count()
}

#[test]
fn a_run_that_does_not_end_is_made_once_and_fails_every_caller() {
    let (dir, sh) = shell_link("hangs");
    let script = format!("echo ran >> {}/runs; exec sleep 600", dir.display());
    // The bound is what the test is about: the run passes it, and is
    // stopped, once.
    let bound = Duration::from_secs(3);
    let outcomes: Vec<_> = std::thread::scope(|s| {
        let callers: Vec<_> = (0..2)
            .map(|_| s.spawn(|| common::first_run(&sh, &["-c", &script], bound)))
            .collect();
        callers.into_iter().map(|c| c.join().unwrap()).collect()
    });
    assert!(outcomes.iter().all(Result::is_err), "{outcomes:?}");
    assert_eq!(outcomes[0], outcomes[1], "one outcome for both");
    assert_eq!(runs(&dir), 1, "the run is made once");
    // Asked again later, the failure stands and no run is made.
    assert!(common::first_run(&sh, &["-c", &script], bound).is_err());
    assert_eq!(runs(&dir), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_run_that_ends_well_is_made_once_and_says_how_long_it_took() {
    let (dir, sh) = shell_link("ends");
    let script = format!("echo ran >> {}/runs", dir.display());
    let first = common::first_run(&sh, &["-c", &script], common::DEADLINE);
    let again = common::first_run(&sh, &["-c", &script], common::DEADLINE);
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(first, again, "the same outcome");
    assert_eq!(runs(&dir), 1, "the run is made once");
    let _ = fs::remove_dir_all(&dir);
}
