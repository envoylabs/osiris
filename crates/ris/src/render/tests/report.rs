//! `ris report`'s tally of a phase: the items it opened with, planned,
//! merged, and carried over, said while it is open as what would carry
//! over, and once closed as what did.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::DecisionClass;

use super::{report, tally};
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    action_done, add, after, agent, claim, decide, done, loaded, merge, open, raise, raise_action,
    retire_all,
};

/// P-1 with three items planned: I-2 set aside on the substantive D-1,
/// I-1 merged, I-3 left alone.
fn one_merged_of_three() -> Loaded {
    loaded([
        open("four steps"),
        add("first", Tag::Open),
        add("needs a judgement", Tag::Open),
        add("left for later", Tag::Open),
        claim(2, "heron"),
        raise(
            agent("heron"),
            Some(2),
            DecisionClass::Substantive,
            "which way?",
            &["a", "b"],
        ),
        claim(1, "heron"),
        done(1, "heron"),
        merge(1),
    ])
}

/// The tally in `ris report --json`, as (planned, merged, carried over).
fn counted(l: &Loaded) -> (u64, u64, u64) {
    let t = &report(l, Styling::PLAIN).json["tally"];
    (
        t["planned"].as_u64().unwrap(),
        t["merged"].as_u64().unwrap(),
        t["carried_over"].as_u64().unwrap(),
    )
}

/// While the phase is open the report counts what would carry over;
/// closed with a decision still queued, it says what did, the same
/// counts.
#[test]
fn the_report_counts_what_carries_over_while_open_and_what_did_once_closed() {
    let l = one_merged_of_three();
    let text = report(&l, Styling::PLAIN).text;
    assert!(
        text.contains("P-1: opened with 0, 3 planned, 1 merged, 2 carry over if closed now"),
        "{text}"
    );
    assert_eq!(counted(&l), (3, 1, 2));

    let l = after(l, [Command::PhaseClose]);
    let text = report(&l, Styling::PLAIN).text;
    assert!(
        text.contains("P-1: opened with 0, 3 planned, 1 merged, 2 carried over"),
        "{text}"
    );
    assert_eq!(counted(&l), (3, 1, 2));
}

/// In the next phase an item brought in counts as planned where it was
/// added, and its merge where it merged, not in the phase that planned
/// it.
#[test]
fn a_brought_in_item_is_planned_where_it_was_added_and_merged_where_it_merged() {
    let l = after(
        one_merged_of_three(),
        [
            Command::PhaseClose,
            open("the next phase"),
            add("fourth", Tag::Open),
            decide(1, 0, ""),
            Command::BringIn {
                item: ItemId(2),
                actor: Actor::Person,
            },
            claim(2, "heron"),
            done(2, "heron"),
            merge(2),
        ],
    );
    // Planned: I-4. Merged: I-2. Open: I-3 and I-4.
    assert_eq!(counted(&l), (1, 1, 2));
    let first = tally(&l, PhaseId(1));
    assert_eq!((first.planned, first.merged), (3, 1));
}

/// The report lists each item merged, and counts the finished items an
/// auditor reviewed among those done or merged.
#[test]
fn the_report_lists_the_merged_items_and_counts_those_audited() {
    let audit = |item: u32| Command::Audit {
        item: ItemId(item),
        by: crate::written::seat("wren"),
    };
    let l = after(
        one_merged_of_three(),
        [claim(3, "heron"), done(3, "heron"), merge(3), audit(1)],
    );
    let text = report(&l, Styling::PLAIN).text;
    for item in ["I-1", "I-3"] {
        assert!(text.contains(&format!("{item}   merged")), "{text}");
    }
    assert!(text.contains("audited: 1 of 2 done or merged"), "{text}");
    let l = after(l, [audit(3)]);
    assert!(
        report(&l, Styling::PLAIN)
            .text
            .contains("audited: 2 of 2 done or merged"),
        "{}",
        report(&l, Styling::PLAIN).text
    );
}

/// `ris item phase` as the person.
fn retag(item: u32, phase: Option<u32>) -> Command {
    Command::Tag {
        item: ItemId(item),
        phase: phase.map(PhaseId),
        actor: Actor::Person,
    }
}

/// The tally counts what the phase opened with beside what was planned
/// in it, and keeps the count when a tag later moves, a retag straight
/// after the open among them: the open moves every tagged item or none,
/// so a retag of one is the person's own.
#[test]
fn the_tally_keeps_what_the_phase_opened_with_when_a_tag_moves() {
    let opened = || {
        loaded([
            add("one", Tag::Phase(PhaseId(1))),
            add("two", Tag::Phase(PhaseId(1))),
            open("first"),
        ])
    };
    let with = |l: &Loaded| {
        report(l, Styling::PLAIN).json["tally"]["opened_with"]
            .as_u64()
            .unwrap()
    };
    assert_eq!((with(&opened()), counted(&opened()).0), (2, 0));

    let retagged = after(opened(), [retag(1, Some(2))]);
    assert_eq!(retagged.state.items[&ItemId(1)].phase, Some(PhaseId(2)));
    assert_eq!(with(&retagged), 2);

    let l = after(
        opened(),
        [add("found in flight", Tag::Open), retag(2, None)],
    );
    assert_eq!((with(&l), counted(&l).0), (2, 1));
    let text = report(&l, Styling::PLAIN).text;
    assert!(
        text.contains("P-1: opened with 2, 1 planned, 0 merged,"),
        "{text}"
    );
}

/// A phase opened with `--move-on` did not open with the tags it moved
/// on.
#[test]
fn what_the_open_moved_on_the_phase_did_not_open_with() {
    let l = loaded([
        add("one", Tag::Phase(PhaseId(1))),
        Command::PhaseOpen {
            goal: crate::written::text("first"),
            move_on: true,
            branch: None,
        },
    ]);
    assert_eq!(l.state.items[&ItemId(1)].phase, Some(PhaseId(2)));
    assert_eq!(report(&l, Styling::PLAIN).json["tally"]["opened_with"], 0);
}

/// Retired items are counted in one line, listed nowhere, and not
/// carried over, while the phase is open, and in the next phase too.
/// With none retired there is no line.
#[test]
fn the_report_counts_retired_items_and_lists_none_of_them() {
    let l = loaded([
        open("first"),
        add("done never merged", Tag::Open),
        add("set aside", Tag::Open),
        add("never started", Tag::Open),
        add("still wanted", Tag::Open),
        claim(1, "heron"),
        done(1, "heron"),
        claim(2, "heron"),
        raise(
            agent("heron"),
            Some(2),
            DecisionClass::Substantive,
            "which way",
            &["a", "b"],
        ),
    ]);
    let before = report(&l, Styling::PLAIN);
    assert_eq!(before.json["retired"], 0);
    assert!(!before.text.contains("retired:"), "{}", before.text);

    let l = after(l, [retire_all(&[1, 2, 3], "not needed")]);
    let out = report(&l, Styling::PLAIN);
    assert!(
        out.text
            .contains("\nretired: 3 items, out of the work for good\n"),
        "{}",
        out.text
    );
    for goal in ["done never merged", "set aside", "never started"] {
        assert!(!out.text.contains(goal), "{goal} is listed: {}", out.text);
    }
    assert_eq!(out.json["retired"], 3);
    assert_eq!(counted(&l).2, 1, "only I-4 carries over");
    let ids: Vec<&str> = out.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["I-4"]);

    let next = after(l, [Command::PhaseClose, open("second")]);
    assert_eq!(counted(&next).2, 1, "only I-4 is carried over");
}

/// An item that a person action informs, merged before the action was
/// done, is named as merged ahead of the person, and stays named once
/// the action is done.
#[test]
fn an_item_merged_before_the_action_it_waited_to_hear_from_stays_flagged() {
    let l = loaded([
        open("actions"),
        add("the runner", Tag::Open),
        add("go", Tag::Open),
        raise_action("add a builder seat", "ris status lists it", &[1], &[2]),
        claim(2, "heron"),
        done(2, "heron"),
        merge(2),
    ]);
    let ahead = serde_json::json!([{ "item": "I-2", "action": "A-1" }]);
    let out = report(&l, Styling::PLAIN);
    assert!(
        out.text
            .contains("  I-2 merged before A-1 was done: add a builder seat\n"),
        "{}",
        out.text
    );
    assert_eq!(out.json["merged_ahead"], ahead);
    let l = after(l, [action_done(1, "rook added")]);
    assert_eq!(report(&l, Styling::PLAIN).json["merged_ahead"], ahead);
}
