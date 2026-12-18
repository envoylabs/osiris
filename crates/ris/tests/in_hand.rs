//! What a seat has in hand: the items it claimed and the items it
//! finished that have not merged. A seat whose item is done and not
//! merged reads from `ris inbox` that it holds the item and what comes
//! next, its commit and then the merge; `ris status` shows it on the
//! item; once merged, the seat holds nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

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

fn json(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str::<Value>(&ok(dir, agent, &all)).unwrap()["data"].clone()
}

/// A repository of the test's own, in its canonical form, with two
/// builders, a phase open, one item, and rook's worktree; returns the
/// main checkout and rook's worktree.
fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("ris-in-hand-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let main = base.join("proj");
    fs::create_dir_all(&main).unwrap();
    let main = main.canonicalize().unwrap();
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
    // One check that always passes, as the other tests of the loop
    // declare it: what is tested here is what follows `ris done`.
    fs::write(
        main.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    ok(
        &main,
        "person",
        &["seat", "add", "rook", "--role", "builder"],
    );
    ok(
        &main,
        "person",
        &["seat", "add", "kite", "--role", "builder"],
    );
    ok(&main, "person", &["phase", "open", "in hand"]);
    ok(&main, "person", &["item", "add", "a task"]);
    ok(&main, "person", &["worktree", "rook"]);
    let rook = main.parent().unwrap().join("proj-rook");
    (main, rook)
}

/// rook's seat as `ris status --json` gives it.
fn rook_status(main: &Path) -> Value {
    json(main, "person", &["status"])["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap()
        .clone()
}

#[test]
fn a_done_item_not_merged_is_held_until_its_merge() {
    let (main, rook) = project("done");
    ok(&rook, "rook", &["claim", "I-1"]);
    let inbox = ok(&rook, "rook", &["inbox"]);
    assert!(
        inbox.contains("holding I-1") && inbox.contains("  next: finish it, then ris done I-1"),
        "{inbox}"
    );

    fs::write(rook.join("a.txt"), "a\n").unwrap();
    ok(&rook, "rook", &["done", "I-1"]);

    // Done and not committed: held, with its commit next, then the merge.
    let inbox = ok(&rook, "rook", &["inbox"]);
    let lines: Vec<&str> = inbox.lines().collect();
    assert!(
        lines[0].starts_with("holding I-1") && lines[0].contains("done"),
        "{inbox}"
    );
    assert_eq!(
        lines[1], "  next: commit it once, with its trailers, then ris merge I-1",
        "{inbox}"
    );
    assert_eq!(
        lines[2], "finish what you hold before you claim another",
        "{inbox}"
    );
    let data = json(&rook, "rook", &["inbox"]);
    assert_eq!(data["holding"][0]["id"], "I-1", "{data}");
    assert_eq!(data["holding"][0]["state"], "done", "{data}");
    assert_eq!(data["next"][0]["item"], "I-1", "{data}");

    // ris status shows the seat on the item, with its state.
    let r = rook_status(&main);
    assert_eq!(r["claim"], "I-1", "{r}");
    assert_eq!(r["claim_state"], "done", "{r}");
    let status = ok(&main, "person", &["status"]);
    assert!(status.contains("holds I-1 (done, not merged)"), "{status}");

    // Another seat holds nothing.
    let kite = ok(&main, "kite", &["inbox"]);
    assert!(
        kite.starts_with("holding nothing; see `ris ready`"),
        "{kite}"
    );

    // Committed: the merge is what is left.
    git(&rook, &["add", "-A"]);
    git(
        &rook,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a task",
            "-m",
            "Item: I-1\nAgent: rook",
        ],
    );
    let inbox = ok(&rook, "rook", &["inbox"]);
    assert_eq!(
        inbox.lines().nth(1),
        Some("  next: ris merge I-1"),
        "{inbox}"
    );

    // Merged: nothing in hand.
    ok(&rook, "rook", &["merge", "I-1"]);
    let inbox = ok(&rook, "rook", &["inbox"]);
    assert!(
        inbox.starts_with("holding nothing; see `ris ready`"),
        "{inbox}"
    );
    let r = rook_status(&main);
    assert!(r["claim"].is_null() && r["claim_state"].is_null(), "{r}");
}

/// A done item whose phase closed without its merge is not held: no
/// merge is left to carry it to, so the seat is not told to finish it,
/// with no phase open or in the phase opened after.
#[test]
fn a_done_item_of_a_closed_phase_is_not_held() {
    let (main, rook) = project("closed");
    ok(&rook, "rook", &["claim", "I-1"]);
    fs::write(rook.join("a.txt"), "a\n").unwrap();
    ok(&rook, "rook", &["done", "I-1"]);
    assert!(ok(&rook, "rook", &["inbox"]).starts_with("holding I-1"));

    // Closed with the item left done: what the test is about is what a
    // seat holds afterwards, so the close asks for no review.
    ok(
        &main,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    let nothing_held = |when: &str| {
        let inbox = ok(&rook, "rook", &["inbox"]);
        assert!(
            inbox.starts_with("holding nothing; see `ris ready`"),
            "{when}: {inbox}"
        );
        let data = json(&rook, "rook", &["inbox"]);
        assert_eq!(data["holding"].as_array().map(Vec::len), Some(0), "{data}");
        let r = rook_status(&main);
        assert!(r["claim"].is_null() && r["claim_state"].is_null(), "{r}");
    };
    nothing_held("with no phase open");
    ok(&main, "person", &["phase", "open", "the one after"]);
    nothing_held("in the phase after");
    assert_eq!(
        json(&main, "person", &["show", "I-1"])["state"],
        "done",
        "the item is as it was"
    );
}
