//! A `ris merge` that finds the merge lock held says which merge holds
//! it while it waits, and not only once it has ended. The merge runs in
//! a worker apart from the command (D-229); the line the worker prints
//! reaches the command's own error output as it is printed, with the
//! lock still held.

use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
/// lock, a phase open, and rook's item `I-1` done and committed in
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
    ok(&rook, "rook", &["done", "I-1"]);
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
    // `Command` is built through `&mut self`: std offers no other way.
    let mut command = common::ris_command(&rook, Some("rook"));
    let mut merge = command
        .args(["merge", "I-1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let err = merge.stderr.take().unwrap();
    let (said, heard) = std::sync::mpsc::channel();
    // The first line is read apart, so a merge that says nothing while
    // it waits fails the test at the deadline rather than hanging it.
    std::thread::spawn(move || {
        let first = std::io::BufReader::new(err).lines().next();
        let _ = said.send(first.and_then(Result::ok));
    });
    let line = heard
        .recv_timeout(common::DEADLINE)
        .expect("the waiting merge to say what it waits for");
    assert_eq!(
        line.as_deref(),
        Some("waiting for the merge lock: I-9 (wren) is merging; this merge goes on when it ends")
    );
    assert_eq!(
        ris::merge_lock::holder(&main),
        Some(holder),
        "the line came while the lock was still held"
    );
    drop(held);
    let out = common::finish(merge, "ris merge I-1");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("I-1 merged at "), "{text}");
    let _ = fs::remove_dir_all(&base);
}
