//! `ris seat pause` and `resume`: the person stops seats at the end of
//! what they hold, without typing into an agent's prompt.

use crate::common;
use common::{Run, ris};
use std::fs;
use std::path::Path;
use std::process::Command;

/// `git <args>` in `dir`, which is to succeed.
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

#[test]
fn a_paused_seat_finishes_its_item_and_takes_nothing_new() {
    let dir = std::env::temp_dir().join(format!("ris-pause-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("README"), "base\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init"]);
    // The merge of the item handed over runs the project's checks: one
    // that passes.
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "pause"]);
    ok(&dir, "person", &["item", "add", "one", "--no-checks"]);
    ok(&dir, "person", &["item", "add", "two", "--no-checks"]);
    let heron = "heron";
    ok(&dir, heron, &["claim", "I-1"]);

    let r = ris(&dir, heron, &["seat", "pause", "--all"]);
    assert_eq!(r.status.code(), Some(2), "an agent cannot pause seats");
    let r = ris(&dir, "person", &["seat", "pause", "nobody"]);
    assert!(!r.status.success(), "an unknown seat is refused");

    let out = ok(&dir, "person", &["seat", "pause", "--all"]);
    assert!(out.contains("heron finishes I-1"), "{out}");
    let status = ok(&dir, "person", &["status"]);
    assert!(
        status
            .lines()
            .any(|l| l.starts_with("heron") && l.contains("holds I-1") && l.contains("paused")),
        "{status}"
    );

    // It finishes what it holds...
    fs::write(dir.join("note.txt"), "done\n").unwrap();
    git(&dir, &["add", "note.txt"]);
    git(
        &dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: one",
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
    common::lands(&dir, heron, &["done", "I-1", "--evidence", "note.txt"]);
    // ...and takes nothing new.
    let r = ris(&dir, heron, &["claim", "I-2"]);
    assert_eq!(r.status.code(), Some(2));
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(err.contains("heron is paused by the person"), "{err}");
    assert!(err.contains("ris seat resume heron"), "{err}");

    ok(&dir, "person", &["seat", "resume", "heron"]);
    ok(&dir, heron, &["claim", "I-2"]);
    let status = ok(&dir, "person", &["status"]);
    assert!(
        status
            .lines()
            .any(|l| l.starts_with("wren") && l.contains("paused")),
        "wren stays paused: {status}"
    );
}
