//! Recording when a closed phase's work reached the remote. With `[push]
//! record = "reflog"`, `ris phase open` reads the reflog of the main
//! line's remote-tracking branch and records, once, when each closed
//! phase's closing commit arrived there, by a push from this checkout or
//! by a fetch.
//!
//! A bare repository stands in for the remote. `ris` reaches it never:
//! the test pushes and fetches, as the person does, and ris reads only
//! what git recorded of it. What is here is git's: a push, a fetch, a
//! merge on the remote pulled before the close, a reflog that no longer
//! shows the push, and a main line with no upstream, each read once.
//!
//! Which entry of a reflog brought a commit, and when, is
//! `ris::push::arrival`'s, tested with the reflog's lines as plain values
//! in `src/tests/push.rs`, which also holds a push measured from the
//! close, the ref the configuration names, and the key off. A push
//! recorded by hand is tested on `ris phase pushed`'s function in
//! `src/cmd/tests/phase.rs`, who may record one in
//! `src/cmd/tests/role.rs`, and what the metrics make of a push in
//! `src/render/tests/metrics.rs`.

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

fn data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let a: Vec<&str> = std::iter::once("--json")
        .chain(args.iter().copied())
        .collect();
    let v: Value = serde_json::from_str(&ok(dir, agent, &a)).unwrap();
    v["data"].clone()
}

/// A test's repositories, removed at its end.
struct Repos {
    base: PathBuf,
    /// The person's clone, with the project in it.
    here: PathBuf,
}

impl Drop for Repos {
    // Mutable by interface: `std::ops::Drop` hands its implementer
    // `&mut self`; nothing of the repositories is changed.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// The repositories [`setup`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "push",
    make: project,
};

/// An empty bare repository, `server.git`, to stand for the remote, and
/// beside it the person's repository, `here`, with one commit on `main`
/// and a project made in it by `ris init --local`. `here` has no remote
/// yet: a remote is named by its path, which a copy does not share.
fn project(base: &Path) {
    git(base, &["init", "-q", "--bare", "-b", "main", "server.git"]);
    let here = base.join("here");
    fs::create_dir_all(&here).unwrap();
    common::built::repository(
        &here,
        &[("lib.rs", "pub fn base() {}\n")],
        common::built::Init::Local,
    );
}

/// A remote holding one commit on `main`, and the person's repository
/// with the remote as its origin, whose `main` tracks the remote's and
/// was pushed there, with a project at width one whose configuration has
/// `push` at its top.
fn setup(name: &str, push: &str) -> Repos {
    let base = std::env::temp_dir().join(format!("ris-push-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    PROJECT.copy_to(&base);
    // Its canonical form, as the paths git and ris print are.
    let base = fs::canonicalize(&base).unwrap();
    let here = base.join("here");
    let server = base.join("server.git");
    git(
        &here,
        &["remote", "add", "origin", server.to_str().unwrap()],
    );
    git(&here, &["push", "-q", "-u", "origin", "main"]);
    fs::write(
        here.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(
        here.join(".osiris/config.toml"),
        format!(
            "denylist = [\"example client\"]\ndocs_item = false\n{push}\n\
             [agents.heron]\nrole = \"lead\"\n"
        ),
    )
    .unwrap();
    Repos { base, here }
}

const ON: &str = "[push]\nrecord = \"reflog\"\n";

/// Open phase `n` and return what the open said as data.
fn open(here: &Path, n: u32) -> Value {
    data(here, "person", &["phase", "open", &format!("phase {n}")])
}

/// One item of open phase `n` worked and merged on its branch, and the
/// phase closed by its closing merge into `main`.
fn work_and_close(here: &Path, n: u32) {
    work(here, n);
    close(here);
}

/// Close the open phase, on `main`.
fn close(here: &Path) {
    ok(
        here,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
}

/// One item of open phase `n` worked and merged on its branch, with
/// `main` checked out again after.
fn work(here: &Path, n: u32) {
    let branch = format!("phase/P-{n}");
    let id = format!("I-{n}");
    git(here, &["switch", "-q", &branch]);
    ok(
        here,
        "person",
        &["item", "add", &format!("work {n}"), "--check", "ok"],
    );
    ok(here, "heron", &["claim", &id]);
    fs::write(here.join(format!("work{n}.rs")), "pub fn work() {}\n").unwrap();
    git(here, &["add", "-A"]);
    git(
        here,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: work {n}"),
            "-m",
            &format!("Item: {id}\nAgent: heron"),
        ],
    );
    common::lands(here, "heron", &["done", &id]);
    git(here, &["switch", "-q", "main"]);
}

/// The time, in milliseconds, of the newest entry of the remote-tracking
/// branch's reflog, as git recorded it.
fn newest_move(here: &Path) -> u64 {
    let selector = git(
        here,
        &[
            "log",
            "-g",
            "-1",
            "--date=unix",
            "--format=%gd",
            "refs/remotes/origin/main",
        ],
    );
    let secs: u64 = selector
        .rsplit_once("@{")
        .and_then(|(_, rest)| rest.strip_suffix('}'))
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no time in {selector}"));
    secs * 1000
}

#[test]
fn a_pushed_closing_commit_is_recorded_with_the_reflog_s_time() {
    let r = setup("pushed", ON);
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    // Not on the remote yet: nothing is recorded.
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"], json!([]), "{opened}");
    work_and_close(&r.here, 2);
    git(&r.here, &["push", "-q", "origin", "main"]);
    let pushed_at = newest_move(&r.here);
    // Both closing commits went in the one push.
    let opened = open(&r.here, 3);
    let pushes = opened["pushes"].as_array().expect("the pushes recorded");
    assert_eq!(pushes.len(), 2, "{opened}");
    for (push, phase) in pushes.iter().zip(["P-1", "P-2"]) {
        assert_eq!(push["phase"], phase);
        assert_eq!(push["pushed_at_ms"], json!(pushed_at));
        assert_eq!(push["source"], "pushed");
        assert_eq!(push["branch"], "refs/remotes/origin/main");
    }
}

#[test]
fn a_closing_commit_brought_by_a_fetch_is_recorded_as_seen() {
    let r = setup("fetched", ON);
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    // Another clone takes the person's main line to the remote, and the
    // person fetches it.
    git(&r.base, &["clone", "-q", "server.git", "there"]);
    let there = r.base.join("there");
    git(&there, &["fetch", "-q", "../here", "main"]);
    git(&there, &["merge", "-q", "--ff-only", "FETCH_HEAD"]);
    git(&there, &["push", "-q", "origin", "main"]);
    git(&r.here, &["fetch", "-q", "origin"]);
    let seen_at = newest_move(&r.here);
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"][0]["phase"], "P-1", "{opened}");
    assert_eq!(opened["pushes"][0]["source"], "fetched");
    assert_eq!(opened["pushes"][0]["pushed_at_ms"], json!(seen_at));
    assert_eq!(opened["pushes"][0]["branch"], "refs/remotes/origin/main");
}

#[test]
fn work_merged_on_the_remote_and_fetched_before_the_close_is_pushed_before_it() {
    let r = setup("before-close", &format!("merge_on_close = false\n{ON}"));
    open(&r.here, 1);
    work(&r.here, 1);
    // The phase's branch goes to the remote, is merged there by another
    // clone, and the person pulls the main line, all before the close.
    git(&r.here, &["push", "-q", "origin", "phase/P-1"]);
    git(&r.base, &["clone", "-q", "server.git", "there"]);
    let there = r.base.join("there");
    git(&there, &["merge", "-q", "--ff-only", "origin/phase/P-1"]);
    git(&there, &["push", "-q", "origin", "main"]);
    git(&r.here, &["pull", "-q", "--ff-only", "origin", "main"]);
    let seen_at = newest_move(&r.here);
    close(&r.here);
    let opened = open(&r.here, 2);
    let push = &opened["pushes"][0];
    assert_eq!(push["phase"], "P-1", "{opened}");
    assert_eq!(push["source"], "fetched");
    assert_eq!(push["pushed_at_ms"], json!(seen_at));
    assert_eq!(push["after_close_ms"], Value::Null);
}

#[test]
fn a_push_the_reflog_no_longer_shows_is_not_recorded() {
    let r = setup("unshown", ON);
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    git(&r.here, &["push", "-q", "origin", "main"]);
    git(&r.here, &["reflog", "expire", "--expire=now", "--all"]);
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"], json!([]), "{opened}");
    assert_eq!(opened["push_not_read"], Value::Null, "{opened}");
}

#[test]
fn a_main_line_with_no_upstream_is_said() {
    let r = setup("upstream", ON);
    git(&r.here, &["branch", "--unset-upstream", "main"]);
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    git(&r.here, &["push", "-q", "origin", "main"]);
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"], json!([]));
    assert!(
        opened["push_not_read"]
            .as_str()
            .is_some_and(|s| s.contains("main has no upstream")),
        "{opened}"
    );
}
