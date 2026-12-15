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
    let t = Moment::now();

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

/// The seat `kite` in a document, with its role and whether it is
/// attended; `None` where the document does not list it.
fn kite(latest: &Latest) -> Option<(String, bool)> {
    let doc: Value = serde_json::from_str(&latest.get()).unwrap();
    doc["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "kite")
        .map(|s| {
            (
                s["role"].as_str().unwrap().to_owned(),
                s["attended"].as_bool().unwrap(),
            )
        })
}

fn unreadable(latest: &Latest) -> bool {
    let doc: Value = serde_json::from_str(&latest.get()).unwrap();
    doc["config_unreadable"].as_bool().unwrap()
}

/// Write the configuration as a person editing it would, with the seats
/// given after the settings `ris init` wrote.
fn configure(root: &Path, written: &str, seats: &str) {
    std::fs::write(
        root.join(".osiris/config.toml"),
        format!("{written}\n{seats}"),
    )
    .unwrap();
}

#[test]
fn a_change_to_the_configuration_reaches_the_document_with_no_new_follower() {
    let root = project("config");
    let written = std::fs::read_to_string(root.join(".osiris/config.toml")).unwrap();
    let mut follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let t = Moment::now();
    assert!(follower.look(t).unwrap().is_some());
    assert_eq!(kite(&latest), None);
    assert!(!unreadable(&latest));

    // A seat added after the follower was made is listed at the next
    // look, though nothing in the store moved.
    configure(&root, &written, "[agents.kite]\nrole = \"builder\"\n");
    assert!(follower.look(t + second(1)).unwrap().is_some());
    assert_eq!(kite(&latest), Some(("builder".into(), false)));
    assert!(follower.look(t + second(2)).unwrap().is_none(), "read once");

    // Its binding changed: the next document has it as it now is.
    configure(
        &root,
        &written,
        "[agents.kite]\nrole = \"auditor\"\nstart = false\n",
    );
    assert!(follower.look(t + second(3)).unwrap().is_some());
    assert_eq!(kite(&latest), Some(("auditor".into(), true)));

    // A configuration that does not parse leaves the seats as they were
    // and marks the document, with nothing from the file in it.
    configure(&root, &written, "[agents.kite\nrole = \"secret-ish\"\n");
    assert!(follower.look(t + second(4)).unwrap().is_some());
    assert_eq!(kite(&latest), Some(("auditor".into(), true)));
    assert!(unreadable(&latest));
    assert!(!latest.get().contains("secret-ish"));
    assert!(follower.look(t + second(5)).unwrap().is_none());

    // Put right, it is read again and the mark goes.
    configure(&root, &written, "[agents.kite]\nrole = \"builder\"\n");
    assert!(follower.look(t + second(6)).unwrap().is_some());
    assert_eq!(kite(&latest), Some(("builder".into(), false)));
    assert!(!unreadable(&latest));

    // A file that cannot be read as text at all (bytes that are not
    // UTF-8) is taken as one that does not parse: the look succeeds,
    // the seats stay as they were, and the document is marked.
    let mut bytes = written.clone().into_bytes();
    bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
    std::fs::write(root.join(".osiris/config.toml"), bytes).unwrap();
    assert!(follower.look(t + second(7)).unwrap().is_some());
    assert_eq!(kite(&latest), Some(("builder".into(), false)));
    assert!(unreadable(&latest));
    assert!(follower.look(t + second(8)).unwrap().is_none(), "said once");
    configure(&root, &written, "[agents.kite]\nrole = \"builder\"\n");
    assert!(follower.look(t + second(9)).unwrap().is_some());
    assert!(!unreadable(&latest));
}

#[test]
fn a_change_to_the_checks_file_alone_is_read_again() {
    let root = project("checks");
    let mut p = Project::open(&root).unwrap();
    let mut reread = Reread::new(&p);
    assert!(!reread.look(&mut p), "nothing changed");
    std::fs::write(
        root.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    assert!(reread.look(&mut p));
    assert!(p.checks.checks.contains_key("ok"));
    assert!(!reread.unreadable);
}

/// The page ages a document by the wall clock. When that runs ahead of
/// the monotonic clock (set forward, or across a sleep the monotonic
/// clock does not count), the document is built again once it is
/// stale by the wall clock, so a window still following never looks as
/// if it had stopped; within STALE by both clocks it is not.
#[test]
fn a_document_stale_by_the_wall_clock_is_built_again() {
    let root = project("wall");
    let mut follower = Follower::new(Project::open(&root).unwrap());
    let latest = follower.latest();
    let t = Moment::now();
    assert!(follower.look(t).unwrap().is_some());
    assert_eq!(handed(&latest)["built_at"], t.wall);

    // A second on by the monotonic clock and almost STALE on by the wall
    // clock: nothing has moved, and nothing is built.
    let almost = STALE - second(1);
    let near = Moment {
        mono: t.mono + second(1),
        wall: t.wall + almost.as_millis() as u64,
    };
    assert!(follower.look(near).unwrap().is_none());

    // A second more on the monotonic clock, past STALE on the wall
    // clock: built again, at that wall-clock time.
    let woke = Moment {
        mono: t.mono + second(2),
        wall: t.wall + (STALE + second(1)).as_millis() as u64,
    };
    assert!(follower.look(woke).unwrap().is_some());
    assert_eq!(handed(&latest)["built_at"], woke.wall);
}

/// A moment's span after another is the longer of its two clocks',
/// and a clock that went back counts as no time.
#[test]
fn a_moment_is_as_late_as_either_clock_says() {
    let t = Moment {
        mono: Instant::now(),
        wall: 1_000_000,
    };
    let at = |mono: u64, wall: u64| Moment {
        mono: t.mono + second(mono),
        wall,
    };
    assert_eq!(at(5, 1_002_000).since(t), second(5));
    assert_eq!(at(1, 1_090_000).since(t), second(90));
    assert_eq!(at(3, 10_000).since(t), second(3));
    assert_eq!((t + second(7)).since(t), second(7));
    assert_eq!(t.since(t + second(7)), Duration::ZERO);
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
        reasoning: None,
    })
    .unwrap();
    let runs = root.join(crate::project::DIR).join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let output = runs.join("heron-1.jsonl");
    std::fs::write(&output, "{\"type\":\"system\"}\n").unwrap();

    let mut follower = Follower::new(Project::open(&root).unwrap());
    let t = Moment::now();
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
    let t = Moment::now();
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
    let t = Moment::now();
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
    // follower reaches, even on a machine running other seats' full
    // test runs at the same time (the integration tests' DEADLINE).
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(180);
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
