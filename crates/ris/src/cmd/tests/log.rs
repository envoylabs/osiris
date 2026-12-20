//! `ris export` against a real store (`cmd::own`): one JSONL file per
//! closed phase, scanned first, and enough to verify and replay
//! elsewhere. And `ris log`, the log as a stream.

use std::fs;

use ris::project::{CliError, Project};
use ris_core::command::Command;
use ris_core::event::{Event, Structure, verify};
use ris_core::state::State;
use serde_json::Value;

use super::{export, log};
use crate::cmd::own::{self, add, open, run};

/// The events of the files `names` in `dir`, in order.
fn exported(dir: &std::path::Path, names: &[&str]) -> Vec<Event> {
    names
        .iter()
        .flat_map(|name| {
            fs::read_to_string(dir.join(name))
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<Event>>()
        })
        .collect()
}

/// The message of a command's failure.
fn refused(result: Result<ris::render::Output, CliError>) -> String {
    match result {
        Err(CliError::Other(why)) => why,
        Err(other) => panic!("expected a refusal in words, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

/// `ris watch --from N --once` replays the log from event N, each a JSON
/// line, and returns; a start beyond the log is refused, not waited on.
/// That a running watcher sees what another process appends is the
/// process test's (tests/watch.rs).
#[test]
fn a_watch_once_replays_from_where_it_is_asked_and_refuses_beyond_the_log() {
    let p = own::project("watch-once");
    open(&p, "watching");
    add(&p, "one");
    let out = super::watch(&p, false, Some(1), true, 20).unwrap();
    let events: Vec<Value> = out
        .text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(events[0]["seq"], 1);
    assert_eq!(events[0]["structure"]["event"], "phase_opened");
    assert_eq!(events.last().unwrap()["structure"]["event"], "item_added");
    let later = super::watch(&p, false, Some(2), true, 20).unwrap();
    assert_eq!(later.text.lines().count(), events.len() - 1);
    let beyond = refused(super::watch(&p, false, Some(99), true, 20));
    assert!(
        beyond.starts_with("--from 99 is beyond the log's "),
        "{beyond}"
    );
}

#[test]
fn closed_phases_export_verify_and_replay() {
    let p = own::project("export");
    open(&p, "first");
    add(&p, "one");
    run(&p, &Command::PhaseClose);
    open(&p, "second");
    add(&p, "the acme thing");
    run(&p, &Command::PhaseClose);
    open(&p, "third, still open");

    let out = p.root.join("exported");
    export(&p, &out).unwrap();
    let log = exported(&out, &["P-1.jsonl", "P-2.jsonl"]);
    assert!(
        !out.join("P-3.jsonl").exists(),
        "an open phase is not exported"
    );
    // The files hold the log up to the second close, every event of it
    // and nothing after it.
    let whole = p.load().unwrap().log;
    let closes: Vec<usize> = whole
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e.structure, Structure::PhaseClosed { .. }))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(closes.len(), 2);
    assert_eq!(
        serde_json::to_value(&log).unwrap(),
        serde_json::to_value(&whole[..=closes[1]]).unwrap()
    );
    // Another machine can verify the chain and replay the state.
    assert_eq!(verify(&log).unwrap().len as usize, log.len());
    let state = State::fold(&log).unwrap();
    assert_eq!(state.items.len(), 2);
    assert_eq!(state.phases.len(), 2);

    // Exporting again is a no-op; a file that changed is refused.
    assert!(export(&p, &out).unwrap().text.ends_with("(0 new)"));
    fs::write(out.join("P-1.jsonl"), "tampered\n").unwrap();
    assert!(refused(export(&p, &out)).contains("P-1.jsonl exists and differs"));

    // A denylist that grew since the text went in stops the export
    // before anything is written, naming the field and not the text.
    let config = p.root.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace("denylist = []", "denylist = [\"acme\"]"),
    )
    .unwrap();
    let grown = Project::open(&p.root).unwrap();
    let fresh = p.root.join("fresh");
    let why = refused(export(&grown, &fresh));
    assert!(
        why.contains("`goal`") && !why.contains("acme thing"),
        "{why}"
    );
    assert!(!fresh.exists(), "nothing was written");
}

/// `ris log` is a stream of the log's events from the one asked for: with
/// `--json` one envelope a line, each event's data; without, each event
/// as a bare line of JSON.
#[test]
fn the_log_is_a_stream_of_its_events() {
    let p = own::project("log-stream");
    open(&p, "streams");
    add(&p, "a task");
    let out = log(&p, 1).unwrap();
    assert!(out.stream, "one envelope a line");
    let events = out.json.as_array().expect("the events");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["structure"]["event"], "phase_opened");
    assert_eq!(events[1]["structure"]["item"], "I-1");
    let first: Value = serde_json::from_str(out.text.lines().next().unwrap()).unwrap();
    assert_eq!(first["seq"], 1);
    let later = log(&p, 2).unwrap();
    assert_eq!(later.json.as_array().map(Vec::len), Some(1), "from seq 2");
}
