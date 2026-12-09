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
