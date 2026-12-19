//! At width one, as from a worktree, an item merges as exactly one
//! commit: counted from the last merge recorded in the phase (whichever
//! phase the merged item was added in), or from where
//! the phase branch left the main line before the first.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
}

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

fn setup() -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ris-one-commit-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("README"), "base\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init", "--local"]);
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
    // A commit on the main line before the phase opens is not counted.
    commit(&dir, "before.txt", "none");
    ok(&dir, "person", &["phase", "open", "one commit each"]);
    // Work at width one in the main checkout, on the phase branch: the
    // layout before D-43, which a merge still accepts as it is.
    git(&dir, &["switch", "-q", "phase/P-1"]);
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    ok(&dir, "person", &["item", "add", "second", "--check", "ok"]);
    dir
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

#[test]
fn an_item_is_one_commit_from_the_phase_start_and_from_each_merge() {
    let dir = setup();
    let heron = "heron";

    ok(&dir, heron, &["claim", "I-1"]);
    // No commit carries the item yet: there is nothing to hand over.
    let none = ris(&dir, heron, &["done", "I1"]);
    assert!(!none.status.success(), "a hand-over with no commit");
    commit(&dir, "a.txt", "I-1");
    commit(&dir, "b.txt", "I-1");
    let err = refusal(&dir, "I1");
    assert!(
        err.contains("2 commits since where the phase left main"),
        "{err}"
    );
    // Evidence is shown by id, with or without the hyphen, in full or
    // by a prefix of at least eight characters.
    let shown = ris(&dir, "person", &["--json", "show", "I1"]);
    let v: serde_json::Value =
        serde_json::from_slice::<serde_json::Value>(&shown.stdout).unwrap()["data"].clone();
    let e = v["evidence"][0].as_str().unwrap().to_owned();
    let full = String::from_utf8(ris(&dir, "person", &["show", &e]).stdout).unwrap();
    assert!(full.contains("command: true"), "{full}");
    let short = format!("e{}", e[2..10].to_ascii_uppercase());
    assert_eq!(
        String::from_utf8(ris(&dir, "person", &["show", &short]).stdout).unwrap(),
        full
    );
    assert!(
        !ris(&dir, "person", &["show", "E-0000"]).status.success(),
        "too short to be an id"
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

/// An item carried over from an earlier phase and merged in this one
/// counts as this phase's merge: the next item is one commit from it,
/// not from where the phase left the main line.
#[test]
fn a_carried_over_items_merge_counts_for_the_next_item() {
    let dir = setup();
    let heron = "heron";
    ok(&dir, heron, &["claim", "I-1"]);
    commit(&dir, "a.txt", "I-1");
    lands(&dir, "I-1");
    // I-2 is left ready and carries over.
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    ok(&dir, "person", &["phase", "open", "the next phase"]);
    git(&dir, &["switch", "-q", "phase/P-2"]);
    ok(&dir, "person", &["item", "add", "third", "--check", "ok"]);
    ok(&dir, "person", &["item", "bring-in", "I-2"]);

    ok(&dir, heron, &["claim", "I-2"]);
    commit(&dir, "b.txt", "I-2");
    lands(&dir, "I-2");

    ok(&dir, heron, &["claim", "I-3"]);
    commit(&dir, "c.txt", "I-3");
    lands(&dir, "I-3");
}
