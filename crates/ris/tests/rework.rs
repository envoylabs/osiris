//! An item names the merged work it corrects (`ris item add --reworks`):
//! refused for work not merged, holding nothing back, shown at both
//! ends by `ris show` and drawn as an edge of its own in the graph; and
//! `ris item changed` names the item that last changed a line.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::common;
use common::{Run, ris};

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

fn json(dir: &Path, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str::<Value>(&ok(dir, "person", &all)).unwrap()["data"].clone()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn an_item_reworks_merged_work_and_a_line_names_the_item_that_changed_it() {
    let dir = std::env::temp_dir().join(format!("ris-rework-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("notes.txt"), "base line\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]).trim().to_owned();
    ok(&dir, "person", &["init", "--local"]);
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\nphase_branches = false\n\
         [agents.heron]\nrole = \"lead\"\n",
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "rework"]);
    ok(&dir, "person", &["item", "add", "first"]);

    // Work not merged is not reworked: its fault is a finding.
    let refused = ris(&dir, "heron", &["item", "add", "fix", "--reworks", "I-1"]);
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("I-1 has not merged"), "{said}");
    assert!(said.contains("--kind finding --about I-1"), "{said}");

    ok(&dir, "heron", &["claim", "I-1"]);
    fs::write(dir.join("notes.txt"), "base line\nfirst's line\n").unwrap();
    git(&dir, &["add", "notes.txt"]);
    git(
        &dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: first",
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
    common::lands(&dir, "heron", &["done", "I-1"]);
    ok(
        &dir,
        "heron",
        &["item", "add", "fix first", "--reworks", "I-1"],
    );

    // The link holds nothing back, and depends_on keeps its form.
    let fix = json(&dir, &["show", "I-2"]);
    assert_eq!(fix["state"], "ready");
    assert_eq!(fix["reworks"], "I-1");
    assert_eq!(fix["depends_on"], serde_json::json!([]));
    assert_eq!(fix["reworked_by"], serde_json::json!([]));
    assert_eq!(
        json(&dir, &["show", "I-1"])["reworked_by"],
        serde_json::json!(["I-2"])
    );
    assert!(ok(&dir, "heron", &["ready"]).contains("I-2"));
    assert!(ok(&dir, "person", &["show", "I-2"]).contains("\n  reworks: I-1\n"));
    assert!(ok(&dir, "person", &["show", "I-1"]).contains("\n  reworked by: I-2\n"));

    // The graph draws it as an edge of its own kind.
    let edges = json(&dir, &["summary"])["graph"]["edges"].clone();
    assert!(
        edges
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["from"] == "I-1" && e["to"] == "I-2" && e["kind"] == "reworks"),
        "{edges}"
    );
    assert!(
        ok(&dir, "person", &["summary"]).contains("└┈┈ I-2"),
        "the rework edge is drawn"
    );

    // The line I-1's commit added names I-1; the base line, no item.
    let line = json(&dir, &["item", "changed", "notes.txt:2"]);
    assert_eq!(line["item"], "I-1");
    assert_eq!(line["line"], 2);
    let line = json(&dir, &["item", "changed", "notes.txt:1"]);
    assert_eq!(line["item"], Value::Null);
    assert_eq!(line["commit"], base.as_str());
    assert!(
        ok(&dir, "heron", &["item", "changed", "notes.txt:1"]).ends_with("which is no item's\n")
    );
    let bad = ris(&dir, "heron", &["item", "changed", "notes.txt"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("<path>:<line>"));
}

/// With trailers off, a line is found to be an item's only by the merge
/// the log records, so this holds that lookup alone: a merge given a
/// short hash is recorded at the full one and found by it. A commit
/// whose trailer names an item that has not merged names no item.
#[test]
fn a_line_is_found_by_its_merge_recorded_at_the_full_hash() {
    let dir = std::env::temp_dir().join(format!("ris-rework-hash-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("notes.txt"), "base line\n").unwrap();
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
        "denylist = [\"example client\"]\ndocs_item = false\nphase_branches = false\n\
         trailers = false\n[agents.heron]\nrole = \"lead\"\n",
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "rework"]);
    ok(&dir, "person", &["item", "add", "first"]);
    ok(&dir, "heron", &["claim", "I-1"]);
    fs::write(dir.join("notes.txt"), "base line\nfirst's line\n").unwrap();
    git(&dir, &["commit", "-q", "-am", "feat: first"]);
    let full = git(&dir, &["rev-parse", "HEAD"]).trim().to_owned();
    let short = &full[..7];
    // heron hands I-1 over paused at its commit: done, its merge left to
    // the person's `ris merge`.
    ok(&dir, "person", &["down", "--at-commit", "heron"]);
    let held = common::worked(&dir, "heron", &["done", "I-1"]);
    assert!(!held.status.success(), "the merge waits for ris up");

    // A name that is no commit is refused.
    let bad = common::worked(&dir, "person", &["merge", "I-1", "--commit", "no-such-ref"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("names no commit"));

    common::lands(&dir, "person", &["merge", "I-1", "--commit", short]);
    let merged: Vec<Value> = String::from_utf8(ris(&dir, "person", &["log"]).stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|e| e["structure"]["event"] == "item_merged")
        .collect();
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert_eq!(merged[0]["structure"]["commit"], full.as_str());
    let line = json(&dir, &["item", "changed", "notes.txt:2"]);
    assert_eq!(line["item"], "I-1", "{line}");

    // A done item's commit, not merged, whose trailer names it.
    ok(&dir, "person", &["item", "add", "second"]);
    ok(&dir, "person", &["seat", "resume", "heron"]);
    ok(&dir, "heron", &["claim", "I-2"]);
    ok(&dir, "person", &["down", "--at-commit", "heron"]);
    fs::write(
        dir.join("notes.txt"),
        "base line\nfirst's line\nsecond's line\n",
    )
    .unwrap();
    git(
        &dir,
        &[
            "commit",
            "-q",
            "-am",
            "feat: second",
            "-m",
            "Item: I-2\nAgent: heron",
        ],
    );
    let held = common::worked(&dir, "heron", &["done", "I-2"]);
    assert!(!held.status.success(), "the merge waits for ris up");
    let line = json(&dir, &["item", "changed", "notes.txt:3"]);
    assert_eq!(line["item"], Value::Null, "{line}");
}
