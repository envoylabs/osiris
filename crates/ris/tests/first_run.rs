//! `common::first_run` makes a program's first run once per test binary
//! and gives every caller its outcome, a failure included: a run that
//! does not end fails each caller after one bound, not one bound each.
//!
//! Each test runs `/bin/sh` through a link of its own, since the first
//! run is kept per program path; a link to a program already run starts
//! at once. The script appends a line to a file each time it runs, so
//! the number of lines is the number of runs that got as far as writing
//! it; a run stopped at the bound before it writes leaves no line.

use crate::common;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

/// A directory of the test's own, named in its canonical form, holding
/// a link to `/bin/sh` named `sh`. The directory and the link.
fn shell_link(name: &str) -> (PathBuf, PathBuf) {
    let dir = common::scratch(&format!("first-run-{name}"));
    let sh = dir.join("sh");
    std::os::unix::fs::symlink("/bin/sh", &sh).unwrap();
    (dir, sh)
}

/// How many runs of the script have written their line: the lines in
/// `runs`.
fn runs(dir: &std::path::Path) -> usize {
    fs::read_to_string(dir.join("runs"))
        .unwrap_or_default()
        .lines()
        .count()
}

/// The outcomes of two threads asking at once for the first run of `sh`
/// with `script`, under `bound`.
fn two_callers_at_once(
    sh: &std::path::Path,
    script: &str,
    bound: Duration,
) -> Vec<Result<Duration, String>> {
    std::thread::scope(|s| {
        let callers: Vec<_> = (0..2)
            .map(|_| s.spawn(|| common::first_run(sh, &["-c", script], bound)))
            .collect();
        callers.into_iter().map(|c| c.join().unwrap()).collect()
    })
}

#[test]
fn a_run_that_does_not_end_is_made_at_most_once_and_fails_every_caller() {
    let (dir, sh) = shell_link("hangs");
    let script = format!("echo ran >> {}/runs; exec sleep 600", dir.display());
    // The bound is what the test is about: the run passes it, and is
    // stopped, once. Under load the shell may be stopped before it has
    // written its line, so the count is held to at most one here, and to
    // exactly one by the test of a run that fails at once.
    let bound = Duration::from_secs(3);
    let outcomes = two_callers_at_once(&sh, &script, bound);
    assert!(outcomes.iter().all(Result::is_err), "{outcomes:?}");
    assert_eq!(outcomes[0], outcomes[1], "one outcome for both");
    let made = runs(&dir);
    assert!(
        made <= 1,
        "the run is made at most once; it was made {made} times"
    );
    // Asked again later, the failure stands and no run is made.
    let again = common::first_run(&sh, &["-c", &script], bound);
    assert_eq!(again, outcomes[0], "the same outcome");
    assert_eq!(runs(&dir), made, "no run is made again");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_run_that_fails_is_made_once_for_callers_at_once_and_fails_every_caller() {
    let (dir, sh) = shell_link("fails");
    let script = format!("echo ran >> {}/runs; exit 3", dir.display());
    let outcomes = two_callers_at_once(&sh, &script, common::DEADLINE);
    assert!(outcomes.iter().all(Result::is_err), "{outcomes:?}");
    assert_eq!(outcomes[0], outcomes[1], "one outcome for both");
    let made = runs(&dir);
    assert_eq!(made, 1, "the run is made once; it was made {made} times");
    let again = common::first_run(&sh, &["-c", &script], common::DEADLINE);
    assert_eq!(again, outcomes[0], "the same outcome");
    assert_eq!(runs(&dir), 1, "no run is made again");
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
