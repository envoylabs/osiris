//! `ris report`'s tally of a phase: the items it opened with, planned,
//! merged, and carried over, said while it is open as what would carry
//! over, and once closed as what did.

use crate::written::{before_retirement, linked_action, retag, set_aside};
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId, PhaseId};

use super::{report, tally};
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    action_done, add, after, claim, decide, done, loaded, merge, open, retire_all,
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
        set_aside(2, "which way?"),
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
        text.contains(
            "P-1: opened with 0, 3 planned, 3 of them added to it, 1 merged, \
             2 of its own still in the work, 2 carry over if closed now, \
             the backlog included\n"
        ),
        "{text}"
    );
    // The tally is the second line, under the phase's own.
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .starts_with("P-1: opened with 0,")
    );
    assert_eq!(counted(&l), (3, 1, 2));

    let l = after(l, [Command::PhaseClose]);
    let text = report(&l, Styling::PLAIN).text;
    assert!(
        text.contains(
            "P-1: opened with 0, 3 planned, 3 of them added to it, 1 merged, \
             2 of its own still in the work, 2 carried over, the backlog included\n"
        ),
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

/// P-1 opened with I-1, and while it was open I-2 was added to it, I-3
/// for the next phase and I-4 to the backlog; I-1 merged.
fn added_three_ways() -> Loaded {
    loaded([
        add("opened with", Tag::Phase(PhaseId(1))),
        open("first"),
        add("found in flight", Tag::Open),
        add("for later", Tag::Phase(PhaseId(2))),
        add("some day", Tag::None),
        claim(1, "heron"),
        done(1, "heron"),
        merge(1),
    ])
}

/// Of the items added while a phase was open, the tally counts apart
/// those added to the phase itself: one added for a later phase or to
/// the backlog is planned and not added to it. What is still in the
/// work is what is tagged for the phase and not settled.
#[test]
fn the_tally_counts_apart_the_items_added_to_the_phase_itself() {
    let l = added_three_ways();
    let t = tally(&l, PhaseId(1));
    assert_eq!(
        (
            t.opened_with,
            t.planned,
            t.added_to_phase,
            t.merged,
            t.in_the_work
        ),
        (1, 3, 1, 1, 1)
    );
    assert_eq!(super::added_to(&l, PhaseId(1)), [ItemId(2)]);
    let json = &report(&l, Styling::PLAIN).json["tally"];
    assert_eq!(
        (&json["added_to_phase"], &json["in_the_work"]),
        (&1.into(), &1.into())
    );

    // An item added to the phase and moved out of it by the person
    // afterwards was still added to it; it is no longer in its work.
    let moved = after(added_three_ways(), [retag(2, None)]);
    let t = tally(&moved, PhaseId(1));
    assert_eq!((t.added_to_phase, t.in_the_work), (1, 0));
}

/// The line says what each of its two last counts covers, since they
/// differ: the phase's own item I-2 is still in its work, while what
/// would carry over also holds I-3, tagged for the next phase, and I-4,
/// in the backlog.
#[test]
fn the_tally_line_says_what_each_unsettled_count_covers() {
    let text = report(&added_three_ways(), Styling::PLAIN).text;
    assert!(
        text.contains(
            "P-1: opened with 1, 3 planned, 1 of them added to it, 1 merged, \
             1 of its own still in the work, 3 carry over if closed now, \
             the backlog included\n"
        ),
        "{text}"
    );
}

/// A closed phase keeps its counts: what was still in its work is what
/// its close found, though the close cleared those tags, and the next
/// phase counts its own.
#[test]
fn a_closed_phase_keeps_what_its_close_found_in_the_work() {
    let l = after(
        added_three_ways(),
        [Command::PhaseClose, open("second"), add("new", Tag::Open)],
    );
    assert_eq!(l.state.items[&ItemId(2)].phase, None);
    let first = tally(&l, PhaseId(1));
    assert_eq!(
        (first.opened_with, first.added_to_phase, first.in_the_work),
        (1, 1, 1)
    );
    let second = tally(&l, PhaseId(2));
    assert_eq!(
        (
            second.opened_with,
            second.planned,
            second.added_to_phase,
            second.in_the_work
        ),
        (1, 1, 1, 2)
    );
    assert_eq!(tally(&l, PhaseId(3)), super::Tally::default());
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
        text.contains("P-1: opened with 2, 1 planned, 1 of them added to it, 0 merged,"),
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
    let l = loaded(before_retirement());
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
/// done, is listed as merged ahead of the person, and stays listed once
/// the action is done.
#[test]
fn an_item_merged_before_the_action_it_waited_to_hear_from_stays_flagged() {
    let l = after(
        loaded(linked_action()),
        [claim(2, "heron"), done(2, "heron"), merge(2)],
    );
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
