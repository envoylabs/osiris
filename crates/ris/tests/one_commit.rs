//! At width one, as from a worktree, an item merges as exactly one
//! commit, as git counts the commits: from the last merge recorded in
//! the phase, or from where the phase branch left the main line before
//! the first. Which merges are counted from, and what each count is
//! said as, are `cmd::merge`'s function tests.

use crate::common;
use common::built::git;
use common::ris;

use std::fs;
use std::path::{Path, PathBuf};

fn ok(dir: &Path, agent: &str, args: &[&str]) {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(dir: &Path, file: &str, item: &str) {
    fs::write(dir.join(file), format!("{file}\n")).unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {file}"),
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ],
    );
}

/// The project [`setup`] copies, built once.
const PROJECT: common::Build = common::Build {
    name: "one-commit",
    make: project,
};

/// A repository on `main` with a project in it, the lead `heron`, a
/// commit on the main line before the phase opens, which is not counted,
/// and the phase open with two items whose check is `ok`. The main
/// checkout is on the phase branch: work at width one there, the layout
/// before D-43, which a merge still accepts as it is.
fn project(dir: &Path) {
    common::built::repository(dir, common::built::README, common::built::Init::Local);
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n",
    )
    .unwrap();
    commit(dir, "before.txt", "none");
    common::built::person(dir, &["phase", "open", "one commit each"]);
    git(dir, &["switch", "-q", "phase/P-1"]);
    common::built::person(dir, &["item", "add", "first", "--check", "ok"]);
    common::built::person(dir, &["item", "add", "second", "--check", "ok"]);
}

fn setup() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-one-commit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    PROJECT.copy_to(&dir)
}

/// heron's `ris done` of `item`, with the checks and the merge it hands
/// over waited for ([`common::worked`]).
fn done(dir: &Path, item: &str) -> std::process::Output {
    common::worked(dir, "heron", &["done", item])
}

/// What refused heron's hand-over of `item`, its checks or its merge.
fn refusal(dir: &Path, item: &str) -> String {
    let out = done(dir, item);
    assert!(!out.status.success(), "the hand-over of {item} should fail");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// heron's hand-over of `item` lands.
fn lands(dir: &Path, item: &str) {
    let out = done(dir, item);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Git finds where to count from and counts: two commits from where the
/// phase left the main line before the first merge, and two from that
/// merge after it, are refused; each made one lands.
#[test]
fn an_item_is_one_commit_from_the_phase_start_and_from_each_merge() {
    let dir = setup();
    let heron = "heron";

    ok(&dir, heron, &["claim", "I-1"]);
    commit(&dir, "a.txt", "I-1");
    commit(&dir, "b.txt", "I-1");
    let err = refusal(&dir, "I-1");
    assert!(
        err.contains("2 commits since where the phase left main"),
        "{err}"
    );
    git(&dir, &["reset", "-q", "--soft", "HEAD~2"]);
    commit(&dir, "a.txt", "I-1");
    lands(&dir, "I-1");

    ok(&dir, heron, &["claim", "I-2"]);
    commit(&dir, "c.txt", "I-2");
    commit(&dir, "d.txt", "I-2");
    let err = refusal(&dir, "I-2");
    assert!(err.contains("2 commits since the last merge"), "{err}");
    git(&dir, &["reset", "-q", "--soft", "HEAD~2"]);
    commit(&dir, "c.txt", "I-2");
    lands(&dir, "I-2");
}
