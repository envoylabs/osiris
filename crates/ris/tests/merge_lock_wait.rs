//! A merge that finds the merge lock held says which merge holds it
//! while it waits, and not only once it has ended. The merge of an item
//! handed over runs in a worker apart from `ris done` (D-229, D-247),
//! which has returned; the line the worker prints is in its error
//! output as it is printed, with the lock still held.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common;
use common::{Run, ris};

/// git with an identity of the test's own, so that nothing depends on
/// the machine's git configuration.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
}

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// A repository of the test's own, in its canonical form, with two
/// builders, so that a merge is made from a worktree under the merge
/// lock, a phase open, and rook's item `I-1` committed in
/// rook's worktree; returns the base to remove, the main checkout and
/// rook's worktree.
fn project() -> (PathBuf, PathBuf, PathBuf) {
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ris-merge-lock-wait-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let main = base.join("proj");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    fs::write(main.join("README"), "base\n").unwrap();
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    ok(&main, "person", &["init", "--local"]);
    let config = main.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        ),
    )
    .unwrap();
    fs::write(
        main.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    for seat in ["rook", "kite"] {
        ok(&main, "person", &["seat", "add", seat, "--role", "builder"]);
    }
    ok(&main, "person", &["phase", "open", "lock"]);
    ok(&main, "person", &["item", "add", "a task"]);
    ok(&main, "person", &["worktree", "rook"]);
    let rook = base.join("proj-rook");
    ok(&rook, "rook", &["claim", "I-1"]);
    fs::write(rook.join("a.txt"), "a\n").unwrap();
    git(&rook, &["add", "-A"]);
    git(
        &rook,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a",
            "-m",
            "Item: I-1\nAgent: rook",
        ],
    );
    (base, main, rook)
}

#[test]
fn a_merge_waiting_for_the_lock_names_the_holder_while_it_waits() {
    let (base, main, rook) = project();
    let holder = ris::merge_lock::Holder {
        of: "I-9".into(),
        seat: "wren".into(),
    };
    let held = ris::merge_lock::take(&main, &holder, |line| {
        panic!("the lock is free before the merge: {line}")
    })
    .unwrap();
    let said = ok(&rook, "rook", &["done", "I-1"]);
    assert!(said.contains("I-1 handed over"), "{said}");
    let err = main.join(".osiris/work/I-1.done/err");
    let waiting =
        "waiting for the merge lock: I-9 (wren) is merging; this merge goes on when it ends";
    common::until("the waiting merge to say what it waits for", || {
        fs::read_to_string(&err).is_ok_and(|e| e.lines().any(|l| l == waiting))
    });
    assert_eq!(
        ris::merge_lock::holder(&main),
        Some(holder),
        "the line came while the lock was still held"
    );
    drop(held);
    common::until("the merge to land once the lock is let go", || {
        ok(&main, "person", &["show", "I-1"]).contains("merged")
    });
    let _ = fs::remove_dir_all(&base);
}
