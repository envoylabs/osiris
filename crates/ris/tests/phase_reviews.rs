//! The three reviews an auditor does once in a phase, over its whole
//! change set: the code review, the simplify pass and the security
//! review. An auditor records each with `ris audit --review <kind>`;
//! `ris phase close` is refused while one has none recorded, unless the
//! close skips it, and a skip is recorded with the close. A review
//! stays when an item merges after it. `ris summary`, `ris status` and
//! `ris phase review` say where each kind stands.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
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

/// What a command the harness turns down says, with the exit it gave.
fn refused(dir: &Path, agent: &str, args: &[&str]) -> (Option<i32>, String) {
    let out = ris(dir, agent, args);
    assert!(!out.status.success(), "ris {} ran", args.join(" "));
    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

fn data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    let out = ok(dir, agent, &a);
    common::validate_output(args, &out);
    serde_json::from_str::<Value>(&out).unwrap()["data"].clone()
}

/// The project every test here starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "phase-reviews",
    make: project,
};

/// A repository on `main` holding a small crate, with a project in it
/// with a lead and an auditor, and P-1 open with its branch checked out,
/// so the person commits and merges its items. Its checks file is the one
/// `ris init` writes: each test writes its own, which nothing before it
/// reads.
fn project(dir: &Path) {
    common::built::git(dir, &["init", "-q", "-b", "main"]);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"fixture\"\n").unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn base() {}\n").unwrap();
    common::built::git(dir, &["add", "-A"]);
    common::built::git(dir, &["commit", "-q", "-m", "base"]);
    common::built::person(dir, &["init", "--local"]);
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    common::built::person(dir, &["phase", "open", "review it"]);
    common::built::git(dir, &["switch", "-q", "phase/P-1"]);
}

/// A copy of [`PROJECT`] whose one check is `check`.
fn setup(name: &str, check: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-reviews-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    PROJECT.copy_to(&dir);
    fs::write(
        dir.join(".osiris/checks.toml"),
        format!("[checks.ok]\ncommand = \"{check}\"\n"),
    )
    .unwrap();
    dir
}

/// Claim, finish and merge `item`, its commit adding a source file.
fn work(dir: &Path, item: &str) {
    ok(dir, "heron", &["claim", item]);
    let file = format!("src/{}.rs", item.to_lowercase().replace('-', "_"));
    fs::write(dir.join(&file), "pub fn f() {}\n").unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {item}"),
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ],
    );
    common::lands(dir, "heron", &["done", item]);
}

/// The close as the person runs it from the main line, the person's own
/// review set aside so that what is read is the auditor's reviews.
fn close(dir: &Path, flags: &[&str]) -> Output {
    git(dir, &["switch", "-q", "main"]);
    let args: Vec<&str> = ["phase", "close", "--unreviewed"]
        .into_iter()
        .chain(flags.iter().copied())
        .collect();
    let out = ris(dir, "person", &args);
    if !out.status.success() {
        git(dir, &["switch", "-q", "phase/P-1"]);
    }
    out
}

/// The events of the log with this name, as `ris --json log` gives
/// them: one to a line, each event's structure.
fn events(dir: &Path, name: &str) -> Vec<Value> {
    ok(dir, "person", &["--json", "log"])
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["data"]["structure"].clone())
        .filter(|e| e["event"] == name)
        .collect()
}

#[test]
fn a_close_is_refused_while_a_kind_is_missing_and_names_it() {
    let dir = setup("missing", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    work(&dir, "I-1");

    let out = close(&dir, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(
        why.contains("P-1 has had no code review, no simplify pass, no security review"),
        "{why}"
    );
    assert!(why.contains("`ris up wren` starts the auditor"), "{why}");
    assert!(
        why.contains("`ris phase close --skip-code-review --skip-simplify --skip-security-review --skip-spot-check`"),
        "{why}"
    );
    assert!(
        why.contains("--skip-reviews for all reviews and the spot check"),
        "{why}"
    );

    // With two done, only the simplify pass and the spot check remain.
    ok(&dir, "wren", &["audit", "--review", "code"]);
    ok(&dir, "wren", &["audit", "--review", "security"]);
    let out = close(&dir, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("P-1 has had no simplify pass"), "{why}");
    assert!(
        why.contains("`ris phase close --skip-simplify --skip-spot-check`"),
        "{why}"
    );
    assert!(!why.contains("--skip-code-review"), "{why}");

    // A flag for another kind does not stand in for the one missing.
    let out = close(&dir, &["--skip-security-review"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    // Nothing was recorded by the refused closes.
    assert!(events(&dir, "review_skipped").is_empty());
    assert!(events(&dir, "phase_closed").is_empty());

    // Skipping simplify still requires the spot check. Skipping both
    // records exactly the two missing kinds at the close.
    let out = close(&dir, &["--skip-simplify"]);
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(
        why.contains("no spot check") && why.contains("ris up wren"),
        "{why}"
    );
    let out = close(&dir, &["--skip-simplify", "--skip-spot-check", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let closed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        closed["data"]["skipped_reviews"],
        json!(["simplify", "spot_check"])
    );
    let skipped = events(&dir, "review_skipped");
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert_eq!(skipped[0]["kind"], "simplify");
    assert_eq!(skipped[0]["phase"], "P-1");
    assert_eq!(skipped[1]["kind"], "spot_check");
    assert_eq!(skipped[1]["phase"], "P-1");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skip_reviews_closes_with_none_recorded_and_the_checks_still_run() {
    // The check passes while the marker is absent, so the test can fail
    // it at the close without touching the item's own run of it.
    let dir = setup("skip-all", "test ! -e fail-the-check");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    work(&dir, "I-1");

    // The close still runs the checks on the merged result: with the
    // check failing, a close given --skip-reviews is refused for it,
    // and nothing is recorded.
    fs::write(dir.join("fail-the-check"), "").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "chore: fail the check"]);
    let out = close(&dir, &["--skip-reviews"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("fails ok"), "{why}");
    assert!(events(&dir, "review_skipped").is_empty());

    git(&dir, &["rm", "-q", "fail-the-check"]);
    git(&dir, &["commit", "-q", "-m", "chore: pass the check"]);
    let out = close(&dir, &["--skip-reviews", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let closed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        closed["data"]["skipped_reviews"],
        json!(["code", "simplify", "security", "spot_check"])
    );
    assert_eq!(events(&dir, "review_skipped").len(), 4);
    assert_eq!(events(&dir, "phase_closed").len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

/// The spot check stays owed in the auditor's JSON from when it is due
/// until its review is recorded, with whether the pick is drawn, as the
/// text says and as the close requires.
#[test]
fn the_spot_check_is_owed_in_the_audit_json_until_its_review_is_recorded() {
    let dir = setup("spot-owed", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    work(&dir, "I-1");

    let queue = data(&dir, "wren", &["audit"]);
    assert_eq!(queue["spot_check_due"], "P-1");
    assert_eq!(queue["spot_check_drawn"], false);

    data(&dir, "wren", &["audit", "--spot-check"]);
    let queue = data(&dir, "wren", &["audit"]);
    assert_eq!(queue["spot_check_due"], "P-1", "drawn, but still owed");
    assert_eq!(queue["spot_check_drawn"], true);

    ok(&dir, "wren", &["audit", "--review", "spot-check"]);
    let queue = data(&dir, "wren", &["audit"]);
    assert_eq!(
        queue.get("spot_check_due"),
        None,
        "recorded, so owed no more"
    );
    assert_eq!(queue.get("spot_check_drawn"), None);
}

#[test]
fn with_all_three_recorded_it_closes_and_a_review_before_the_last_merge_still_counts() {
    let dir = setup("recorded", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    ok(&dir, "person", &["item", "add", "second", "--check", "ok"]);
    work(&dir, "I-1");

    // Before every item has merged, no review is due, and none is
    // asked of the auditor.
    let queue = data(&dir, "wren", &["audit"]);
    assert_eq!(queue["reviews_due"], json!([]));

    // An auditor records one; a builder's attempt is refused, and so is
    // the person's.
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    let recorded = data(&dir, "wren", &["audit", "--review", "code"]);
    assert_eq!(recorded["phase"], "P-1");
    assert_eq!(recorded["kind"], "code");
    assert_eq!(recorded["seat"], "wren");
    assert_eq!(recorded["tip"], json!(tip));
    let (code, why) = refused(&dir, "heron", &["audit", "--review", "simplify"]);
    assert_eq!(code, Some(2), "{why}");
    assert!(
        why.contains("record a review of the phase: an auditor does, once for each kind"),
        "{why}"
    );
    let (_, why) = refused(&dir, "person", &["audit", "--review", "simplify"]);
    assert!(!why.is_empty());
    assert_eq!(events(&dir, "kind_reviewed").len(), 1);

    // The last item merges after the code review: the review stays, and
    // the views say how many items merged since.
    work(&dir, "I-2");
    let (_, why) = refused(&dir, "wren", &["audit", "--review", "spot-check"]);
    assert!(why.contains("ris audit --spot-check"), "{why}");
    let pick = data(&dir, "wren", &["audit", "--spot-check"]);
    ok(&dir, "wren", &["audit", "--review", "spot-check"]);
    let state = data(&dir, "person", &["summary"])["phase_state"].clone();
    assert_eq!(
        state["spot_check"],
        json!({"state": "done", "seat": "wren", "places": pick["places"].as_array().unwrap().len(), "items": 0})
    );
    assert_eq!(
        data(&dir, "person", &["status"])["spot_check"],
        state["spot_check"]
    );
    let code = &state["reviews"][0];
    assert_eq!(code["kind"], "code");
    assert_eq!(code["done"], true);
    assert_eq!(code["seat"], "wren");
    assert_eq!(code["tip"], json!(tip));
    assert_eq!(code["merged_since"], 1);
    assert_eq!(code["skill"], "osiris-review");
    assert_eq!(state["reviews"][1]["done"], false);
    assert_eq!(state["reviews"][1]["merged_since"], Value::Null);
    let summary = ok(&dir, "person", &["summary"]);
    let line = format!(
        "reviews: code review: done by wren at {}; 1 item(s) merged since; \
         simplify pass: not done; security review: not done",
        &tip[..12]
    );
    assert!(summary.contains(&line), "{summary}");
    assert!(
        summary.starts_with(
            "all 2 items merged: the auditor's simplify pass, security review of the phase \
             not done yet"
        ),
        "{summary}"
    );
    let status = ok(&dir, "person", &["status"]);
    assert!(status.contains(&line), "{status}");
    assert_eq!(
        data(&dir, "person", &["status"])["reviews"],
        state["reviews"]
    );

    // Every item has merged, so the two kinds left are due: the queue
    // names each with its skill and the command that records it, and
    // not the kind already done.
    let queue = data(&dir, "wren", &["audit"]);
    assert_eq!(queue["reviews_due"], json!(["simplify", "security"]));
    let text = ok(&dir, "wren", &["audit"]);
    assert!(
        text.contains(
            "simplify pass of the phase's whole change set: `ris skill osiris-simplify` \
             says how, `ris audit --review simplify` records it"
        ),
        "{text}"
    );
    assert!(!text.contains("--review code"), "{text}");

    // What a review found is an item of the phase, named when the
    // review is recorded; an item that is not there is refused.
    ok(
        &dir,
        "wren",
        &[
            "item",
            "add",
            "simpler",
            "--check",
            "ok",
            "--reworks",
            "I-1",
        ],
    );
    let (_, why) = refused(
        &dir,
        "wren",
        &["audit", "--review", "simplify", "--raised", "I-99"],
    );
    assert!(why.contains("I-99"), "{why}");
    ok(
        &dir,
        "wren",
        &["audit", "--review", "simplify", "--raised", "I-3"],
    );
    ok(&dir, "wren", &["audit", "--review", "security"]);

    // The fix merges after its kind was recorded, and does not ask for
    // that kind, or any, again.
    work(&dir, "I-3");
    assert_eq!(data(&dir, "wren", &["audit"])["reviews_due"], json!([]));

    // The person's review lists each kind, and the item the reviews
    // raised with where it stands.
    let review = data(&dir, "person", &["phase", "review"]);
    assert_eq!(review["spot_check"], state["spot_check"]);
    assert_eq!(
        review["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (
                r["kind"].as_str().unwrap(),
                r["done"].as_bool().unwrap(),
                r["merged_since"].as_u64().unwrap()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("code", true, 2),
            ("simplify", true, 1),
            ("security", true, 1)
        ]
    );
    assert_eq!(
        review["raised"],
        json!([{"item": "I-3", "kinds": ["simplify"], "state": "merged", "phase": "P-1"}])
    );
    let text = ok(&dir, "person", &["phase", "review"]);
    assert!(
        text.contains("I-3 merged, in P-1: raised by the simplify pass"),
        "{text}"
    );
    assert!(text.contains("code review: done by wren at"), "{text}");

    // With all three recorded it closes with no flag, and records no
    // skip.
    let out = close(&dir, &["--json"]);
    assert!(out.status.success(), "{out:?}");
    let closed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(closed["data"]["skipped_reviews"], json!([]));
    assert!(events(&dir, "review_skipped").is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_phase_with_spot_checks_off_needs_no_completion_or_skip() {
    let dir = setup("spot-off", "true");
    let config = dir.join(".osiris/config.toml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(config, format!("{settings}\n[spot_check]\nscope = 'off'\n")).unwrap();
    assert_eq!(
        data(&dir, "person", &["status"])["spot_check"]["state"],
        "off"
    );
    for kind in ["code", "simplify", "security"] {
        ok(&dir, "wren", &["audit", "--review", kind]);
    }
    let out = close(&dir, &[]);
    assert!(out.status.success(), "{out:?}");
    assert!(events(&dir, "review_skipped").is_empty());
    fs::remove_dir_all(dir).unwrap();
}

/// `ris metrics` gives the spot check with the phase's reviews: recorded
/// in one phase, skipped at the close of the next.
#[test]
fn metrics_reports_the_spot_check_done_in_one_phase_and_skipped_in_another() {
    let dir = setup("metrics-spot", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    work(&dir, "I-1");
    data(&dir, "wren", &["audit", "--spot-check"]);
    ok(&dir, "wren", &["audit", "--review", "spot-check"]);
    let flags = [
        "--skip-code-review",
        "--skip-simplify",
        "--skip-security-review",
    ];
    let out = close(&dir, &flags);
    assert!(out.status.success(), "{out:?}");

    ok(&dir, "person", &["phase", "open", "the next"]);
    git(&dir, &["switch", "-q", "phase/P-2"]);
    ok(&dir, "person", &["item", "add", "second", "--check", "ok"]);
    work(&dir, "I-2");
    let out = close(&dir, &["--skip-reviews"]);
    assert!(out.status.success(), "{out:?}");

    let spot = |phase: &str| data(&dir, "person", &["metrics", phase])["spot_check_review"].clone();
    let done = spot("P-1");
    assert_eq!(done["kind"], "spot_check");
    // The spot check follows no skill: the row holds these words, which
    // `ris skill` refuses, and docs/json.md says so.
    assert_eq!(done["skill"], "spot check");
    let (_, why) = refused(&dir, "person", &["skill", "spot check"]);
    assert!(!why.is_empty());
    assert_eq!(done["done"], true);
    assert_eq!(done["seat"], "wren");
    assert_eq!(done["skipped"], false);
    let skipped = spot("P-2");
    assert_eq!(skipped["done"], false);
    assert_eq!(skipped["skipped"], true);
    // The three reviews stay three rows.
    let reviews = data(&dir, "person", &["metrics", "P-2"])["reviews"].clone();
    assert_eq!(reviews.as_array().unwrap().len(), 3, "{reviews}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_kind_recorded_again_stands_beside_the_earlier_and_is_the_one_read() {
    let dir = setup("again", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    ok(&dir, "person", &["item", "add", "second", "--check", "ok"]);
    work(&dir, "I-1");
    ok(&dir, "wren", &["audit", "--review", "security"]);
    work(&dir, "I-2");
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    ok(&dir, "wren", &["audit", "--review", "security"]);

    assert_eq!(events(&dir, "kind_reviewed").len(), 2);
    let security = data(&dir, "person", &["summary"])["phase_state"]["reviews"][2].clone();
    assert_eq!(security["tip"], json!(tip));
    assert_eq!(security["merged_since"], 0);

    let _ = fs::remove_dir_all(&dir);
}
