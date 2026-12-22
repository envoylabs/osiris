//! The project built once for the tests that start from it
//! ([`common::Build`]): built the first time a test asks, however many
//! ask at once, and copied by its files where nothing in it names the
//! directory it was built in.

use crate::common;
use common::{Build, ris};

use std::fs;
use std::path::{Path, PathBuf};

/// Where each build of [`PROJECT`] leaves a directory of its own, outside
/// what it builds, so that a test can count the builds.
fn builds() -> PathBuf {
    std::env::temp_dir().join(format!("ris-built-test-builds-{}", std::process::id()))
}

/// A git repository with a project in it, and a directory in [`builds`]
/// for this build: the first number not taken, which a build that runs
/// at the same moment as another cannot also take, since making a
/// directory that is there fails.
fn project(dir: &Path) {
    common::built::git(dir, &["init", "-q", "-b", "main"]);
    common::built::person(dir, &["init", "--local"]);
    fs::create_dir_all(builds()).unwrap();
    let _ = (0..).find(|n: &u32| fs::create_dir(builds().join(n.to_string())).is_ok());
}

const PROJECT: Build = Build {
    name: "built-test",
    make: project,
};

/// A directory of this test's own, empty, in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-built-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(dir).unwrap()
}

#[test]
fn two_copies_do_not_see_each_others_writes_and_the_project_is_built_once() {
    // An earlier run given the same process id left its count here.
    let _ = fs::remove_dir_all(builds());
    let base = scratch("copies");
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| PROJECT.copy_to(&base.join("a")));
        let b = s.spawn(|| PROJECT.copy_to(&base.join("b")));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!(
        fs::read_dir(builds()).unwrap().count(),
        1,
        "two copies asked for at once, one build"
    );
    let added = ris(&a, "person", &["item", "add", "only in a"]);
    assert!(
        added.status.success(),
        "a copy is a project ris runs in: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    fs::write(a.join("only-in-a"), "").unwrap();
    let shown = |dir: &Path| ris(dir, "person", &["show", "I-1"]).status.success();
    assert!(shown(&a), "the item is in the copy it was added to");
    assert!(!shown(&b), "the other copy's store is its own");
    assert!(!shown(&PROJECT.shared()), "and so is the build's");
    assert!(!b.join("only-in-a").exists());
    assert!(!PROJECT.shared().join("only-in-a").exists());
}

/// What a worktree keeps where a checkout keeps its git directory.
fn a_worktree(dir: &Path) {
    fs::write(dir.join(".git"), "gitdir: elsewhere\n").unwrap();
}

/// A repository's git directory with a worktree recorded in it.
fn with_a_worktree(dir: &Path) {
    fs::create_dir_all(dir.join(".git/worktrees/seat")).unwrap();
    fs::write(dir.join(".git/worktrees/seat/gitdir"), "elsewhere\n").unwrap();
}

/// A repository's git directory with a remote in its configuration.
fn with_a_remote(dir: &Path) {
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(
        dir.join(".git/config"),
        "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = elsewhere\n",
    )
    .unwrap();
}

/// A project whose store holds the directory it was built in, as one
/// would where `ris` recorded the project's root.
fn names_its_root(dir: &Path) {
    fs::create_dir_all(dir.join(".osiris")).unwrap();
    fs::write(
        dir.join(".osiris/root"),
        format!("root = {}\n", dir.display()),
    )
    .unwrap();
}

/// A repository's git directory with neither.
fn plain(dir: &Path) {
    fs::create_dir_all(dir.join(".git/refs")).unwrap();
    fs::write(dir.join(".git/config"), "[core]\n\tbare = false\n").unwrap();
}

#[test]
fn a_project_that_names_where_it_was_built_is_not_copied() {
    let cases = [
        ("built-worktree", a_worktree as fn(&Path), "a worktree's"),
        (
            "built-worktrees",
            with_a_worktree,
            "names the repository's worktrees",
        ),
        ("built-remote", with_a_remote, "names a remote"),
        (
            "built-root",
            names_its_root,
            ".osiris/root holds the path it was built in",
        ),
    ];
    let base = scratch("refused");
    cases.into_iter().for_each(|(name, make, why)| {
        let build = Build { name, make };
        let said = build.copyable().expect_err(name);
        assert!(said.contains(why), "{name}: {said}");
        let copied = std::panic::catch_unwind(|| build.copy_to(&base.join(name)));
        assert!(copied.is_err(), "{name} was copied");
        assert!(!base.join(name).exists(), "{name}: nothing is copied");
    });
    let build = Build {
        name: "built-plain",
        make: plain,
    };
    assert_eq!(build.copyable(), Ok(()));
    let copy = build.copy_to(&base.join("plain"));
    assert_eq!(
        fs::read_to_string(copy.join(".git/config")).unwrap(),
        "[core]\n\tbare = false\n"
    );
}
