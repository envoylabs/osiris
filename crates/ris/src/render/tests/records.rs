//! The record the window's page shows for a word clicked, from a log the
//! test writes: each id the log holds, of every kind, is answered with
//! the text and the data `ris show` gives for it, as the person reads
//! it; the start of an evidence id with what `ris show E-<hash>` gives,
//! by the rule `ris show` cites evidence by; a word that refers to
//! nothing with no record; and each answer fits `page.record` of the committed
//! schema with every object closed.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, CheckId, EvidenceId, Hash, ItemId};
use ris_core::primitives::DecisionClass;
use serde_json::{Value, json};

use super::record;
use crate::page_schema::validate_page;
use crate::project::Loaded;
use crate::render::{show, show_evidence};
use crate::style::Styling;
use crate::written::{add, agent, claim, loaded, open, raise, raise_action, send};

/// A log with one record of each kind `ris show` takes from the log: the
/// phase P-1, its item I-1 and the backlog's I-2, a decision about I-1,
/// an action that blocks I-1 and a message about it, and a failed run of
/// a check on I-1.
fn log() -> Loaded {
    loaded([
        open("the work"),
        add("Build the thing.", Tag::Open),
        add("Later.", Tag::None),
        claim(1, "finch"),
        Command::CheckRan {
            item: ItemId(1),
            check: CheckId("build".into()),
            passed: false,
            evidence: EvidenceId(Hash::ZERO),
        },
        raise(
            agent("finch"),
            Some(1),
            DecisionClass::Mechanical,
            "Which way?",
            &["this", "that"],
        ),
        raise_action("grant access", "the seat can read it", &[1], &[]),
        send(agent("finch"), "wren", Some(1), "over to you"),
    ])
}

/// Evidence whose hash begins with the byte `first` and is otherwise
/// zero.
fn evidence(first: u8) -> EvidenceId {
    let bytes: [u8; 32] = std::array::from_fn(|i| if i == 0 { first } else { 0 });
    EvidenceId(Hash(bytes))
}

/// The answer for `asked` in `l` with `evidence`, as the person reads
/// it, held to the schema.
fn answer(l: &Loaded, evidence: &[(EvidenceId, Vec<u8>)], asked: &str) -> Value {
    let a = serde_json::to_value(record(l, &Actor::Person, evidence, asked)).unwrap();
    validate_page("record", &a);
    a
}

#[test]
fn each_record_is_what_ris_show_gives_the_person() {
    let l = log();
    for id in ["P-1", "I-1", "I-2", "D-1", "A-1", "M-1"] {
        let shown = show(&l, id, &Actor::Person, Styling::PLAIN).unwrap();
        let a = answer(&l, &[], id);
        assert_eq!(a["asked"], id);
        assert_eq!(a["record"]["id"], id);
        assert_eq!(a["record"]["text"], shown.text, "{id}");
        assert_eq!(a["record"]["data"], shown.json, "{id}");
    }
}

/// A word with the form of an id that refers to nothing the log holds
/// has no record, and its answer says what was asked.
#[test]
fn a_word_that_names_no_record_has_none() {
    let l = log();
    for asked in ["I-9", "D-7", "X-1", "E-00000000"] {
        assert_eq!(
            answer(&l, &[], asked),
            json!({"asked": asked, "record": null}),
            "{asked}"
        );
    }
}

#[test]
fn the_records_are_shown_as_the_person_reads_them() {
    // `ris show I-1` lists the messages about the item its reader did not
    // send: the person reads finch's.
    let l = log();
    let a = answer(&l, &[], "I-1");
    let text = a["record"]["text"].as_str().unwrap();
    assert!(text.contains("over to you"), "{text}");
    let as_finch = show(&l, "I-1", &agent("finch"), Styling::PLAIN).unwrap();
    assert!(!as_finch.text.contains("over to you"), "{}", as_finch.text);
}

/// Evidence is cited as `ris show` cites it: by its whole id, or by a
/// start of it of eight hex digits or more, in either case and with or
/// without the dash, that only one piece held has; and is answered by
/// its whole id with what `ris show` gives for it.
#[test]
fn evidence_is_named_by_the_start_of_its_id_as_ris_show_names_it() {
    let l = log();
    let id = evidence(0xab);
    let bytes = b"error: it failed\n".to_vec();
    let held = [(id, bytes.clone()), (evidence(0xcd), b"other\n".to_vec())];
    let shown = show_evidence(id, &bytes);
    let whole = id.to_string();
    let hex = id.0.to_hex();
    for asked in [
        whole.clone(),
        format!("E-{}", &hex[..8]),
        format!("E-{}", hex[..10].to_ascii_uppercase()),
        format!("e{}", &hex[..12]),
    ] {
        let a = answer(&l, &held, &asked);
        assert_eq!(a["asked"], json!(asked));
        assert_eq!(a["record"]["id"], json!(whole), "{asked}");
        assert_eq!(a["record"]["text"], shown.text, "{asked}");
        assert_eq!(a["record"]["text"], "error: it failed");
        assert_eq!(a["record"]["data"], shown.json, "{asked}");
    }
    // Seven digits refer to nothing, and so does a start two pieces share.
    let short = format!("E-{}", &hex[..7]);
    assert_eq!(answer(&l, &held, &short)["record"], Value::Null);
    let twin = EvidenceId(Hash(std::array::from_fn(|i| match i {
        0 => 0xab,
        31 => 1,
        _ => 0,
    })));
    let shared = [(id, bytes.clone()), (twin, bytes)];
    let both = format!("E-{}", &hex[..8]);
    assert_eq!(answer(&l, &shared, &both)["record"], Value::Null);
}
