//! Which evidence the window's records hold: that of each failed run of
//! a check in the open phase, once; what the page follows of them; and
//! what the window answers when the page asks for one, on a log the test
//! writes.

use std::sync::Arc;

use itertools::Itertools;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, CheckId, CommitHash, EvidenceId, Hash, ItemId};
use serde_json::{Value, json};

use super::{evidence_shown, held, lookup, unread};
use crate::after_merge::standing;
use crate::page_schema::validate_page;
use crate::progress::{Followed, Latest};
use crate::render::{progress, show};
use crate::style::Styling;
use crate::written::{add, after, claim, done, loaded, never_run, open, retire};

/// What the page follows of records read at the time 7 from a log with
/// the item I-1 is when they were read, and not the records; a look that
/// failed is carried in it.
#[test]
fn the_page_follows_when_the_records_were_read() {
    let l = Arc::new(loaded([open("the work"), add("Build.", Tag::Open)]));
    let h = held(l, Vec::new(), Actor::Person, 7);
    let followed = serde_json::to_value(&h).unwrap();
    validate_page("records", &followed);
    assert_eq!(
        followed,
        json!({"built_at": 7, "stale_after_seconds": 60, "look_error": null})
    );
    let failed = serde_json::to_value(h.with_look_error(Some("the store is busy".into()))).unwrap();
    assert_eq!(failed["look_error"], "the store is busy");
}

/// The window answers from the records held last: before any are held,
/// with none; once they are, with the record as `ris show` gives it; and
/// what a first read that failed holds has none.
#[test]
fn the_window_answers_from_the_records_it_holds() {
    let latest: Latest<super::Held> = Latest::default();
    let read = |asked| serde_json::from_str::<Value>(&lookup(&latest, asked)).unwrap();
    assert_eq!(read("I-1"), json!({"asked": "I-1", "record": null}));
    latest.set(unread(3));
    assert_eq!(read("I-1"), json!({"asked": "I-1", "record": null}));
    let l = Arc::new(loaded([open("the work"), add("Build.", Tag::Open)]));
    let shown = show(&l, "I-1", &Actor::Person, Styling::PLAIN).unwrap();
    latest.set(held(l, Vec::new(), Actor::Person, 7));
    let a = read("I-1");
    validate_page("record", &a);
    assert_eq!(a["record"]["text"], shown.text);
    assert_eq!(a["record"]["data"], shown.json);
}

/// Evidence told apart by its first byte.
fn evidence(n: u8) -> EvidenceId {
    let bytes: [u8; 32] = std::array::from_fn(|i| if i == 0 { n } else { 0 });
    EvidenceId(Hash(bytes))
}

/// A run of `check` on I-<item>, passed or not, with the evidence `n`.
fn ran(item: u32, check: &str, passed: bool, n: u8) -> Command {
    Command::CheckRan {
        item: ItemId(item),
        check: CheckId(check.into()),
        passed,
        evidence: evidence(n),
    }
}

#[test]
fn the_evidence_of_each_failed_run_in_the_open_phase_once() {
    let l = loaded([
        open("the work"),
        add("Build the thing.", Tag::Open),
        add("And the other.", Tag::Open),
        claim(1, "finch"),
        claim(2, "wren"),
        ran(1, "build", false, 3),
        ran(1, "build", true, 4),
        ran(2, "test", false, 5),
        // The same output again: one piece of evidence.
        ran(1, "test", false, 3),
    ]);
    assert_eq!(evidence_shown(&l, &[]), [evidence(3), evidence(5)]);
}

/// The evidence the window holds is that of the failed runs the Progress
/// view's document lists, and no other: on a log with a failed run on an
/// item since retired, which the view leaves out.
#[test]
fn the_evidence_held_is_that_of_the_failed_runs_the_progress_view_lists() {
    let l = loaded([
        open("the work"),
        add("Build the thing.", Tag::Open),
        add("And the other.", Tag::Open),
        add("Given up.", Tag::Open),
        claim(1, "finch"),
        claim(2, "wren"),
        claim(3, "finch"),
        ran(1, "build", false, 3),
        ran(1, "build", true, 4),
        ran(2, "test", false, 5),
        ran(3, "build", false, 7),
        done(3, "finch"),
        retire(3, "not wanted"),
    ]);
    let reads = never_run(&l, &[]);
    let doc = progress(
        &l,
        &reads.running,
        reads.seats,
        reads.reviewed,
        &[],
        &reads.supervisor,
        0,
    );
    let listed: Vec<EvidenceId> = doc
        .failed_checks
        .iter()
        .map(|f| f.evidence)
        .unique()
        .collect();
    assert_eq!(listed, [evidence(5), evidence(3)]);
    assert_eq!(evidence_shown(&l, &[]), listed);
}

/// A run of `check` after the open phase's merges, on a commit named for
/// the evidence `n`, passed or not.
fn ran_after(check: &str, passed: bool, n: u8) -> Command {
    Command::PhaseCheckRan {
        check: CheckId(check.into()),
        commit: CommitHash(format!("c{n}")),
        passed,
        evidence: evidence(n),
        since: Vec::new(),
    }
}

/// Of the runs after merges, the window holds the evidence of those the
/// views list as failed and no other: the last run of each check the
/// project declares (`crate::after_merge::standing`). So it holds none
/// for a check that failed twice and then passed, nor for a failed run
/// before the last, nor for a check the project no longer declares.
#[test]
fn the_evidence_held_after_merges_is_that_of_the_last_runs_the_views_list() {
    let l = loaded([
        open("the work"),
        add("Build the thing.", Tag::Open),
        claim(1, "finch"),
        ran(1, "build", false, 3),
        ran_after("e2e", false, 8),
        ran_after("e2e", false, 9),
        ran_after("e2e", true, 10),
        ran_after("slow", false, 11),
        ran_after("slow", false, 12),
        ran_after("dropped", false, 13),
    ]);
    let declared = ["e2e".to_owned(), "slow".to_owned()];
    let phase = l.state.open_phase().unwrap().id;
    let listed: Vec<EvidenceId> = standing(&l, phase, &declared, None)
        .into_iter()
        .filter_map(|s| s.last_run)
        .filter(|r| !r.passed)
        .map(|r| r.evidence)
        .collect();
    assert_eq!(listed, [evidence(12)]);
    assert_eq!(evidence_shown(&l, &declared), [evidence(3), evidence(12)]);
    assert_eq!(evidence_shown(&l, &[]), [evidence(3)]);
}

#[test]
fn no_evidence_with_no_phase_open() {
    let none = loaded([add("Later.", Tag::None)]);
    assert_eq!(evidence_shown(&none, &[]), []);
    let l = after(
        none,
        [
            open("the work"),
            add("Build.", Tag::Open),
            claim(2, "finch"),
            ran(2, "build", false, 6),
        ],
    );
    assert_eq!(evidence_shown(&l, &[]), [evidence(6)]);
}
