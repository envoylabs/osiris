use super::{
    NumstatRecord, git, head, is_hash, is_repository, lines_changed, numstat, numstat_record,
    status,
};
use ris_core::primitives::MergedLines;

use crate::git_identity as identity;

/// A word is a commit's hash where it is 40 or 64 hex digits, and only
/// then.
#[test]
fn a_hash_is_forty_or_sixty_four_hex_digits() {
    assert!(is_hash(&"a1".repeat(20)));
    assert!(is_hash(&"F0".repeat(32)));
    assert!(!is_hash(&"a".repeat(39)));
    assert!(!is_hash(&"a".repeat(41)));
    assert!(!is_hash(&format!("{}g", "a".repeat(39))));
    assert!(!is_hash(""));
}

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

/// One record of `git diff --numstat` gives its counts and its whole
/// path, a tab in the path included; a binary file's `-` counts none,
/// and a record of another form gives nothing.
#[test]
fn a_numstat_record_gives_its_counts_and_its_path() {
    let record = |added, removed, path| {
        Some(NumstatRecord {
            added,
            removed,
            path,
        })
    };
    assert_eq!(numstat_record("3\t1\tsrc/a.rs"), record(3, 1, "src/a.rs"));
    assert_eq!(
        numstat_record("10\t0\tdocs/b\tc.md"),
        record(10, 0, "docs/b\tc.md")
    );
    assert_eq!(numstat_record("-\t-\tlogo.png"), record(0, 0, "logo.png"));
    assert_eq!(numstat_record("3\t1"), None);
    assert_eq!(numstat_record("x\t1\tsrc/a.rs"), None);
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

/// Reading a worktree's state writes nothing to its index, so it holds
/// no lock another git could fail on, where a plain `git status` in the
/// same worktree writes out the stat information it refreshed. A
/// tracked file's time is moved back, so the index's cached stat
/// information no longer matches it and a refresh has something to
/// write.
#[test]
fn reading_a_worktree_s_state_leaves_its_index_unwritten() {
    let dir = crate::scratch::dir("git-status-no-lock");
    let run = |args: &[&str]| git(&dir, args);
    crate::git_apart::repository(run);
    run(&["config", "user.name", identity::NAME]).unwrap();
    run(&["config", "user.email", identity::EMAIL]).unwrap();
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&["add", "a.txt"]).unwrap();
    run(&["commit", "--no-gpg-sign", "-q", "-m", "base"]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(dir.join("a.txt"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
        .unwrap();
    let index = || std::fs::read(dir.join(".git/index")).unwrap();
    let before = index();

    assert_eq!(status(&dir, &[]), Ok(String::new()));
    assert_eq!(index(), before, "reading the state wrote the index");
    assert_eq!(run(&["status", "--porcelain"]), Ok(String::new()));
    assert_ne!(index(), before, "a plain git status refreshes the index");
    std::fs::remove_dir_all(dir).unwrap();
}
