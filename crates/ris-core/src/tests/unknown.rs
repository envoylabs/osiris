use super::*;
use crate::ids::{Actor, AgentName, CheckId, DecisionId, ItemId, MessageId, PhaseId};
use crate::primitives::DecisionClass;

/// Events of several kinds, as this build writes them: with ids, an
/// enum's value, an actor tagged inside itself, a list, numbers, options
/// both empty and full.
fn written() -> Vec<serde_json::Value> {
    [
        Structure::PhaseOpened { phase: PhaseId(1) },
        Structure::ItemAdded {
            item: ItemId(1),
            phase: Some(PhaseId(1)),
            checks: vec![CheckId("cargo-test".into())],
            depends_on: vec![ItemId(2)],
            reworks: None,
            by: Some(Actor::Agent(AgentName("heron".into()))),
            findings: vec![MessageId(3)],
            further: true,
        },
        Structure::DecisionRaised {
            decision: DecisionId(1),
            class: DecisionClass::Mechanical,
            by: Actor::Agent(AgentName("heron".into())),
            about: Some(ItemId(1)),
            options: 2,
            recommended: 0,
        },
        Structure::RunStopped {
            seat: AgentName("heron".into()),
            status: Some(-1),
            resets_at: None,
            ended_at: Some(5),
            held_back_until: None,
            unreachable: true,
            usage_limit: Some(false),
        },
    ]
    .iter()
    .map(|s| serde_json::to_value(s).unwrap())
    .collect()
}

#[test]
fn every_kind_this_build_writes_is_known_and_no_other() {
    for json in written() {
        let kind = json["event"].as_str().unwrap();
        assert!(known_kind(kind), "{kind}");
    }
    assert!(known_kind("run_stopped"));
    assert!(!known_kind("a_kind_no_build_has"));
    // The tag as stored, not the variant's name in the code.
    assert!(!known_kind("RunStopped"));
    assert!(!known_kind(""));
}

/// What this build writes decodes through the probe as it does through
/// `serde_json`, so the probe finds nothing unknown in it: a probe that
/// read a value otherwise would blame a newer build where there is none.
#[test]
fn an_event_this_build_writes_holds_nothing_unknown() {
    for json in written() {
        assert_eq!(
            Structure::deserialize(Json(&json)).unwrap(),
            serde_json::from_value::<Structure>(json.clone()).unwrap()
        );
        assert_eq!(unknown_in(&json), None, "{json}");
    }
}

#[test]
fn a_kind_no_build_has_is_unknown_as_a_kind() {
    let json = serde_json::json!({"event": "a_kind_no_build_has", "seat": "heron"});
    assert_eq!(
        unknown_in(&json),
        Some(Unknown::Kind("a_kind_no_build_has".into()))
    );
}

#[test]
fn a_field_no_build_has_on_a_known_kind_is_unknown_as_a_field() {
    let stop = serde_json::json!({
        "event": "run_stopped", "seat": "heron", "status": 0, "a_field_no_build_has": 1
    });
    assert_eq!(
        unknown_in(&stop),
        Some(Unknown::Field {
            kind: "run_stopped".into(),
            field: "a_field_no_build_has".into()
        })
    );
    // A field on a type inside the event, here its actor, is the
    // event's too.
    let raised = serde_json::json!({
        "event": "decision_raised", "decision": "D-1", "class": "mechanical",
        "by": {"kind": "agent", "seat": "heron", "a_field_no_build_has": true},
        "options": 2, "recommended": 0
    });
    assert_eq!(
        unknown_in(&raised),
        Some(Unknown::Field {
            kind: "decision_raised".into(),
            field: "a_field_no_build_has".into()
        })
    );
}

#[test]
fn a_value_no_build_has_on_a_known_kind_is_unknown_as_a_value() {
    let raised = serde_json::json!({
        "event": "decision_raised", "decision": "D-1", "class": "a_class_no_build_has",
        "by": {"kind": "agent", "seat": "heron"}, "options": 2, "recommended": 0
    });
    assert_eq!(
        unknown_in(&raised),
        Some(Unknown::Value {
            kind: "decision_raised".into(),
            value: "a_class_no_build_has".into()
        })
    );
}

/// A structure no newer build wrote, since its fault is not a name this
/// build lacks, has nothing unknown in it.
#[test]
fn an_event_that_fails_for_another_cause_holds_nothing_unknown() {
    for json in [
        serde_json::json!({"event": "run_stopped"}),
        serde_json::json!({"event": "run_stopped", "seat": "heron", "status": "zero"}),
        serde_json::json!({"seat": "heron"}),
        serde_json::json!({"event": 7}),
        serde_json::json!("run_stopped"),
    ] {
        assert_eq!(unknown_in(&json), None, "{json}");
    }
}

#[test]
fn what_is_unknown_is_said_with_the_kind_and_the_name() {
    assert_eq!(
        Unknown::Kind("spot_picked".into()).to_string(),
        "of a kind this ris does not know (`spot_picked`)"
    );
    assert_eq!(
        Unknown::Field {
            kind: "item_added".into(),
            field: "by".into()
        }
        .to_string(),
        "of a kind this ris knows (`item_added`), with a field it does not know (`by`)"
    );
    assert_eq!(
        Unknown::Value {
            kind: "decision_raised".into(),
            value: "advisory".into()
        }
        .to_string(),
        "of a kind this ris knows (`decision_raised`), with a value it does not know (`advisory`)"
    );
}
