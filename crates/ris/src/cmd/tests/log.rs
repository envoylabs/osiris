//! `ris export` against a real store (`cmd::own`): one JSONL file per
//! closed phase, scanned first, and enough to verify and replay
//! elsewhere. And `ris log`, the log as a stream, `ris watch`, and
//! `ris import` of a backlog.

use std::fs;

use ris::project::Project;
use ris_core::command::Command;
use ris_core::event::{Event, Structure, verify};
use ris_core::state::State;
use serde_json::Value;

use super::{export, import, log};
use crate::cmd::own::{self, add, open, refused, run};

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

/// `ris import` of a backlog: a seat's is refused, as the decisions it
/// records are the person's; a dry run says what it would import and
/// writes nothing; the import writes it all and names what it added;
/// the same file again is refused and writes nothing. What the plan
/// holds, and each problem it names, is tested in `tests/import.rs`.
#[test]
fn a_backlog_imports_whole_or_not_at_all_and_only_by_the_person() {
    let p = own::project("import");
    open(&p, "import");
    let file = p.root.join("backlog.toml");
    let good = include_str!("../../tests/backlog.toml");
    fs::write(&file, good).unwrap();
    let nothing_written = |p: &Project| {
        let l = p.load().unwrap();
        assert!(l.state.items.is_empty() && l.state.decisions.is_empty());
    };

    let heron = ris_core::ids::Actor::Agent(ris_core::ids::AgentName("heron".to_owned()));
    assert!(refused(import(&p, &heron, &file, false)).contains("the person's"));
    nothing_written(&p);

    let person = ris_core::ids::Actor::Person;
    let dry = import(&p, &person, &file, true).unwrap();
    assert_eq!(
        dry.text,
        "valid: would import 2 item(s) and 3 decision(s), 1 of them open; nothing written"
    );
    nothing_written(&p);

    // A file with a problem is refused, dry or not, and writes nothing.
    let bad = p.root.join("bad.toml");
    fs::write(
        &bad,
        "[[decision]]\nquestion = \"No recommendation\"\noptions = [\"a\", \"b\"]\nrationale = \"open\"\n",
    )
    .unwrap();
    for dry_run in [true, false] {
        let why = refused(import(&p, &person, &bad, dry_run));
        assert!(why.contains("1 problem(s)"), "{why}");
        nothing_written(&p);
    }

    let done = import(&p, &person, &file, false).unwrap();
    assert_eq!(
        done.text,
        "imported items I-1 to I-2 and decisions D-1 to D-3; 1 open, waiting in ris inbox"
    );
    let l = p.load().unwrap();
    let shown = |id: &str| {
        ris::render::show(&l, id, &person, ris::style::Styling::PLAIN)
            .unwrap()
            .text
    };
    assert!(shown("I-2").contains("depends on: I-1"), "{}", shown("I-2"));
    let d2 = shown("D-2");
    assert!(
        d2.contains("later, with leases") && d2.contains("taken by the person"),
        "{d2}"
    );
    // The open question waits for the person, its recommendation intact.
    let inbox = ris::render::inbox(
        &l,
        &person,
        false,
        Vec::new(),
        &ris::render::Held::default(),
        ris::style::Styling::PLAIN,
    )
    .json;
    let waiting = inbox["decisions"].as_array().unwrap();
    assert_eq!(waiting.len(), 1, "{inbox}");
    assert_eq!(waiting[0]["id"], "D-3", "{inbox}");
    assert_eq!(waiting[0]["recommended"], 1, "{inbox}");

    // It is decided like any other.
    run(
        &p,
        &Command::Decide {
            decision: ris_core::ids::DecisionId(3),
            by: person.clone(),
            chosen: ris_core::command::Choice::Option(1),
            rationale: p.text("rationale", "agreed").unwrap(),
        },
    );

    let before = p.load().unwrap().log.len();
    let why = refused(import(&p, &person, &file, false));
    assert!(
        why.starts_with("refused: nothing was imported; 5 problem(s):\n  item 1: "),
        "{why}"
    );
    assert_eq!(p.load().unwrap().log.len(), before, "nothing written");
}

/// A file whose second item the core would refuse, as its goal names a
/// finding about merged work and does not say whether it corrects it,
/// is refused by the dry run and by the import, and neither writes the
/// item before it. Once the item says which, the file is imported whole.
#[test]
fn a_backlog_the_core_would_refuse_part_way_is_refused_with_nothing_written() {
    use ris_core::ids::{Actor, AgentName, ItemId};
    let p = own::project("import-refused-by-the-core");
    open(&p, "import");
    add(&p, "the merged work");
    own::merged(&p, 1, "commit-of-1");
    run(
        &p,
        &Command::MessageSend {
            from: Actor::Agent(AgentName("wren".to_owned())),
            to: AgentName("heron".to_owned()),
            kind: ris_core::primitives::MessageKind::Finding,
            about: Some(ItemId(1)),
            body: p.text("body", "a fault in the merged work").unwrap(),
        },
    );
    let before = p.load().unwrap().log.len();
    let file = p.root.join("backlog.toml");
    let source = "[[item]]\ngoal = \"first\"\n\n[[item]]\ngoal = \"Fix what M-1 found\"\n";
    fs::write(&file, source).unwrap();
    for dry_run in [true, false] {
        let why = refused(import(&p, &Actor::Person, &file, dry_run));
        assert!(
            why.starts_with("refused: nothing was imported; 1 problem(s):\n  item 2: ")
                && why.contains("`no_rework = true`"),
            "{why}"
        );
        assert_eq!(p.load().unwrap().log.len(), before, "nothing written");
    }

    fs::write(&file, format!("{source}reworks = \"I-1\"\n")).unwrap();
    let done = import(&p, &Actor::Person, &file, false).unwrap();
    assert_eq!(done.text, "imported items I-2 to I-3 and decisions none");
    let l = p.load().unwrap();
    assert_eq!(l.state.items[&ItemId(3)].reworks, Some(ItemId(1)));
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
    assert_eq!(state.items.size(), 2);
    assert_eq!(state.phases.size(), 2);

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

/// An import writes one command after another: each after the first is
/// written by a process that has appended. Where a newer ris writes
/// after the first, the import stops at the second naming the first, and
/// is not handed over to import the file from its start.
#[test]
fn an_import_carries_what_it_appended_from_each_write_to_the_next() {
    let p = own::project("import-appended");
    open(&p, "import");
    let file = p.root.join("backlog.toml");
    fs::write(&file, include_str!("../../tests/backlog.toml")).unwrap();
    own::newer_writes_after(&p, "item_added");
    let imported = import(&p, &ris_core::ids::Actor::Person, &file, false);
    own::stopped_having_appended(imported, &["item_added"]);
}
