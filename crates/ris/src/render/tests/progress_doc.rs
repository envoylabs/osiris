//! The progress page's document, built from a log the test writes: each
//! part `ris summary --json` or the person's `ris inbox --json` also
//! carries is the same there, the rest says what happened, and the
//! whole fits `page.progress` of the committed schema with every object
//! closed. What the document is given of each seat beside the log is
//! `status::summary_seats`'s, tested in `tests/status.rs`.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, CheckId, CommitHash, EvidenceId, Hash, ItemId, PhaseId};
use ris_core::primitives::{DecisionClass, MessageKind};
use serde_json::{Value, json};

use super::{GOAL_START, progress};
use crate::config::Role;
use crate::page_schema::validate_page;
use crate::project::Loaded;
use crate::render::{Held, inbox, summary};
use crate::style::Styling;
use crate::written::{
    add, agent, checked, claim, depending, done, loaded, never_run, open, raise, retire, seat, text,
};

/// The seats of the project the document is built for.
const SEATS: &[(&str, Role)] = &[
    ("heron", Role::Lead),
    ("rook", Role::Builder),
    ("wren", Role::Auditor),
];

/// The run of `check` against I-<item>, as a hand-over's work records
/// it.
fn ran(item: u32, check: &str, passed: bool) -> Command {
    Command::CheckRan {
        item: ItemId(item),
        check: CheckId(check.to_owned()),
        passed,
        evidence: EvidenceId(Hash::ZERO),
    }
}

/// The document of `l` as the library builds it, given what `ris
/// summary` is given where no seat's run is alive, held to the schema.
fn document(l: &Loaded) -> Value {
    let reads = never_run(l, SEATS);
    let doc = progress(
        l,
        &reads.running,
        reads.seats,
        reads.reviewed,
        &[],
        &reads.supervisor,
        0,
    );
    let doc = serde_json::to_value(doc).unwrap();
    validate_page("progress", &doc);
    doc
}

/// The person's `ris summary --json`, for the same seats.
fn summary_data(l: &Loaded) -> Value {
    summary(
        l,
        &Actor::Person,
        false,
        Vec::new(),
        never_run(l, SEATS),
        Styling::PLAIN,
    )
    .json
}

/// The ids of a list of records, by `key`.
fn ids<'a>(list: &'a Value, key: &str) -> Vec<&'a str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v[key].as_str().unwrap())
        .collect()
}

#[test]
fn the_document_carries_the_phase_its_items_seats_decisions_checks_and_events() {
    let long = "a goal with no full stop that runs on and on ".repeat(4);
    let (heron, rook) = (|| agent("heron"), || agent("rook"));
    let l = loaded([
        open("show the progress"),
        checked("The work. With more said after it.", &["fixed"]),
        add(long.trim(), Tag::Open),
        checked("cannot pass", &["bad"]),
        depending("after I-3", Tag::Open, &[3]),
        add("not wanted", Tag::Open),
        retire(5, "not wanted"),
        // A failed run on each of I-1 and I-3; I-2 set aside on a
        // decision; a mechanical decision, taken as it is raised.
        claim(1, "heron"),
        ran(1, "fixed", false),
        claim(3, "heron"),
        ran(3, "bad", false),
        claim(2, "rook"),
        raise(
            rook(),
            Some(2),
            DecisionClass::Substantive,
            "which?",
            &["a", "b"],
        ),
        raise(
            heron(),
            Some(3),
            DecisionClass::Mechanical,
            "which?",
            &["a", "b"],
        ),
        // I-1's check passes once fixed, and I-1 merges; wren audits it,
        // sends a finding and is started, and stops.
        ran(1, "fixed", true),
        done(1, "heron"),
        Command::Merge {
            item: ItemId(1),
            commit: CommitHash("abc".to_owned()),
            lines: None,
        },
        Command::Audit {
            item: ItemId(1),
            by: seat("wren"),
        },
        Command::MessageSend {
            from: agent("wren"),
            to: seat("heron"),
            kind: MessageKind::Finding,
            about: Some(ItemId(1)),
            body: text("a nit"),
        },
        Command::RunStart {
            seat: seat("wren"),
            actor: Actor::Person,
            runner: text("claude"),
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
        Command::RunStop {
            seat: seat("wren"),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
            resets_at: None,
            ended_at: None,
            held_back_until: None,
            unreachable: false,
            usage_limit: None,
        },
    ]);

    let doc = document(&l);

    // What the summary and the person's inbox carry too is the same.
    let summary = summary_data(&l);
    for key in ["phase_state", "seats", "graph"] {
        assert_eq!(doc[key], summary[key], "{key}");
    }
    let queue = inbox(
        &l,
        &Actor::Person,
        false,
        Vec::new(),
        &Held::default(),
        Styling::PLAIN,
    )
    .json;
    assert_eq!(doc["decisions"], queue["decisions"]);
    assert_eq!(ids(&doc["decisions"], "id"), ["D-1"]);
    assert_eq!(doc["phase"]["id"], "P-1");
    assert_eq!(doc["phase"]["goal"], "show the progress");
    assert_eq!(doc["next_phase"], Value::Null);

    // The retired item is left out; each other one says where it is.
    let items = &doc["items"];
    assert_eq!(ids(items, "id"), ["I-1", "I-2", "I-3", "I-4"]);
    let row = |n: usize| {
        let i = &items[n];
        json!([i["state"], i["seat"], i["waits_on"], i["audited_by"]])
    };
    assert_eq!(row(0), json!(["merged", "heron", [], ["wren"]]));
    assert_eq!(row(1), json!(["blocked", null, ["D-1"], []]));
    assert_eq!(row(2), json!(["claimed", "heron", [], []]));
    assert_eq!(row(3), json!(["waiting", null, ["I-3"], []]));
    assert_eq!(items[0]["goal_start"], "The work.");
    let cut = items[1]["goal_start"].as_str().unwrap();
    assert_eq!(cut.chars().count(), GOAL_START);
    assert!(cut.ends_with('…') && long.starts_with(cut.trim_end_matches('…')));

    // Failed runs, newest first: I-1's has passed since, I-3's has not.
    let failed = &doc["failed_checks"];
    let said: Vec<Value> = failed
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!([f["item"], f["check"], f["passed_since"]]))
        .collect();
    assert_eq!(
        said,
        [json!(["I-3", "bad", false]), json!(["I-1", "fixed", true])]
    );
    assert!(failed[0]["at"].as_u64().unwrap() >= failed[1]["at"].as_u64().unwrap());

    // The events the page lists, newest first, each in words.
    let events = doc["events"].as_array().unwrap();
    let lines: Vec<&str> = events.iter().map(|e| e["line"].as_str().unwrap()).collect();
    assert_eq!(
        lines,
        [
            "wren stopped",
            "wren started",
            "wren sent heron a finding about I-1",
            "heron merged I-1",
            "heron took D-2: option 0",
            "heron raised D-2 (mechanical) about I-3",
            "rook raised D-1 (substantive) about I-2",
            "rook claimed I-2",
            "heron claimed I-3",
            "heron claimed I-1",
        ]
    );
    assert_eq!(
        ids(&doc["events"], "kind"),
        [
            "seat_stopped",
            "seat_started",
            "finding",
            "merge",
            "decision_taken",
            "decision_raised",
            "decision_raised",
            "claim",
            "claim",
            "claim",
        ]
    );
    for pair in events.windows(2) {
        assert!(pair[0]["seq"].as_u64() > pair[1]["seq"].as_u64());
        assert!(pair[0]["at"].as_u64() >= pair[1]["at"].as_u64());
    }
    assert!(events.iter().all(|e| e["at"].as_u64() > Some(0)));
    assert_eq!(events[4]["decision"], "D-2");
    assert_eq!(events[4]["item"], "I-3");
    assert_eq!(events[4]["by"], json!({"kind": "agent", "seat": "heron"}));
}

/// An item carries the decisions about it, with the answer and the
/// rationale of one taken, and the messages about it in full, newest
/// first, as `ris show` gives them to the person; and a seat that holds
/// an item carries it, with what its items wait on.
#[test]
fn an_item_carries_its_decisions_and_messages_and_a_seat_its_items_and_waits() {
    let l = loaded([
        open("show why"),
        add("the work", Tag::Open),
        add("set aside", Tag::Open),
        claim(1, "rook"),
        raise(
            agent("rook"),
            Some(1),
            DecisionClass::Mechanical,
            "which file?",
            &["a", "b"],
        ),
        crate::written::send(agent("heron"), "rook", Some(1), "first\nin full"),
        crate::written::send(agent("heron"), "rook", Some(1), "second"),
        crate::written::send(Actor::Person, "rook", Some(1), "the person's own"),
        claim(2, "heron"),
        raise(
            agent("heron"),
            Some(2),
            DecisionClass::Substantive,
            "which store?",
            &["a", "b"],
        ),
    ]);
    let doc = document(&l);
    let first = &doc["items"][0];
    assert_eq!(ids(&first["decisions"], "id"), ["D-1"]);
    assert_eq!(first["decisions"][0]["state"], "taken");
    assert_eq!(first["decisions"][0]["rationale"], "the first is enough");
    // Newest first, and none the person sent.
    assert_eq!(ids(&first["messages"], "id"), ["M-2", "M-1"]);
    assert_eq!(first["messages"][1]["body"], "first\nin full");
    let seats = doc["seats"].as_array().unwrap();
    let rook = seats.iter().find(|s| s["seat"] == "rook").unwrap();
    assert_eq!(rook["in_hand"], json!(["I-1"]));
    assert_eq!(rook["waits"], json!([]));
    let heron = seats.iter().find(|s| s["seat"] == "heron").unwrap();
    assert_eq!(heron["in_hand"], json!([]));
    assert_eq!(
        heron["waits"],
        json!([{"item": "I-2", "on": "D-2", "state": "open",
                "said": "I-2 waits on D-2 (open)"}])
    );
}

#[test]
fn with_no_phase_open_the_document_says_so_and_what_is_tagged_for_the_next() {
    let l = loaded([
        add("the first work", Tag::Phase(PhaseId(1))),
        add("in the backlog", Tag::Open),
    ]);

    let doc = document(&l);
    let summary = summary_data(&l);
    for key in ["phase_state", "next_phase", "seats", "graph"] {
        assert_eq!(doc[key], summary[key], "{key}");
    }
    assert_eq!(doc["phase"], Value::Null);
    assert_eq!(doc["phase_state"], Value::Null);
    assert_eq!(doc["next_phase"]["phase"], "P-1");
    assert_eq!(ids(&doc["next_phase"]["items"], "id"), ["I-1"]);
    assert_eq!(doc["items"], json!([]));
    assert_eq!(doc["failed_checks"], json!([]));
    assert_eq!(doc["events"], json!([]));
}
