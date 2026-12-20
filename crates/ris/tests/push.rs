//! Recording when a closed phase's work reached the remote. With `[push]
//! record = "reflog"`, `ris phase open` reads the reflog of the main
//! line's remote-tracking branch and records, once, when each closed
//! phase's closing commit arrived there, by a push from this checkout or
//! by a fetch; `ris phase pushed` records it by hand. With the key off,
//! nothing is read.
//!
//! A bare repository stands in for the remote. `ris` reaches it never:
//! the test pushes and fetches, as the person does, and ris reads only
//! what git recorded of it.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

fn git(dir: &Path, args: &[&str]) -> String {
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

fn data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    let v: Value = serde_json::from_str(&ok(dir, agent, &a)).unwrap();
    v["data"].clone()
}

/// Why `ris` refused, having failed.
fn refused(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(!out.status.success(), "ris {} passed", args.join(" "));
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A test's repositories, removed at its end.
struct Repos {
    base: PathBuf,
    /// The person's clone, with the project in it.
    here: PathBuf,
}

impl Drop for Repos {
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
    common::built::git(base, &["init", "-q", "--bare", "-b", "main", "server.git"]);
    let here = base.join("here");
    fs::create_dir_all(&here).unwrap();
    common::built::git(&here, &["init", "-q", "-b", "main"]);
    fs::write(here.join("lib.rs"), "pub fn base() {}\n").unwrap();
    common::built::git(&here, &["add", "-A"]);
    common::built::git(&here, &["commit", "-q", "-m", "base"]);
    common::built::person(&here, &["init", "--local"]);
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
             [agents.heron]\nrole = \"lead\"\n[agents.kestrel]\nrole = \"advisor\"\n"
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
fn with_the_key_off_nothing_is_read_or_recorded() {
    let r = setup("off", "");
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    git(&r.here, &["push", "-q", "origin", "main"]);
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"], json!([]));
    assert_eq!(opened["push_not_read"], Value::Null);
    let m = data(&r.here, "person", &["metrics", "P-1"]);
    assert_eq!(
        m["close_to_push_ms"]["unknown"],
        "no push recorded for phase"
    );
}

#[test]
fn a_pushed_closing_commit_is_recorded_once_with_the_reflog_s_time() {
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
    let opened = ok(&r.here, "person", &["phase", "open", "phase 3"]);
    assert!(
        opened.contains("recorded P-1's push to origin/main, ")
            && opened.contains(": pushed from this checkout"),
        "{opened}"
    );
    let m = data(&r.here, "person", &["metrics", "P-1"]);
    assert_eq!(m["push_source"], "pushed");
    let item = data(&r.here, "person", &["metrics", "I-1"]);
    assert!(item["to_push_ms"].is_u64(), "{item}");
    // The log, an event to a line.
    let records: Vec<Value> = ok(&r.here, "person", &["log"])
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|e| e["structure"]["event"] == "phase_pushed")
        .collect();
    assert_eq!(records.len(), 2, "{records:?}");
    for (record, phase) in records.iter().zip(["P-1", "P-2"]) {
        assert_eq!(record["structure"]["phase"], phase);
        assert_eq!(record["structure"]["pushed_at"], json!(pushed_at));
        assert_eq!(record["structure"]["source"], "pushed");
    }
    // A second look records nothing again.
    work_and_close(&r.here, 3);
    assert_eq!(open(&r.here, 4)["pushes"], json!([]));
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
    let m = data(&r.here, "person", &["metrics", "P-1"]);
    assert_eq!(
        m["close_to_push_ms"]["unknown"], "pushed before the phase's close was recorded",
        "{m}"
    );
    let text = ok(&r.here, "person", &["metrics", "P-1"]);
    assert!(
        text.contains("not known (pushed before the phase's close was recorded)"),
        "{text}"
    );
}

#[test]
fn a_push_the_reflog_no_longer_shows_is_not_recorded_and_is_recorded_by_hand() {
    let r = setup("unshown", "");
    open(&r.here, 1);
    work_and_close(&r.here, 1);
    git(&r.here, &["push", "-q", "origin", "main"]);
    git(&r.here, &["reflog", "expire", "--expire=now", "--all"]);
    // The key is turned on after the phase's push left the reflog.
    let config = r.here.join(".osiris/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        text.replace("docs_item = false\n", &format!("docs_item = false\n{ON}")),
    )
    .unwrap();
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("record = \"reflog\""),
        "the key is not on"
    );
    let opened = open(&r.here, 2);
    assert_eq!(opened["pushes"], json!([]), "{opened}");
    assert_eq!(opened["push_not_read"], Value::Null, "{opened}");
    let m = data(&r.here, "person", &["metrics", "P-1"]);
    assert_eq!(
        m["close_to_push_ms"]["unknown"],
        "no push recorded for phase"
    );
    // With the key on, a phase whose push the reflog shows is recorded,
    // and the earlier ones are not. P-2's push is the first entry after
    // the expiry, with none before it that does not hold its commit, so
    // its arrival is not shown either; P-3's push has P-2's entry before
    // it, which does not hold P-3's commit, so P-3's arrival is shown.
    work_and_close(&r.here, 2);
    git(&r.here, &["push", "-q", "origin", "main"]);
    assert_eq!(open(&r.here, 3)["pushes"], json!([]));
    work_and_close(&r.here, 3);
    git(&r.here, &["push", "-q", "origin", "main"]);
    let opened = open(&r.here, 4);
    assert_eq!(
        opened["pushes"].as_array().map(Vec::len),
        Some(1),
        "{opened}"
    );
    assert_eq!(opened["pushes"][0]["phase"], "P-3", "{opened}");
    assert_eq!(opened["pushes"][0]["source"], "pushed", "{opened}");
    // Recorded by hand, the push is measured from the close.
    ok(
        &r.here,
        "person",
        &["phase", "pushed", "P-1", "--at", "2030-01-01T00:00:00Z"],
    );
    let closed_at = ok(&r.here, "person", &["log"])
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|e| e["structure"]["event"] == "phase_closed")
        .and_then(|e| e["at"].as_u64())
        .unwrap();
    let m = data(&r.here, "person", &["metrics", "P-1"]);
    assert_eq!(m["push_source"], "by_hand");
    assert_eq!(
        m["close_to_push_ms"],
        json!(1_893_456_000_000_u64 - closed_at),
        "{m}"
    );
}

#[test]
fn a_main_line_with_no_upstream_is_said_and_a_named_branch_is_read() {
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
    // Named in the configuration, the branch is read without one.
    let config = r.here.join(".osiris/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        text.replace(ON, &format!("{ON}remote = \"origin\"\nbranch = \"main\"\n")),
    )
    .unwrap();
    work_and_close(&r.here, 2);
    let opened = open(&r.here, 3);
    assert_eq!(opened["pushes"][0]["phase"], "P-1", "{opened}");
    assert_eq!(opened["push_not_read"], Value::Null);
}

#[test]
fn a_push_is_recorded_by_hand_for_a_closed_phase_once() {
    let r = setup("by-hand", "");
    open(&r.here, 1);
    let err = refused(&r.here, "person", &["phase", "pushed", "P-1"]);
    assert!(err.contains("P-1 is not closed"), "{err}");
    work_and_close(&r.here, 1);
    let err = refused(&r.here, "heron", &["phase", "pushed", "P-1"]);
    assert!(err.contains("the person or the advisor"), "{err}");
    let err = refused(
        &r.here,
        "person",
        &["phase", "pushed", "P-1", "--at", "today"],
    );
    assert!(err.contains("is not a time"), "{err}");
    let recorded = data(
        &r.here,
        "kestrel",
        &["phase", "pushed", "P-1", "--at", "2030-01-01T00:00:00Z"],
    );
    assert_eq!(recorded["source"], "by_hand");
    assert_eq!(recorded["pushed_at_ms"], json!(1_893_456_000_000_u64));
    assert_eq!(recorded["branch"], Value::Null);
    let err = refused(&r.here, "person", &["phase", "pushed", "P-1"]);
    assert!(err.contains("already recorded"), "{err}");
    let err = refused(&r.here, "person", &["phase", "pushed", "P-9"]);
    assert!(err.contains("no phase P-9"), "{err}");
}
