//! `ris audit` is the open phase's review queue: an earlier phase's
//! unreviewed items are left out unless `--all` is asked for, so the
//! auditor's work is bounded by the phase. Recording a review is not
//! limited by phase.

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
        "{agent}: ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// `git <args>` in `dir`, which is to succeed.
fn git_in(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A commit of `note.txt`, written afresh, for `item`, with its trailers.
fn commit_note(dir: &Path, item: &str) {
    fs::write(dir.join("note.txt"), format!("{item} done\n")).unwrap();
    git_in(dir, &["add", "note.txt"]);
    git_in(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a note",
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ],
    );
}

fn queue(dir: &Path, agent: &str, args: &[&str]) -> Vec<String> {
    let mut all = vec!["--json", "audit"];
    all.extend_from_slice(args);
    let v: Value = serde_json::from_str(&ok(dir, agent, &all)).unwrap();
    v["data"]["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn audit_help_says_what_the_pick_and_the_place_of_a_finding_are() {
    // Help needs no project and no seat.
    let out = common::ris_command(Path::new(env!("CARGO_MANIFEST_DIR")), None)
        .args(["audit", "--help"])
        .run();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    let line = |flag: &str| {
        help.lines()
            .find(|l| l.trim_start().starts_with(flag))
            .unwrap_or_else(|| panic!("no {flag} in:\n{help}"))
            .to_owned()
    };
    assert!(
        line("--pick").contains("The spot check's pick number"),
        "{help}"
    );
    assert!(
        line("--place").contains("The one-based number of the place"),
        "{help}"
    );
}

#[test]
fn spot_picks_record_the_commit_and_route_findings() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ris-spot-pick-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&dir).run();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.name", "test"]);
    git(&["config", "user.email", "seat"]);
    fs::write(dir.join("tracked.rs"), "fn one() {}\nfn two() {}\n").unwrap();
    git(&["add", "tracked.rs"]);
    git(&["commit", "-m", "source"]);
    fs::write(dir.join("untracked.rs"), "fn ignored() {}").unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    let settings = fs::read_to_string(&config)
        .unwrap()
        .replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        )
        .replace("phase_branches = true", "phase_branches = false");
    fs::write(&config, &settings).unwrap();
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "sample"]);
    // I-1 is merged before the pick, so that a finding can be about
    // merged work. Its commit adds no function.
    ok(&dir, "person", &["item", "add", "delivered", "--no-checks"]);
    fs::write(dir.join("note.txt"), "done\n").unwrap();
    ok(&dir, "heron", &["claim", "I-1"]);
    git(&["add", "note.txt"]);
    git(&[
        "commit",
        "-m",
        "feat: delivered",
        "-m",
        "Item: I-1\nAgent: heron",
    ]);
    common::lands(&dir, "heron", &["done", "I-1", "--evidence", "note.txt"]);
    let commit = git(&["rev-parse", "HEAD"]);
    let data = |agent: &str, args: &[&str]| {
        let all = [&["--json"], args].concat();
        let json: Value = serde_json::from_str(&ok(&dir, agent, &all)).unwrap();
        json["data"].clone()
    };
    let first = data("wren", &["audit", "--spot-check"]);
    assert_eq!(first["commit"], commit);
    let places = first["places"].as_array().unwrap();
    assert_eq!(places.len(), 2);
    assert!(places.iter().all(|p| p["path"] == "tracked.rs"));
    let second = data("wren", &["audit", "--spot-check"]);
    assert!(second["places"].as_array().unwrap().is_empty());
    let number = first["pick"].to_string();
    let finding = [
        "audit",
        "--pick",
        &number,
        "--place",
        "1",
        "--finding",
        "clarify the function",
    ];
    // A finding about no item goes to the backlog: the item read back
    // has no phase and reworks nothing.
    assert!(ok(&dir, "wren", &finding).contains("added I-2 to backlog"));
    let unrelated = data("person", &["show", "I-2"]);
    assert_eq!(unrelated["phase"], Value::Null);
    assert_eq!(unrelated["reworks"], Value::Null);
    // One about an item of the phase goes into the phase, and reworks
    // the item only where it is merged.
    ok(&dir, "person", &["item", "add", "phase delivery"]);
    let about = |item: &'static str| [&finding[..], &["--about", item]].concat();
    assert!(ok(&dir, "wren", &about("I-3")).contains("added I-4 to P-1, about I-3"));
    let unmerged = data("person", &["show", "I-4"]);
    assert_eq!(unmerged["phase"], "P-1");
    assert_eq!(unmerged["reworks"], Value::Null);
    assert!(ok(&dir, "wren", &about("I-1")).contains("added I-5 to P-1, about I-1"));
    let merged = data("person", &["show", "I-5"]);
    assert_eq!(merged["phase"], "P-1");
    assert_eq!(merged["reworks"], "I-1");
    let report = ok(&dir, "person", &["report"]);
    assert!(report.contains("2 place(s), 3 finding item(s)"));
    let completion = data("wren", &["audit", "--review", "spot-check"]);
    assert_eq!(
        completion["raised"],
        serde_json::json!(["I-2", "I-4", "I-5"])
    );
    // The review reads each pick back from the log, with the commit
    // and the places recorded, and each finding with where it went.
    let review = data("person", &["phase", "review"]);
    assert_eq!(
        review["spot_check"],
        serde_json::json!({
            "state": "done", "places": 2, "items": 3, "seat": "wren"
        })
    );
    assert_eq!(review["spot_checks"][0]["pick"], first["pick"]);
    assert_eq!(review["spot_checks"][0]["commit"], commit);
    assert_eq!(review["spot_checks"][0]["places"], first["places"]);
    assert_eq!(review["spot_checks"][1]["pick"], second["pick"]);
    assert_eq!(review["spot_checks"][1]["commit"], commit);
    assert_eq!(review["spot_checks"][1]["places"], serde_json::json!([]));
    let went: Vec<_> = review["spot_findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| serde_json::json!([f["item"], f["about"], f["phase"], f["pick"], f["place"]]))
        .collect();
    assert_eq!(
        Value::Array(went),
        serde_json::json!([
            ["I-2", null, null, first["pick"], 1],
            ["I-4", "I-3", "P-1", first["pick"], 1],
            ["I-5", "I-1", "P-1", first["pick"], 1],
        ])
    );
    let said = ok(&dir, "person", &["phase", "review"]);
    let place = |n: usize| {
        let p = &places[n];
        format!(
            "\n  {}. tracked.rs:{}-{} {}",
            n + 1,
            p["start"],
            p["end"],
            p["function"].as_str().unwrap()
        )
    };
    let lines = format!(
        "\nspot check {number} at {commit}: 2 place(s){}{}\
         \nspot check {} at {commit}: 0 place(s)\
         \n  pick {number} place 1: I-2 in backlog: clarify the function\
         \n  pick {number} place 1: I-4 in P-1: clarify the function\
         \n  pick {number} place 1: I-5 in P-1: clarify the function",
        place(0),
        place(1),
        second["pick"]
    );
    assert!(said.contains(&lines), "{said}");
    fs::write(config, format!("{settings}\n[spot_check]\nscope = 'off'\n")).unwrap();
    assert!(ok(&dir, "wren", &["audit", "--spot-check"]).contains("off in configuration"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_audit_queue_is_the_open_phases_unless_all_is_asked_for() {
    let dir = std::env::temp_dir().join(format!("ris-audit-scope-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git_in(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("README"), "base\n").unwrap();
    git_in(&dir, &["add", "-A"]);
    git_in(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init"]);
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
    // `init` seats wren as the auditor.
    assert!(ok(&dir, "person", &["status"]).contains("wren"));
    // Each hand-over's merge runs the project's checks: one that passes.
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();

    // P-1 finishes an item nobody reviews.
    ok(&dir, "person", &["phase", "open", "first"]);
    ok(&dir, "person", &["item", "add", "old work", "--no-checks"]);
    ok(&dir, "heron", &["claim", "I-1"]);
    commit_note(&dir, "I-1");
    common::lands(&dir, "heron", &["done", "I-1", "--evidence", "note.txt"]);
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );

    // P-2 finishes one of its own.
    ok(&dir, "person", &["phase", "open", "second"]);
    ok(&dir, "person", &["item", "add", "new work", "--no-checks"]);
    ok(&dir, "heron", &["claim", "I-2"]);
    commit_note(&dir, "I-2");
    common::lands(&dir, "heron", &["done", "I-2", "--evidence", "note.txt"]);

    // The auditor's queue, and the person's, hold only the open phase's.
    assert_eq!(queue(&dir, "wren", &[]), ["I-2"]);
    assert_eq!(queue(&dir, "person", &[]), ["I-2"]);
    let text = ok(&dir, "wren", &["audit"]);
    assert!(
        text.contains("new work") && !text.contains("old work"),
        "{text}"
    );

    // --all shows every phase's.
    assert_eq!(queue(&dir, "wren", &["--all"]), ["I-1", "I-2"]);
    assert_eq!(queue(&dir, "person", &["--all"]), ["I-1", "I-2"]);

    // --all names a queue, not a review: it does not go with an item.
    let r = ris(&dir, "wren", &["audit", "I-2", "--all"]);
    assert!(!r.status.success());

    // A review is recorded whatever the item's phase.
    ok(&dir, "wren", &["audit", "I-1"]);
    ok(&dir, "wren", &["audit", "I-2"]);
    assert!(queue(&dir, "wren", &["--all"]).is_empty());
    assert!(ok(&dir, "wren", &["audit"]).contains("spot check due for P-2"));
}
