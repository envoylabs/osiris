//! The follower against a real store: a project of the test's own, which
//! a second handle on the store changes as a seat's command would. The
//! time of each look is given, so no test waits for a fixed time; the
//! one that runs the follower on its thread waits for what it looks for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName};
use serde_json::Value;

use super::*;

/// A project in a directory of the test's own, named in its canonical
/// form. Not a git repository: nothing here asks git.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-follower-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    Project::init(&dir, false).unwrap();
    dir
}

/// Open the next phase, through a handle of its own on the store.
fn open_phase(root: &Path) {
    let mut p = Project::open(root).unwrap();
    let goal = p.text("goal", "follow the work").unwrap();
    p.run(&Command::PhaseOpen {
        goal,
        move_on: false,
        branch: None,
    })
    .unwrap();
}

/// The open phase's id in a document, or null with none open.
fn phase(doc: &str) -> Value {
    serde_json::from_str::<Value>(doc).expect("a document")["phase"]["id"].clone()
}

fn second(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn the_document_is_built_again_when_what_is_seen_moves_or_it_is_stale() {
    let log = |len| (len, Hash::ZERO);
    let seen = Signal {
        log: log(4),
        outputs: vec![("heron".to_owned(), 100)],
    };
    assert!(!due(&seen, &seen.clone(), second(1)));
    assert!(due(&seen, &seen.clone(), STALE));
    let moved = Signal {
        log: log(5),
        ..seen.clone()
    };
    assert!(due(&seen, &moved, second(1)));
    let grown = Signal {
        outputs: vec![("heron".to_owned(), 160)],
        ..seen.clone()
    };
    assert!(due(&seen, &grown, second(1)));
    let another = Signal {
        outputs: Vec::new(),
        ..seen.clone()
    };
    assert!(due(&seen, &another, second(1)));
}

#[test]
fn a_change_in_the_store_reaches_what_the_window_hands_the_page() {
    let root = project("change");
    let mut follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let t = Instant::now();

    // The first look builds the document: no phase is open yet, and the
    // phase that opens next is named.
    assert!(follower.look(t).unwrap().is_some());
    assert_eq!(phase(&latest.get()), Value::Null);
    let doc: Value = serde_json::from_str(&latest.get()).unwrap();
    assert_eq!(doc["next_phase"]["phase"], "P-1");

    // Nothing has moved: nothing is built.
    assert!(follower.look(t + second(1)).unwrap().is_none());

    // A phase opens: the next look builds, and the window hands it on.
    open_phase(&root);
    assert!(follower.look(t + second(2)).unwrap().is_some());
    assert_eq!(phase(&latest.get()), "P-1");
    assert!(follower.look(t + second(3)).unwrap().is_none());

    // Left alone for long enough, it is built again all the same.
    assert!(follower.look(t + second(3) + STALE).unwrap().is_some());
}

#[test]
fn a_running_seat_s_output_growing_builds_the_document_again() {
    let root = project("output");
    open_phase(&root);
    // heron's agent starts. With no run lock to say otherwise, its run
    // counts as alive.
    let mut p = Project::open(&root).unwrap();
    let runner = p.text("runner", "a stand-in").unwrap();
    p.run(&Command::RunStart {
        seat: AgentName("heron".to_owned()),
        actor: Actor::Person,
        runner,
        model: None,
    })
    .unwrap();
    let runs = root.join(crate::project::DIR).join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let output = runs.join("heron-1.jsonl");
    std::fs::write(&output, "{\"type\":\"system\"}\n").unwrap();

    let mut follower = Follower::new(Project::open(&root).unwrap());
    let t = Instant::now();
    assert!(follower.look(t).unwrap().is_some());
    // heron is running now, so its output is watched from here: seen
    // for the first time, it counts as a move once.
    assert!(follower.look(t + second(1)).unwrap().is_some());
    assert!(follower.look(t + second(2)).unwrap().is_none());

    let mut more = std::fs::read_to_string(&output).unwrap();
    more.push_str("{\"type\":\"assistant\"}\n");
    std::fs::write(&output, more).unwrap();
    let doc = follower.look(t + second(3)).unwrap().expect("built again");
    assert_eq!(
        doc.phase_state.expect("a phase").running,
        [AgentName("heron".to_owned())]
    );
}

/// The document the window hands the page, as JSON.
fn handed(latest: &Latest) -> Value {
    serde_json::from_str(&latest.get()).expect("a document")
}

/// A store whose log no longer verifies, through a handle of its own:
/// an event appended in the right place in the chain, with a hash that
/// is not its own. Every load fails from here, as with a store that
/// cannot be read.
fn break_the_log(root: &Path) {
    use ris_core::store::Store;
    let path = root.join(crate::project::DIR).join("store.sqlite");
    let mut store = ris_store_sqlite::SqliteStore::open(&path).unwrap();
    let last = store.read_all().unwrap().pop().expect("an event");
    let bad = ris_core::event::Event {
        seq: last.seq + 1,
        prev: last.hash,
        hash: Hash::ZERO,
        ..last
    };
    store.append(&[bad]).unwrap();
}

#[test]
fn a_look_that_fails_leaves_the_document_as_it_was_and_names_why() {
    let root = project("failing");
    open_phase(&root);
    let mut follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let t = Instant::now();
    assert!(follower.look(t).unwrap().is_some());
    let built = handed(&latest);
    assert_eq!(built["look_error"], Value::Null);
    assert!(built["built_at"].is_u64(), "{built}");
    assert_eq!(built["stale_after_seconds"], STALE_AFTER.as_secs());

    break_the_log(&root);
    let why = follower.look(t + second(1)).unwrap_err().to_string();
    let now = handed(&latest);
    assert_eq!(now["look_error"], why.as_str());
    // The rest is the document built before, built_at and all.
    let mut rest = now.clone();
    rest["look_error"] = Value::Null;
    assert_eq!(rest, built);

    // Looks go on failing, past the time a document is built again
    // regardless, and the document still says so.
    assert!(follower.look(t + second(2) + STALE).is_err());
    assert_eq!(handed(&latest)["built_at"], built["built_at"]);
    assert_eq!(handed(&latest)["look_error"], why.as_str());
}

#[test]
fn a_look_that_succeeds_clears_a_failure_before_it() {
    let root = project("recovers");
    let mut follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let t = Instant::now();
    assert!(follower.look(t).unwrap().is_some());

    // A look that finds nothing moved, after one that failed.
    latest.failed("the store is busy".to_owned());
    assert_eq!(handed(&latest)["look_error"], "the store is busy");
    assert!(follower.look(t + second(1)).unwrap().is_none());
    assert_eq!(handed(&latest)["look_error"], Value::Null);

    // A look that builds, after one that failed.
    latest.failed("the store is busy".to_owned());
    open_phase(&root);
    assert!(follower.look(t + second(2)).unwrap().is_some());
    let doc = handed(&latest);
    assert_eq!(doc["look_error"], Value::Null);
    assert_eq!(doc["phase"]["id"], "P-1");
}

#[test]
fn the_follower_on_its_thread_carries_a_change_to_the_window() {
    let root = project("thread");
    let follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let stop = Arc::new(AtomicBool::new(false));
    let running = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || follow(follower, Duration::from_millis(10), &stop))
    };
    // Wait for what is looked for, with a deadline that only a broken
    // follower reaches.
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "the follower never {what}");
            std::thread::yield_now();
        }
    };
    until("built the first document", &|| !latest.get().is_empty());
    assert_eq!(phase(&latest.get()), Value::Null);
    open_phase(&root);
    until("saw the phase open", &|| phase(&latest.get()) == "P-1");
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    running.join().unwrap();
}
