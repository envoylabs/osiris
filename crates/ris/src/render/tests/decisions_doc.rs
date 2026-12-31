//! The Decisions view's document, built from a log the test writes:
//! every decision taken, the newest first, each as `ris eli5 --json`
//! gives it and when it was taken; the open ones under the waiting
//! list, each with the commands that answer it; and the whole fits
//! `page.decisions` of the committed schema with every object closed.

use ris_core::command::{Choice, Command, Tag};
use ris_core::ids::{Actor, DecisionId};
use ris_core::primitives::DecisionClass;
use serde_json::{Value, json};

use super::{decisions, eli5};
use crate::page_schema::validate_page;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, after_removed, agent, claim, decide, loaded, open, raise, retire_request, text,
};

/// The document of `l` as the library builds it, built at the time 7,
/// held to the schema.
fn document(l: &Loaded) -> Value {
    let doc = serde_json::to_value(decisions(l, 7)).unwrap();
    validate_page("decisions", &doc);
    doc
}

/// A mechanical decision raised, and so taken, by the person.
fn mechanical(question: &str) -> Command {
    raise(
        Actor::Person,
        None,
        DecisionClass::Mechanical,
        question,
        &["one", "two"],
    )
}

/// A substantive decision raised by `by`, about I-<about> where one is
/// given.
fn substantive(by: Actor, about: Option<u32>, question: &str, options: &[&str]) -> Command {
    raise(by, about, DecisionClass::Substantive, question, options)
}

/// An open request to retire an item is in the document apart from the
/// decisions, with the line that heads it and the commands that answer
/// it, and is not counted among the decisions waiting.
#[test]
fn the_document_holds_each_retire_request_apart_from_the_decisions() {
    let none = document(&loaded([open("retire"), add("fix the scan", Tag::Open)]));
    assert_eq!(none["retire_requests"], json!([]));
    assert_eq!(none["retire_line"], "");
    let asked = document(&loaded([
        open("retire"),
        add("fix the scan", Tag::Open),
        retire_request(1, "heron", "852664e already fixed it"),
    ]));
    assert_eq!(
        asked["retire_requests"],
        json!([{
            "item": "I-1",
            "seat": "heron",
            "reason": "852664e already fixed it",
            "said": "heron asks to retire I-1: 852664e already fixed it",
        }])
    );
    assert_eq!(
        asked["retire_line"],
        "1 retire request(s) wait on you, apart from the decisions"
    );
    assert_eq!(
        asked["retire_answers"],
        crate::render::retire::answers_to_any()
    );
    assert_eq!(asked["waiting"], json!([]));
    assert!(
        asked["line"]
            .as_str()
            .unwrap()
            .starts_with("no decisions waiting to be taken"),
        "{}",
        asked["line"]
    );
}

#[test]
fn the_document_holds_every_decision_taken_with_its_case() {
    let heron = || agent("heron");
    let before = loaded([
        open("the work now"),
        add("The work.", Tag::Open),
        claim(1, "heron"),
        // D-1: mechanical, taken as it is raised.
        raise(
            heron(),
            Some(1),
            DecisionClass::Mechanical,
            "Which name?",
            &["short", "long"],
        ),
        // D-2: substantive, with a case attached, then taken by the
        // person.
        substantive(heron(), Some(1), "Which store?", &["files", "a database"]),
        Command::Explain {
            decision: DecisionId(2),
            by: heron(),
            summary: text("Where the work is kept today."),
            pros: vec![(0, text("simple"))],
            cons: vec![(1, text("a dependency"))],
            why: text("Simple is enough."),
            facts: ris_core::fact::Facts::NoneBecause(text("it asks a preference")),
        },
        // D-3: answered outside its options.
        substantive(Actor::Person, None, "Which colour?", &["red", "blue"]),
        decide(2, 1, "It will grow."),
        Command::Decide {
            decision: DecisionId(3),
            by: Actor::Person,
            chosen: Choice::Other(text("green")),
            rationale: text("Neither fits."),
        },
    ]);
    // D-4: taken, its text removed from the log; D-5: still open, which
    // is not among those taken.
    let l = after(
        after_removed(before, mechanical("A question now removed.")),
        [substantive(Actor::Person, None, "Not yet?", &["yes", "no"])],
    );

    let doc = document(&l);
    assert_eq!(
        doc["line"],
        "1 decision(s) waiting to be taken, the oldest first; \
         4 decision(s) taken, the newest first: 2 substantive, 2 mechanical; \
         1 taken decision(s) wait for a follow-up (`ris decision follow-ups`)"
    );
    assert_eq!(doc["follow_ups"], l.state.follow_ups().len());
    assert_eq!(doc["built_at"], 7);
    assert_eq!(doc["look_error"], Value::Null);
    let taken = doc["decisions"].as_array().unwrap();
    let ids: Vec<&str> = taken
        .iter()
        .map(|t| t["decision"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["D-4", "D-3", "D-2", "D-1"]);

    // Each is what `ris eli5` gives of it, and says when it was taken.
    for (t, n) in taken.iter().zip([4, 3, 2, 1]) {
        let case = eli5(&l, &l.state.decisions[&DecisionId(n)], Styling::PLAIN).json;
        assert_eq!(t["decision"], case["decision"], "D-{n}");
        assert_eq!(t["explanation"], case["explanation"], "D-{n}");
        assert!(t["taken_at"].as_u64() > Some(0), "D-{n}");
    }
    let by_id = |id: &str| taken.iter().find(|t| t["decision"]["id"] == id).unwrap();
    assert_eq!(
        by_id("D-2")["explanation"]["summary"],
        "Where the work is kept today."
    );
    assert_eq!(by_id("D-2")["decision"]["chosen"], 1);
    assert_eq!(by_id("D-3")["decision"]["other"], "green");
    assert_eq!(by_id("D-1")["explanation"], Value::Null);
    let removed = &by_id("D-4")["decision"];
    assert_eq!(removed["question"], "[text removed]");
    assert_eq!(
        removed["options"],
        json!(["[text removed]", "[text removed]"])
    );
    assert_eq!(removed["rationale"], "[text removed]");
}

/// Each decision carries the phase open when it was taken, and none
/// when none was; the document lists every phase the log has, the
/// newest first, one in which nothing was decided as well.
#[test]
fn each_decision_carries_the_phase_open_when_it_was_taken() {
    let l = loaded([
        mechanical("Before any phase?"),
        open("the first work"),
        mechanical("In the first?"),
        Command::PhaseClose,
        mechanical("Between the two?"),
        open("the second work"),
        mechanical("In the second?"),
        Command::PhaseClose,
        open("the third work"),
    ]);

    let doc = document(&l);
    let phases: Vec<(&Value, &Value)> = doc["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (&t["decision"]["id"], &t["phase"]))
        .collect();
    assert_eq!(
        phases,
        [
            (&json!("D-4"), &json!("P-2")),
            (&json!("D-3"), &Value::Null),
            (&json!("D-2"), &json!("P-1")),
            (&json!("D-1"), &Value::Null),
        ]
    );
    let heads: Vec<(&Value, &Value, &Value)> = doc["phases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (&p["id"], &p["goal"], &p["state"]))
        .collect();
    assert_eq!(
        heads,
        [
            (&json!("P-3"), &json!("the third work"), &json!("open")),
            (&json!("P-2"), &json!("the second work"), &json!("closed")),
            (&json!("P-1"), &json!("the first work"), &json!("closed")),
        ]
    );
}

#[test]
fn with_nothing_taken_the_document_says_so() {
    let l = loaded([substantive(
        Actor::Person,
        None,
        "Open still?",
        &["yes", "no"],
    )]);
    let doc = document(&l);
    assert_eq!(
        doc["line"],
        "1 decision(s) waiting to be taken, the oldest first; no decisions taken yet"
    );
    assert_eq!(doc["decisions"], json!([]));
}

/// The ids of the decisions under `list` of `doc`, in its order.
fn ids<'a>(doc: &'a Value, list: &str) -> Vec<&'a str> {
    doc[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["decision"]["id"].as_str().unwrap())
        .collect()
}

/// The waiting list is the person's queue, the oldest first: each open
/// substantive decision as `ris eli5 --json` gives it, with when it was
/// raised, the phase open then and the commands that answer it. One
/// sent back is not waiting on the person, and is not in it.
#[test]
fn the_document_holds_each_open_decision_under_the_waiting_list() {
    let heron = || agent("heron");
    let l = loaded([
        // D-1: raised with no phase open, and left open.
        substantive(Actor::Person, None, "Before the work?", &["yes", "no"]),
        open("the work now"),
        add("The work.", Tag::Open),
        claim(1, "heron"),
        // D-2: open, with a case attached.
        substantive(heron(), Some(1), "Which store?", &["files", "a database"]),
        Command::Explain {
            decision: DecisionId(2),
            by: heron(),
            summary: text("Where the work is kept today."),
            pros: vec![(0, text("simple"))],
            cons: vec![(1, text("a dependency"))],
            why: text("Simple is enough."),
            facts: ris_core::fact::Facts::NoneBecause(text("it asks a preference")),
        },
        // D-3: taken; D-4: sent back to its raiser.
        mechanical("Which name?"),
        substantive(heron(), None, "Which way?", &["this", "that"]),
        Command::SendBack {
            decision: DecisionId(4),
            by: Actor::Person,
            why: text("Which way of what?"),
        },
    ]);

    let doc = document(&l);
    assert_eq!(
        doc["line"],
        "2 decision(s) waiting to be taken, the oldest first; \
         1 decision(s) taken, the newest first: 0 substantive, 1 mechanical"
    );
    assert_eq!(ids(&doc, "waiting"), ["D-1", "D-2"]);
    assert_eq!(ids(&doc, "decisions"), ["D-3"]);
    assert_eq!(ids(&doc, "sent_back"), ["D-4"]);

    let waiting = doc["waiting"].as_array().unwrap();
    for (w, n) in waiting.iter().zip([1, 2]) {
        let case = eli5(&l, &l.state.decisions[&DecisionId(n)], Styling::PLAIN).json;
        assert_eq!(w["decision"], case["decision"], "D-{n}");
        assert_eq!(w["explanation"], case["explanation"], "D-{n}");
        assert_eq!(w["decision"]["state"], "open", "D-{n}");
        assert!(w["raised_at"].as_u64() > Some(0), "D-{n}");
    }
    assert_eq!(waiting[0]["phase"], Value::Null);
    assert_eq!(waiting[0]["explanation"], Value::Null);
    assert_eq!(waiting[1]["phase"], "P-1");
    assert_eq!(
        waiting[1]["explanation"]["summary"],
        "Where the work is kept today."
    );
    assert_eq!(waiting[1]["decision"]["recommended"], 0);
    assert_eq!(
        waiting[1]["answers"],
        json!([
            "ris decide D-2 --choose <option number> --reason \"...\"",
            "ris decide D-2 --other \"your own answer\" --reason \"...\""
        ])
    );
    // The commands are the ones `ris eli5` prints for it.
    let printed = eli5(&l, &l.state.decisions[&DecisionId(2)], Styling::PLAIN).text;
    for command in waiting[1]["answers"].as_array().unwrap() {
        assert!(printed.contains(command.as_str().unwrap()), "{printed}");
    }
}

/// A decision taken leaves the waiting list for the taken one.
#[test]
fn a_decision_moves_from_the_waiting_list_to_the_taken_one_when_it_is_taken() {
    let before = loaded([
        substantive(Actor::Person, None, "Which colour?", &["red", "blue"]),
        substantive(Actor::Person, None, "Which size?", &["small", "large"]),
    ]);
    let doc = document(&before);
    assert_eq!(ids(&doc, "waiting"), ["D-1", "D-2"]);
    assert_eq!(ids(&doc, "decisions"), [] as [&str; 0]);

    let doc = document(&after(before, [decide(1, 1, "Blue is calmer.")]));
    assert_eq!(ids(&doc, "waiting"), ["D-2"]);
    assert_eq!(ids(&doc, "decisions"), ["D-1"]);
    assert_eq!(doc["decisions"][0]["decision"]["chosen"], 1);
}

/// The document counts the taken decisions that wait for a follow-up,
/// as `ris decision follow-ups` lists them, and its line says how many
/// where any do; with none, it says nothing of them.
#[test]
fn the_document_counts_the_decisions_waiting_for_a_follow_up() {
    let before = loaded([
        substantive(Actor::Person, None, "Which colour?", &["red", "blue"]),
        substantive(Actor::Person, None, "Which size?", &["small", "large"]),
    ]);
    let doc = document(&before);
    assert_eq!(doc["follow_ups"], 0);
    assert!(
        !doc["line"].as_str().unwrap().contains("follow-up"),
        "{}",
        doc["line"]
    );

    let l = after(before, [decide(1, 1, "Blue is calmer.")]);
    assert_eq!(l.state.follow_ups().len(), 1);
    let doc = document(&l);
    assert_eq!(doc["follow_ups"], 1);
    assert_eq!(
        doc["line"],
        "1 decision(s) waiting to be taken, the oldest first; \
         1 decision(s) taken, the newest first: 1 substantive, 0 mechanical; \
         1 taken decision(s) wait for a follow-up (`ris decision follow-ups`)"
    );
}
