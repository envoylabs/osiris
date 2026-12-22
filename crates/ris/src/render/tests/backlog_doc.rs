//! The Backlog view's document, built from a log the test writes: the
//! items with no phase or tagged for a phase not yet open, grouped by
//! that phase and drawn as the summary's tree, with the retired and
//! superseded ones left out; and the whole fits `page.backlog` of the
//! committed schema with every object closed.

use ris_core::command::Tag;
use ris_core::ids::PhaseId;
use serde_json::{Value, json};

use super::backlog;
use crate::page_schema::validate_page;
use crate::project::Loaded;
use crate::written::{add, depending, loaded, open, retire, supersede};

/// The document of `l` as the library builds it, built at the time 7,
/// held to the schema.
fn document(l: &Loaded) -> Value {
    let doc = serde_json::to_value(backlog(l, 7)).unwrap();
    validate_page("backlog", &doc);
    doc
}

/// The ids of the items a document lists, in its order.
fn listed(doc: &Value) -> Vec<&str> {
    doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect()
}

#[test]
fn the_document_lists_the_items_outside_the_open_phase() {
    let none = Tag::None;
    let l = loaded([
        open("the work now"),
        add("In the open phase.", Tag::Open),
        add("First. Then more.", none),
        depending("After I-2.", none, &[2]),
        add("For the phase after next.", Tag::Phase(PhaseId(3))),
        add("For the next phase.", Tag::Phase(PhaseId(2))),
        add("Not to be built.", none),
        retire(6, "not wanted"),
        add("Replaced.", none),
        add("The replacement.", none),
        supersede(7, 8),
    ]);

    let doc = document(&l);
    // Each once, in id order: not the open phase's, the retired or the
    // superseded.
    assert_eq!(listed(&doc), ["I-2", "I-3", "I-4", "I-5", "I-8"]);
    assert_eq!(doc["open"], "P-1");
    assert_eq!(
        doc["line"],
        "5 item(s) outside the open phase, P-1: 2 tagged for a phase not yet open, 3 in no phase"
    );
    assert_eq!(doc["built_at"], 7);
    assert_eq!(doc["look_error"], Value::Null);

    // The later phases in order, then the items with none, I-3 drawn
    // under the item it waits on.
    let line = |id: &str, branch: &str| json!({"id": id, "branch": branch, "above": false});
    assert_eq!(
        doc["groups"],
        json!([
            {"phase": "P-2", "lines": [line("I-5", "")]},
            {"phase": "P-3", "lines": [line("I-4", "")]},
            {"phase": null, "lines": [line("I-2", ""), line("I-3", "└── "), line("I-8", "")]}
        ])
    );

    // What a row shows and what it opens to.
    let item = |id: &str| {
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        item("I-2"),
        json!({
            "id": "I-2", "phase": null, "goal_start": "First.", "goal": "First. Then more.",
            "state": "ready", "waits_on": [], "depends_on": [],
            "bring_in": "ris item bring-in I-2"
        })
    );
    let waiting = item("I-3");
    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["waits_on"], json!(["I-2"]));
    assert_eq!(waiting["depends_on"], json!(["I-2"]));
    assert_eq!(item("I-5")["phase"], "P-2");
}

/// With no phase open, the items tagged for the next phase are listed
/// with the rest, and none can be brought in.
#[test]
fn with_no_phase_open_the_next_phase_s_items_are_listed_and_none_is_brought_in() {
    let l = loaded([
        add("For the first phase.", Tag::Phase(PhaseId(1))),
        add("In no phase.", Tag::Open),
    ]);
    let doc = document(&l);
    assert_eq!(doc["open"], Value::Null);
    assert_eq!(listed(&doc), ["I-1", "I-2"]);
    assert_eq!(
        doc["line"],
        "2 item(s) with no phase open: 1 tagged for a phase not yet open, 1 in no phase"
    );
    assert!(
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["bring_in"].is_null())
    );
    let phases: Vec<&Value> = doc["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["phase"])
        .collect();
    assert_eq!(phases, [&json!("P-1"), &Value::Null]);

    // Nothing outside a phase: no groups, and the line says so.
    let doc = document(&loaded([]));
    assert_eq!(doc["line"], "no items with no phase open");
    assert_eq!(doc["groups"], json!([]));
}
