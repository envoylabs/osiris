//! The three reviews an auditor does once in a phase, over its whole
//! change set, as a process: a review is recorded at the tip of the
//! phase's work as git gives it, and a close that skips them still runs
//! the checks on the merged result, recording the kinds it went without
//! only once nothing can refuse it.
//!
//! What the close holds the reviews to, and its refusal, is
//! `ris::reviews::for_close`'s; where each kind stands, how many items
//! merged since, which are due and which items they raised are tested on
//! `ris::reviews` in `src/tests/reviews.rs`. The auditor's queue, with
//! the spot check owed until its review is recorded, is tested in
//! `src/render/tests/audit_queue.rs`, where the spot check stands in
//! `src/tests/spot.rs`, who may record a review in
//! `src/cmd/tests/audit.rs`, the summary's line in
//! `src/render/tests/summary_views.rs`, and the metrics of a review done
//! or skipped in `src/render/tests/metrics.rs`.

use crate::common;
use common::built::git;
use common::ris;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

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

fn data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let a: Vec<&str> = std::iter::once("--json")
        .chain(args.iter().copied())
        .collect();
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
    common::built::repository(
        dir,
        &[
            ("Cargo.toml", "[package]\nname = \"fixture\"\n"),
            ("src/lib.rs", "pub fn base() {}\n"),
        ],
        common::built::Init::Local,
    );
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    common::built::person(dir, &["phase", "open", "review it"]);
    git(dir, &["switch", "-q", "phase/P-1"]);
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

#[test]
fn a_review_is_recorded_at_the_tip_of_the_phases_work_as_git_gives_it() {
    let dir = setup("recorded", "true");
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    work(&dir, "I-1");

    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    let recorded = data(&dir, "wren", &["audit", "--review", "code"]);
    assert_eq!(recorded["phase"], "P-1");
    assert_eq!(recorded["kind"], "code");
    assert_eq!(recorded["seat"], "wren");
    assert_eq!(recorded["tip"], json!(tip));

    let _ = fs::remove_dir_all(&dir);
}
