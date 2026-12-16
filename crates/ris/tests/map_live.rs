//! The open phase's map kept current (`ris::map_live`), against a
//! repository and a store the test makes: the follower's looks are made
//! by the test, one at a time, and `ris` changes the work between them
//! as the person and the seats would. No test waits, and none opens a
//! window.

mod common;
use common::Run;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use ris::map_live::Follower;
use ris::progress::Moment;
use ris::project::Project;
use serde_json::Value;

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

fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(args)
        .current_dir(dir)
        .envs(common::GIT_IDENTITY)
        .env("RIS_AGENT", agent)
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1")
        .run()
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

/// A repository on `main` with a project in it, in a directory of the
/// test's own named in its canonical form: one source file, a lead and
/// an auditor.
fn setup(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-map-live-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("lib.rs"), "pub fn base() {}\n").unwrap();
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
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    dir
}

/// Add an item, and merge one source file as its work onto the phase's
/// branch, as the lead. The main checkout is left on `main`.
fn merge_an_item(dir: &Path, item: &str, file: &str) {
    ok(
        dir,
        "person",
        &["item", "add", "some work", "--check", "ok"],
    );
    git(dir, &["switch", "-q", "phase/P-1"]);
    ok(dir, "heron", &["claim", item]);
    ok(dir, "heron", &["done", item]);
    fs::write(dir.join(file), "pub fn work() {}\n").unwrap();
    git(dir, &["add", "-A"]);
    let trailers = format!("Item: {item}\nAgent: heron");
    git(dir, &["commit", "-q", "-m", "feat: work", "-m", &trailers]);
    ok(dir, "heron", &["merge", item]);
    git(dir, &["switch", "-q", "main"]);
}

/// When the log recorded the merge of `item`.
fn merge_recorded_at(dir: &Path, item: &str) -> Value {
    ok(dir, "person", &["log"])
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|e| e["structure"]["event"] == "item_merged" && e["structure"]["item"] == item)
        .unwrap_or_else(|| panic!("{item}'s merge is in the log"))["at"]
        .clone()
}

/// The follower's latest document, which fits the schema of the page
/// that draws it.
fn latest(follower: &Follower) -> Value {
    let doc: Value = serde_json::from_str(&follower.latest().get()).expect("a document");
    common::validate_page("map", &doc);
    doc
}

/// One look that succeeds: whether it built the document.
fn built(follower: &mut Follower) -> bool {
    follower
        .look(Moment::now())
        .unwrap_or_else(|e| panic!("a look: {e}"))
}

/// The document says when it was last looked at and found still the
/// map, no oftener than the follower's bound, and without being built
/// again; the time of each look is the test's, so none waits.
#[test]
fn a_look_that_builds_nothing_still_says_the_document_was_looked_at() {
    let dir = setup("looked");
    let mut follower = Follower::new(Project::open(&dir).unwrap());
    let t = Moment::now();
    assert!(follower.look(t).unwrap());
    let first = latest(&follower);
    assert_eq!(first["looked_at"], first["built_at"]);
    assert_eq!(
        first["stale_after_seconds"],
        ris::progress::STALE_AFTER.as_secs()
    );

    // Soon after, nothing is said: the page is handed the same text.
    let handed = follower.latest().get();
    assert!(!follower.look(t + Duration::from_secs(1)).unwrap());
    assert_eq!(follower.latest().get(), handed);

    // Once the bound has passed, a look says so, and builds nothing.
    assert!(!follower.look(t + ris::progress::STALE).unwrap());
    let later = latest(&follower);
    assert!(later["looked_at"].as_u64() >= first["looked_at"].as_u64());
    assert_eq!(later["built_at"], first["built_at"]);
    let handed = follower.latest().get();
    assert!(
        !follower
            .look(t + ris::progress::STALE + Duration::from_secs(1))
            .unwrap()
    );
    assert_eq!(follower.latest().get(), handed);
}

/// The main line the map measures from is read from the configuration
/// when it changes, with no new follower: pointed at a branch that holds
/// the phase's work, the map is built again with nothing changed. A
/// configuration that cannot be read keeps the last good one.
#[test]
fn a_changed_main_line_reaches_the_map_with_no_new_follower() {
    let dir = setup("main-line");
    ok(&dir, "person", &["phase", "open", "the work"]);
    merge_an_item(&dir, "I-1", "work.rs");
    let mut follower = Follower::new(Project::open(&dir).unwrap());
    assert!(built(&mut follower));
    let before = latest(&follower);
    assert_eq!(before["totals"]["changed"], 1, "{before}");
    assert_eq!(before["base"], git(&dir, &["rev-parse", "main"]));
    assert!(!built(&mut follower), "nothing has changed");

    git(&dir, &["branch", "trunk", "phase/P-1"]);
    let config = dir.join(".osiris/config.toml");
    let written = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("main_line = \"trunk\"\n{written}")).unwrap();
    assert!(built(&mut follower), "a changed main line builds the map");
    let after = latest(&follower);
    assert_eq!(after["base"], git(&dir, &["rev-parse", "trunk"]));
    assert_eq!(after["totals"]["changed"], 0, "{after}");
    assert!(!built(&mut follower), "read once");

    // Bytes that are not UTF-8: the map keeps the last good main line.
    let mut bytes = format!("main_line = \"main\"\n{written}").into_bytes();
    bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
    fs::write(&config, bytes).unwrap();
    built(&mut follower);
    assert_eq!(
        latest(&follower)["base"],
        git(&dir, &["rev-parse", "trunk"])
    );
}

#[test]
fn the_map_is_built_again_only_when_what_it_shows_has_changed() {
    let dir = setup("follow");
    let mut follower = Follower::new(Project::open(&dir).unwrap());

    // No phase is open: the first look builds a document that says so
    // and holds no map.
    assert!(built(&mut follower));
    let none = latest(&follower);
    assert_eq!(none["open"], false);
    for key in ["phase", "tip", "nodes", "diffs"] {
        assert!(none.get(key).is_none(), "{key} with no phase open: {none}");
    }
    assert!(none["built_at"].as_u64().unwrap() > 0);
    assert!(!built(&mut follower), "nothing has changed");

    // A phase opens: it is followed, at its branch's tip, which no merge
    // put there.
    ok(&dir, "person", &["phase", "open", "the work"]);
    assert!(built(&mut follower));
    let opened = latest(&follower);
    assert_eq!(opened["open"], true);
    assert_eq!(opened["phase"], "P-1");
    assert_eq!(opened["tip_ref"], "phase/P-1");
    assert_eq!(opened["tip"], git(&dir, &["rev-parse", "phase/P-1"]));
    assert_eq!(opened["tip_item"], Value::Null);
    assert_eq!(opened["tip_merged_at"], Value::Null);
    assert_eq!(opened["judged_at"], Value::Null);
    assert_eq!(opened["totals"]["changed"], 0);

    // A merge moves the document to the new tip and names its item.
    merge_an_item(&dir, "I-1", "work.rs");
    assert!(built(&mut follower));
    let merged = latest(&follower);
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    assert_ne!(merged["tip"], opened["tip"]);
    assert_eq!(merged["tip"], tip.as_str());
    assert_eq!(merged["tip_item"], "I-1");
    assert_eq!(merged["tip_merged_at"], merge_recorded_at(&dir, "I-1"));
    assert_eq!(merged["totals"]["changed"], 1, "{merged}");
    assert!(!built(&mut follower));

    // A claim and a message move the log and not the map: nothing is
    // built, and the document the page is handed is the same text.
    let before = follower.latest().get();
    ok(
        &dir,
        "person",
        &["item", "add", "more work", "--check", "ok"],
    );
    ok(&dir, "heron", &["claim", "I-2"]);
    assert!(!built(&mut follower), "a claim does not rebuild the map");
    ok(
        &dir,
        "person",
        &[
            "send",
            "heron",
            "--kind",
            "question",
            "--about",
            "I-2",
            "how is it going?",
        ],
    );
    assert!(!built(&mut follower), "a message does not rebuild the map");
    assert_eq!(follower.latest().get(), before);

    // A recorded judgement rebuilds it with the tip unchanged, and the
    // map carries the judgement.
    ok(
        &dir,
        "wren",
        &[
            "audit",
            "--file",
            "work.rs",
            "--risk",
            "high",
            "--why",
            "read it first",
        ],
    );
    assert!(built(&mut follower));
    let judged = latest(&follower);
    assert_eq!(judged["tip"], tip.as_str());
    assert_eq!(judged["tip_item"], "I-1");
    assert!(judged["judged_at"].as_u64().unwrap() >= merged["tip_merged_at"].as_u64().unwrap());
    assert!(judged["built_at"].as_u64().unwrap() >= merged["built_at"].as_u64().unwrap());
    assert!(
        judged.to_string().contains("read it first"),
        "the judgement is on the map"
    );
    assert!(!merged.to_string().contains("read it first"));
    assert!(!built(&mut follower));

    // The phase closes: the document says none is open, and holds no map.
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(built(&mut follower));
    let closed = latest(&follower);
    assert_eq!(closed["open"], false);
    assert!(closed.get("nodes").is_none(), "{closed}");
}

#[test]
fn a_failed_build_keeps_the_last_document_and_carries_the_error() {
    let dir = setup("failed");
    ok(&dir, "person", &["phase", "open", "the work"]);
    let mut follower = Follower::new(Project::open(&dir).unwrap());
    assert!(built(&mut follower));
    let good = latest(&follower);
    assert_eq!(good["look_error"], Value::Null);

    // The repository is put out of git's reach: the map cannot be built.
    let (there, away) = (dir.join(".git"), dir.join("git-away"));
    fs::rename(&there, &away).unwrap();
    let failed = follower
        .look(Moment::now())
        .expect_err("no map without a repository");
    let kept = latest(&follower);
    assert_eq!(kept["look_error"], failed.to_string().as_str());
    assert_eq!(kept["tip"], good["tip"], "the last document stands");
    assert_eq!(kept["built_at"], good["built_at"]);
    assert_eq!(kept["nodes"], good["nodes"]);
    // It fails again while the cause stands, and still carries why.
    assert!(follower.look(Moment::now()).is_err());
    assert_ne!(latest(&follower)["look_error"], Value::Null);

    // The repository back as it was: what the document shows is what is
    // there, so nothing is built, and the error no longer stands.
    fs::rename(&away, &there).unwrap();
    assert!(!built(&mut follower));
    assert_eq!(latest(&follower), good);
}
