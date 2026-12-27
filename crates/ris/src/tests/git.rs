use super::{git, head, is_repository, lines_changed, numstat};
use ris_core::primitives::MergedLines;

use crate::git_identity as identity;

#[test]
fn repository_and_head_follow_git_initialization_and_commit() {
    let dir = crate::scratch::dir("git-repository-and-head");
    assert!(!is_repository(&dir));

    let run = |args: &[&str]| git(&dir, args);
    crate::git_apart::repository(run);
    assert!(is_repository(&dir));
    assert!(head(&dir).is_err());

    run(&["config", "user.name", identity::NAME]).unwrap();
    run(&["config", "user.email", identity::EMAIL]).unwrap();
    run(&["commit", "--no-gpg-sign", "--allow-empty", "-m", "base"]).unwrap();
    assert_eq!(
        head(&dir).unwrap(),
        run(&["log", "-1", "--format=%H"]).unwrap()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// What `git diff --numstat` prints is summed over its files, a binary
/// file counting no line; output of another form gives no count.
#[test]
fn numstat_sums_each_file_s_lines_and_counts_a_binary_file_as_none() {
    let lines = |added, removed| Some(MergedLines { added, removed });
    assert_eq!(numstat(""), lines(0, 0));
    assert_eq!(
        numstat("3\t1\tsrc/a.rs\n10\t0\tdocs/b\tc.md\n-\t-\tlogo.png"),
        lines(13, 1)
    );
    assert_eq!(numstat("3\t1"), None);
    assert_eq!(numstat("fatal: bad revision"), None);
}

/// A commit's lines are counted against its parent; a commit with no
/// parent has none to count against.
#[test]
fn a_commit_s_lines_are_counted_against_its_parent() {
    let dir = crate::scratch::dir("git-lines-changed");
    let run = |args: &[&str]| git(&dir, args);
    crate::git_apart::repository(run);
    run(&["config", "user.name", identity::NAME]).unwrap();
    run(&["config", "user.email", identity::EMAIL]).unwrap();
    let commit = |text: &str| {
        std::fs::write(dir.join("a.txt"), text).unwrap();
        run(&["add", "a.txt"]).unwrap();
        run(&["commit", "--no-gpg-sign", "-q", "-m", "change"]).unwrap();
        head(&dir).unwrap()
    };
    let first = commit("one\ntwo\nthree\n");
    let second = commit("one\n2\nthree\nfour\n");
    assert_eq!(lines_changed(&dir, &first), None);
    assert_eq!(
        lines_changed(&dir, &second),
        Some(MergedLines {
            added: 2,
            removed: 1
        })
    );
    std::fs::remove_dir_all(dir).unwrap();
}
