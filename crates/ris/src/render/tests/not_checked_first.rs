//! What `ris metrics P-n` gives of work spent on something not checked
//! first, on logs written through the core.

use ris_core::command::{Command, Tag};
use ris_core::ids::PhaseId;
use ris_core::primitives::{DecisionClass, RetireKind};
use ris_core::standard::ReaderPoint;

use crate::project::Loaded;
use crate::render::metrics::phase;
use crate::written::{
    add, after, agent, cited_change_shown, claim, decide, done, explain, loaded, open, pass_on,
    raise, read, release, retire, retire_as, retire_request_as,
};

/// A substantive decision finch raises about no item.
fn asks() -> Command {
    raise(
        agent("finch"),
        None,
        DecisionClass::Substantive,
        "Does the merge go on, or wait for the person?",
        &["It goes on", "It waits"],
    )
}

/// An open phase with `items` items in it, numbered from 1.
fn phase_of(items: usize) -> Loaded {
    after(
        loaded([open("count what was not checked first")]),
        (0..items).map(|_| add("An item.", Tag::Open)),
    )
}

/// The `not_checked_first` record of P-1 in `l`, and the lines the text
/// gives for it.
fn counted(l: &Loaded) -> (serde_json::Value, Vec<String>) {
    let m = phase(l, PhaseId(1));
    let lines: Vec<String> = m
        .text
        .lines()
        .skip_while(|line| *line != "not checked first")
        .take(9)
        .map(str::to_owned)
        .collect();
    (m.json["not_checked_first"].clone(), lines)
}

#[test]
fn a_phase_counts_its_retired_items_by_the_kind_each_retire_records() {
    let l = after(
        phase_of(5),
        [
            retire_as(1, RetireKind::Built, "I-9 merged it"),
            retire_as(2, RetireKind::Duplicate, "I-9 asks the same"),
            retire_as(3, RetireKind::Unwanted, "the view is gone"),
            // No kind given, and no request that gives one.
            retire(4, "merged work already built it"),
            // No kind given: the kind of the seat's request is recorded.
            retire_request_as(5, "finch", RetireKind::Built, "I-9 merged it"),
            retire(5, "as finch says"),
        ],
    );
    let (json, lines) = counted(&l);
    // The fourth retire's reason says what the first's kind does, and is
    // not read: its kind is not recorded.
    assert_eq!(
        json["retired"],
        serde_json::json!({
            "built": 2,
            "duplicate": 1,
            "unwanted": 1,
            "kind_not_recorded": 1,
        })
    );
    assert_eq!(
        lines,
        [
            "not checked first",
            "  claims ended with no commit: 0",
            "  claims shown cited change: 0",
            "  decisions failed facts checked: 0",
            "  retired",
            "    built: 2",
            "    duplicate: 1",
            "    kind not recorded: 1",
            "    unwanted: 1",
        ]
    );
}

#[test]
fn a_claim_released_or_retired_with_no_commit_is_counted_and_a_finished_one_is_not() {
    let l = after(
        phase_of(4),
        [
            // Released with nothing handed over, twice: two claims.
            claim(1, "finch"),
            release(1, "finch"),
            claim(1, "finch"),
            release(1, "finch"),
            // Retired while claimed.
            claim(2, "finch"),
            retire_as(2, RetireKind::Built, "I-9 merged it"),
            // Finished: no count.
            claim(3, "finch"),
            done(3, "finch"),
            // Still held: no count.
            claim(4, "finch"),
        ],
    );
    let (json, _) = counted(&l);
    assert_eq!(json["claims_ended_with_no_commit"], 3);
    // Passed on by ris from a seat stopped on a usage limit, which is no
    // choice of the seat's: no count, though the item is ready again by
    // someone, as it is after a release.
    let passed = after(phase_of(1), [claim(1, "finch"), pass_on(1, "finch")]);
    let (json, _) = counted(&passed);
    assert_eq!(json["claims_ended_with_no_commit"], 0);
    // The claim after it, released, is counted by itself.
    let (json, _) = counted(&after(passed, [claim(1, "rook"), release(1, "rook")]));
    assert_eq!(json["claims_ended_with_no_commit"], 1);
    // A retire of an item nobody claimed ends no claim.
    let (json, _) = counted(&after(phase_of(1), [retire(1, "not wanted")]));
    assert_eq!(json["claims_ended_with_no_commit"], 0);
}

#[test]
fn a_claim_a_decision_set_aside_is_not_counted_though_the_item_is_retired_later() {
    let l = after(
        phase_of(1),
        [
            claim(1, "finch"),
            raise(
                agent("finch"),
                Some(1),
                DecisionClass::Substantive,
                "Is the item still wanted?",
                &["It is", "It is not"],
            ),
            explain(1, agent("finch")),
            decide(1, 1, "the view is gone"),
            retire_as(1, RetireKind::Unwanted, "D-1 says it is not wanted"),
        ],
    );
    let (json, _) = counted(&l);
    assert_eq!(json["claims_ended_with_no_commit"], 0);
}

#[test]
fn a_claim_its_seat_asked_to_retire_is_counted_once_the_item_is_retired() {
    let l = after(
        phase_of(1),
        [
            claim(1, "finch"),
            retire_request_as(1, "finch", RetireKind::Built, "I-9 merged it"),
            retire(1, "as finch says"),
        ],
    );
    let (json, _) = counted(&l);
    assert_eq!(json["claims_ended_with_no_commit"], 1);
}

#[test]
fn a_decision_is_counted_where_its_first_reading_failed_the_point_on_checked_facts() {
    let l = after(
        phase_of(0),
        [
            // D-1: its first reading fails the point, and its second too.
            asks(),
            explain(1, agent("finch")),
            read(1, "wren", &[ReaderPoint::FactsChecked]),
            explain(1, agent("finch")),
            read(1, "wren", &[ReaderPoint::FactsChecked]),
            // D-2: its first reading fails another point.
            asks(),
            explain(2, agent("finch")),
            read(2, "wren", &[ReaderPoint::AnsweredAlone]),
            // D-3: its first reading passes, and a later one fails the
            // point.
            asks(),
            explain(3, agent("finch")),
            read(3, "wren", &[]),
            explain(3, agent("finch")),
            read(3, "wren", &[ReaderPoint::FactsChecked]),
        ],
    );
    let (json, _) = counted(&l);
    assert_eq!(json["decisions_failed_facts_checked"], 1);
}

#[test]
fn a_claim_whose_brief_showed_changed_cited_code_is_counted() {
    let l = after(
        phase_of(2),
        [
            claim(1, "finch"),
            cited_change_shown(1, "finch"),
            claim(2, "finch"),
        ],
    );
    let (json, _) = counted(&l);
    assert_eq!(json["claims_shown_cited_change"], 1);
}
