//! `ris audit` is the open phase's review queue: an earlier phase's
//! unreviewed items are left out unless `--all` is asked for, so the
//! auditor's work is bounded by the phase. Recording a review is not
//! limited by phase.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

mod common;
use common::Run;

fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(args)
        .current_dir(dir)
        .env("RIS_AGENT", agent)
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1")
        .run()
}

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
    let commit = git(&["rev-parse", "HEAD"]);
    fs::write(dir.join("untracked.rs"), "fn ignored() {}").unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    let settings = fs::read_to_string(&config)
        .unwrap()
        .replace("denylist = []", "denylist = [\"example client\"]");
    fs::write(&config, &settings).unwrap();
    ok(&dir, "person", &["phase", "open", "sample"]);
    let pick = || {
        let json: Value =
            serde_json::from_str(&ok(&dir, "wren", &["--json", "audit", "--spot-check"])).unwrap();
        json["data"].clone()
    };
    let first = pick();
    assert_eq!(first["commit"], commit);
    let places = first["places"].as_array().unwrap();
    assert_eq!(places.len(), 2);
    assert!(places.iter().all(|p| p["path"] == "tracked.rs"));
    assert!(pick()["places"].as_array().unwrap().is_empty());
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
    assert!(ok(&dir, "wren", &finding).contains("backlog"));
    ok(&dir, "person", &["item", "add", "phase delivery"]);
    let mut related = finding.to_vec();
    related.extend(["--about", "I-3"]);
    assert!(ok(&dir, "wren", &related).contains("about I-3"));
    let report = ok(&dir, "person", &["report"]);
    assert!(report.contains("2 place(s), 2 finding item(s)"));
    fs::write(config, format!("{settings}\n[spot_check]\nscope = 'off'\n")).unwrap();
    assert!(ok(&dir, "wren", &["audit", "--spot-check"]).contains("off in configuration"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_audit_queue_is_the_open_phases_unless_all_is_asked_for() {
    let dir = std::env::temp_dir().join(format!("ris-audit-scope-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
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
    fs::write(dir.join("note.txt"), "done\n").unwrap();

    // P-1 finishes an item nobody reviews.
    ok(&dir, "person", &["phase", "open", "first"]);
    ok(&dir, "person", &["item", "add", "old work", "--no-checks"]);
    ok(&dir, "heron", &["claim", "I-1"]);
    ok(&dir, "heron", &["done", "I-1", "--evidence", "note.txt"]);
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );

    // P-2 finishes one of its own.
    ok(&dir, "person", &["phase", "open", "second"]);
    ok(&dir, "person", &["item", "add", "new work", "--no-checks"]);
    ok(&dir, "heron", &["claim", "I-2"]);
    ok(&dir, "heron", &["done", "I-2", "--evidence", "note.txt"]);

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
