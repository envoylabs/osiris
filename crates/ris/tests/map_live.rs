//! The open phase's map kept current (`ris::map_live`), against a
//! repository and a store the test makes: the follower's looks are made
//! by the test, one at a time, and the test changes the work between
//! them as the person and the seats would, writing the log through the
//! project as `ris` writes it and moving the phase's branch with git as
//! a merge does. No `ris` process runs, no test waits, and none opens a
//! window.

use crate::common;
use common::built::git;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ris::map_live::Follower;
use ris::progress::Moment;
use ris::project::Project;
use ris_core::command::{Command as Step, Rework, Tag};
use ris_core::ids::{Actor, AgentName, CommitHash, EvidenceId, Hash, ItemId};
use ris_core::primitives::{MessageKind, RiskLevel};
use serde_json::Value;

/// Record `step` in the log of the project at `dir`, as the command
/// that takes it would.
fn record(dir: &Path, step: &Step) {
    Project::open(dir)
        .unwrap()
        .run(&ris::project::Appended::none(), step)
        .unwrap_or_else(|e| panic!("{:?}: {e}", step.kind()));
}

/// `s` as the text of the project at `dir`.
fn text(dir: &Path, s: &str) -> ris_core::text::Text {
    Project::open(dir).unwrap().text("text", s).unwrap()
}

fn heron() -> AgentName {
    AgentName("heron".to_owned())
}

/// The person's `ris item add <goal>`, in the open phase.
fn add(dir: &Path, goal: &str) {
    record(
        dir,
        &Step::ItemAdd {
            goal: text(dir, goal),
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: Rework::Unstated,
        },
    );
}

/// The person's `ris phase open <goal>`: the phase in the log, and its
/// branch from the main line.
fn open_phase(dir: &Path, goal: &str) {
    record(
        dir,
        &Step::PhaseOpen {
            goal: text(dir, goal),
            move_on: false,
            branch: None,
        },
    );
    git(dir, &["branch", "phase/P-1", "main"]);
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
    Project::init(&dir, true).unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    dir
}

/// Add an item, and merge one source file as its work onto the phase's
/// branch, as the lead's hand-over does: the commit on the branch, then
/// the item done and merged at it. The main checkout is left on `main`.
fn merge_an_item(dir: &Path, item: u32, file: &str) {
    add(dir, "some work");
    git(dir, &["switch", "-q", "phase/P-1"]);
    record(
        dir,
        &Step::Claim {
            item: ItemId(item),
            agent: heron(),
        },
    );
    fs::write(dir.join(file), "pub fn work() {}\n").unwrap();
    git(dir, &["add", "-A"]);
    let trailers = format!("Item: I-{item}\nAgent: heron");
    git(dir, &["commit", "-q", "-m", "feat: work", "-m", &trailers]);
    let commit = CommitHash(git(dir, &["rev-parse", "HEAD"]));
    record(
        dir,
        &Step::Done {
            item: ItemId(item),
            by: heron(),
            evidence: vec![EvidenceId(Hash::ZERO)],
        },
    );
    record(
        dir,
        &Step::Merge {
            item: ItemId(item),
            commit,
        },
    );
    git(dir, &["switch", "-q", "main"]);
}

/// When the log recorded the merge of `item`.
fn merge_recorded_at(dir: &Path, item: &str) -> Value {
    Project::open(dir)
        .unwrap()
        .load()
        .unwrap()
        .log
        .iter()
        .map(|e| serde_json::to_value(e).unwrap())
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

/// One look that succeeds: the follower after it, and whether it built
/// the document.
fn looked(follower: Follower) -> (Follower, bool) {
    let (follower, built) = follower.looked(Moment::now());
    (follower, built.unwrap_or_else(|e| panic!("a look: {e}")))
}

/// The follower after a look that built the document.
fn built(follower: Follower) -> Follower {
    let (follower, built) = looked(follower);
    assert!(built, "the look built nothing");
    follower
}

/// The follower after a look that built nothing, which is `why`.
fn unbuilt(follower: Follower, why: &str) -> Follower {
    let (follower, built) = looked(follower);
    assert!(!built, "{why}");
    follower
}

/// The document says when it was last looked at and found still the
/// map, no oftener than the follower's bound, and without being built
/// again; the time of each look is the test's, so none waits.
#[test]
fn a_look_that_builds_nothing_still_says_the_document_was_looked_at() {
    let dir = setup("looked");
    let follower = Follower::new(Project::open(&dir).unwrap());
    let t = Moment::now();
    let (follower, built) = follower.looked(t);
    assert!(built.unwrap());
    let first = latest(&follower);
    assert_eq!(first["looked_at"], first["built_at"]);
    assert_eq!(
        first["stale_after_seconds"],
        ris::progress::STALE_AFTER.as_secs()
    );

    // Soon after, nothing is said: the page is handed the same text.
    let handed = follower.latest().get();
    let (follower, built) = follower.looked(t + Duration::from_secs(1));
    assert!(!built.unwrap());
    assert_eq!(follower.latest().get(), handed);

    // Once the bound has passed, a look says so, and builds nothing.
    let (follower, built) = follower.looked(t + ris::progress::STALE);
    assert!(!built.unwrap());
    let later = latest(&follower);
    assert!(later["looked_at"].as_u64() >= first["looked_at"].as_u64());
    assert_eq!(later["built_at"], first["built_at"]);
    let handed = follower.latest().get();
    let (follower, built) = follower.looked(t + ris::progress::STALE + Duration::from_secs(1));
    assert!(!built.unwrap());
    assert_eq!(follower.latest().get(), handed);
}

/// The main line the map measures from is read from the configuration
/// when it changes, with no new follower: pointed at a branch that holds
/// the phase's work, the map is built again with nothing changed. A
/// configuration that cannot be read keeps the last good one.
#[test]
fn a_changed_main_line_reaches_the_map_with_no_new_follower() {
    let dir = setup("main-line");
    open_phase(&dir, "the work");
    merge_an_item(&dir, 1, "work.rs");
    let follower = Follower::new(Project::open(&dir).unwrap());
    let follower = built(follower);
    let before = latest(&follower);
    assert_eq!(before["totals"]["changed"], 1, "{before}");
    assert_eq!(before["base"], git(&dir, &["rev-parse", "main"]));
    let follower = unbuilt(follower, "nothing has changed");

    git(&dir, &["branch", "trunk", "phase/P-1"]);
    let config = dir.join(".osiris/config.toml");
    let written = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("main_line = \"trunk\"\n{written}")).unwrap();
    let follower = built(follower);
    let after = latest(&follower);
    assert_eq!(after["base"], git(&dir, &["rev-parse", "trunk"]));
    assert_eq!(after["totals"]["changed"], 0, "{after}");
    let follower = unbuilt(follower, "read once");

    // Bytes that are not UTF-8: the map keeps the last good main line.
    let bytes = [
        format!("main_line = \"main\"\n{written}").as_bytes(),
        &[0xff, 0xfe, b'\n'],
    ]
    .concat();
    fs::write(&config, bytes).unwrap();
    let (follower, _) = looked(follower);
    assert_eq!(
        latest(&follower)["base"],
        git(&dir, &["rev-parse", "trunk"])
    );
}

#[test]
fn the_map_is_built_again_only_when_what_it_shows_has_changed() {
    let dir = setup("follow");
    let follower = Follower::new(Project::open(&dir).unwrap());

    // No phase is open: the first look builds a document that says so
    // and holds no map.
    let follower = built(follower);
    let none = latest(&follower);
    assert_eq!(none["open"], false);
    for key in ["phase", "tip", "nodes", "diffs"] {
        assert!(none.get(key).is_none(), "{key} with no phase open: {none}");
    }
    assert!(none["built_at"].as_u64().unwrap() > 0);
    let follower = unbuilt(follower, "nothing has changed");

    // A phase opens: it is followed, at its branch's tip, which no merge
    // put there.
    open_phase(&dir, "the work");
    let follower = built(follower);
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
    merge_an_item(&dir, 1, "work.rs");
    let follower = built(follower);
    let merged = latest(&follower);
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    assert_ne!(merged["tip"], opened["tip"]);
    assert_eq!(merged["tip"], tip.as_str());
    assert_eq!(merged["tip_item"], "I-1");
    assert_eq!(merged["tip_merged_at"], merge_recorded_at(&dir, "I-1"));
    assert_eq!(merged["totals"]["changed"], 1, "{merged}");
    let follower = unbuilt(follower, "nothing the map shows has changed");

    // A claim and a message move the log and not the map: nothing is
    // built, and the document the page is handed is the same text.
    let before = follower.latest().get();
    add(&dir, "more work");
    record(
        &dir,
        &Step::Claim {
            item: ItemId(2),
            agent: heron(),
        },
    );
    let follower = unbuilt(follower, "a claim does not rebuild the map");
    record(
        &dir,
        &Step::MessageSend {
            from: Actor::Person,
            to: heron(),
            kind: MessageKind::Question,
            about: Some(ItemId(2)),
            body: text(&dir, "how is it going?"),
        },
    );
    let follower = unbuilt(follower, "a message does not rebuild the map");
    assert_eq!(follower.latest().get(), before);

    // A recorded judgement rebuilds it with the tip unchanged, and the
    // map carries the judgement.
    record(
        &dir,
        &Step::JudgeRisk {
            by: AgentName("wren".to_owned()),
            level: RiskLevel::High,
            path: text(&dir, "work.rs"),
            why: text(&dir, "read it first"),
        },
    );
    let follower = built(follower);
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
    let follower = unbuilt(follower, "nothing the map shows has changed");

    // The phase closes: the document says none is open, and holds no map.
    record(&dir, &Step::PhaseClose);
    let follower = built(follower);
    let closed = latest(&follower);
    assert_eq!(closed["open"], false);
    assert!(closed.get("nodes").is_none(), "{closed}");
}

#[test]
fn a_failed_build_keeps_the_last_document_and_carries_the_error() {
    let dir = setup("failed");
    open_phase(&dir, "the work");
    let follower = Follower::new(Project::open(&dir).unwrap());
    let follower = built(follower);
    let good = latest(&follower);
    assert_eq!(good["look_error"], Value::Null);

    // The repository is put out of git's reach: the map cannot be built.
    let (there, away) = (dir.join(".git"), dir.join("git-away"));
    fs::rename(&there, &away).unwrap();
    let (follower, failed) = follower.looked(Moment::now());
    let failed = failed.expect_err("no map without a repository");
    let kept = latest(&follower);
    assert_eq!(kept["look_error"], failed.to_string().as_str());
    assert_eq!(kept["tip"], good["tip"], "the last document stands");
    assert_eq!(kept["built_at"], good["built_at"]);
    assert_eq!(kept["nodes"], good["nodes"]);
    // It fails again while the cause stands, and still carries why.
    let (follower, again) = follower.looked(Moment::now());
    assert!(again.is_err());
    assert_ne!(latest(&follower)["look_error"], Value::Null);

    // The repository back as it was: what the document shows is what is
    // there, so nothing is built, and the error no longer stands.
    fs::rename(&away, &there).unwrap();
    let follower = unbuilt(follower, "nothing the map shows has changed");
    assert_eq!(latest(&follower), good);
}
