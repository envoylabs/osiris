//! `ris phase open --branch <name>`: the phase's branch takes a name
//! of the project's own, and everything that reads the phase's branch
//! in git reads that name: an item's merge, the map of the open phase,
//! the closing merge, and a close left to the git server. An open under
//! a name git refuses, or one a branch has, creates nothing.
//!
//! What is here is git's. That the summary and the report name the
//! branch, and keep the name once the phase is closed, is tested on
//! their functions in `src/render/tests/summary_views.rs`; the words of
//! each refusal of a name, and of a close left to the server, in
//! `src/cmd/tests/phase.rs`.

use crate::common;
use common::built::git;
use common::ris;

use std::fs;
use std::path::{Path, PathBuf};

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

fn data(dir: &Path, args: &[&str]) -> Value {
    let a: Vec<&str> = std::iter::once("--json")
        .chain(args.iter().copied())
        .collect();
    let v: Value = serde_json::from_str(&ok(dir, "person", &a)).unwrap();
    v["data"].clone()
}

/// Why `ris` refused, having failed.
fn refused(dir: &Path, args: &[&str]) -> String {
    let out = ris(dir, "person", args);
    assert!(!out.status.success(), "ris {} passed", args.join(" "));
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// One source file committed as `item`'s work on the branch checked
/// out.
fn commit(dir: &Path, file: &str, item: &str) {
    fs::write(dir.join(file), "pub fn work() {}\n").unwrap();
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

/// The project every test here starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "phase-branch",
    make: project,
};

/// The configuration of [`PROJECT`]; a test adds its own lines at the
/// top.
const CONFIG: &str =
    "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n";

/// A repository on `main` with a project in it at width one.
fn project(dir: &Path) {
    common::built::repository(
        dir,
        &[("lib.rs", "pub fn base() {}\n")],
        common::built::Init::Local,
    );
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(dir.join(".osiris/config.toml"), CONFIG).unwrap();
}

/// A copy of [`PROJECT`] with `more` added to the top of its
/// configuration.
fn setup(name: &str, more: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-phase-branch-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    PROJECT.copy_to(&dir);
    fs::write(dir.join(".osiris/config.toml"), format!("{more}{CONFIG}")).unwrap();
    dir
}

fn branches(dir: &Path) -> Vec<String> {
    git(dir, &["branch", "--format=%(refname:short)"])
        .lines()
        .map(str::to_owned)
        .collect()
}

/// An item of the open phase worked on `branch` and merged.
fn merged_on(dir: &Path, branch: &str) {
    git(dir, &["switch", "-q", branch]);
    ok(dir, "person", &["item", "add", "the one", "--check", "ok"]);
    ok(dir, "heron", &["claim", "I-1"]);
    commit(dir, "work.rs", "I-1");
    common::lands(dir, "heron", &["done", "I-1"]);
}

#[test]
fn a_phase_runs_from_open_to_close_on_the_branch_it_was_given() {
    let dir = setup("run", "");
    let opened = ok(
        &dir,
        "person",
        &["phase", "open", "the work", "--branch", "release/first"],
    );
    assert!(
        opened.starts_with("opened P-1 on branch release/first"),
        "{opened}"
    );
    assert_eq!(branches(&dir), ["main", "release/first"]);

    // An item's merge lands on it, and the open phase's map is read
    // from it.
    merged_on(&dir, "release/first");
    let tip = git(&dir, &["rev-parse", "release/first"]);
    git(&dir, &["switch", "-q", "main"]);
    let map = data(&dir, &["map"]);
    assert_eq!(map["tip_ref"], "release/first", "{map}");
    assert_eq!(map["tip"], json!(tip));
    assert_eq!(map["base"], json!(git(&dir, &["rev-parse", "main"])));
    assert_eq!(map["totals"]["changed"], 1, "{map}");

    // The closing merge is of that branch, and deletes it.
    let closed = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        closed.contains("closing merge: release/first into main at "),
        "{closed}"
    );
    assert_eq!(branches(&dir), ["main"]);
    assert!(dir.join("work.rs").exists(), "the work is on the main line");
    assert_eq!(
        git(&dir, &["log", "-1", "--format=%s"]),
        "chore: close P-1: the work"
    );
    // Its branch gone, the closed phase's map is its closing merge's.
    let after = data(&dir, &["map", "P-1"]);
    assert_eq!(after["tip_ref"], "the closing merge of P-1 on main");
    assert_eq!(after["totals"]["changed"], 1, "{after}");

    // The next phase, given no name, takes the default.
    ok(&dir, "person", &["phase", "open", "the next"]);
    assert_eq!(branches(&dir), ["main", "phase/P-2"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_named_branch_a_close_left_to_the_server_cannot_delete_is_left_in_place() {
    // The merge into the main line is left to the git server, and the
    // main checkout stays on the phase's branch, so the close cannot
    // delete it.
    let dir = setup("kept", "merge_on_close = false\n");
    ok(
        &dir,
        "person",
        &["phase", "open", "kept", "--branch", "feature/kept"],
    );
    merged_on(&dir, "feature/kept");

    // Until its work is on the main line the phase stays open: the work
    // is looked for on the branch by the name it was given.
    let err = refused(&dir, &["phase", "close", "--unreviewed", "--skip-reviews"]);
    assert!(err.contains("feature/kept's work is not on main"), "{err}");

    // The main line is moved forward to the branch, as a pull of a
    // merge made elsewhere moves it, with the branch still checked out.
    git(&dir, &["fetch", "-q", ".", "feature/kept:main"]);
    let closed = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        closed.contains("; feature/kept is left in place"),
        "{closed}"
    );
    assert_eq!(branches(&dir), ["feature/kept", "main"]);
    let _ = fs::remove_dir_all(&dir);
}

/// After a refused open: no phase, and no branch but those there were.
fn nothing_opened(dir: &Path, were: &[&str]) {
    assert_eq!(ok(dir, "person", &["report"]).trim(), "no phase yet");
    assert_eq!(branches(dir), were);
}

#[test]
fn a_name_git_refuses_or_a_branch_has_is_refused_with_nothing_created() {
    let dir = setup("refused", "");
    git(&dir, &["branch", "taken"]);
    let were = ["main", "taken"];
    let open = |name: &str| refused(&dir, &["phase", "open", "the work", "--branch", name]);

    // Not a name git takes.
    let err = open("two words");
    assert!(err.contains("is not a valid branch name"), "{err}");
    nothing_opened(&dir, &were);

    // A branch there already is, and stays as it was.
    let err = open("taken");
    assert!(err.contains("already exists"), "{err}");
    nothing_opened(&dir, &were);
    assert_eq!(
        git(&dir, &["rev-parse", "taken"]),
        git(&dir, &["rev-parse", "main"]),
        "the branch there was is as it was"
    );

    // And a name the branch can take opens the phase.
    ok(
        &dir,
        "person",
        &["phase", "open", "the work", "--branch", "feature/ok"],
    );
    assert_eq!(branches(&dir), ["feature/ok", "main", "taken"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn where_phases_have_no_branch_none_is_made() {
    let dir = setup("off", "phase_branches = false\n");
    ok(&dir, "person", &["phase", "open", "the work"]);
    assert_eq!(branches(&dir), ["main"]);
    let _ = fs::remove_dir_all(&dir);
}
