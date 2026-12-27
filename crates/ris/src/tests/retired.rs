//! What the person's retire tells a seat whose claim it ends, from logs
//! the test writes.

use ris_core::command::Tag;
use ris_core::ids::ItemId;

use super::{claims_ended, handoff};
use crate::written;

/// Of the items retired, only those a seat had claimed are given, each
/// with the seat that held it: a ready item, one done and one claimed
/// by another seat are told apart.
#[test]
fn the_claims_a_retire_ends_are_those_seats_held_as_it_ran() {
    let l = written::loaded([
        written::open("work"),
        written::add("claimed by rook", Tag::Open),
        written::add("ready", Tag::Open),
        written::add("done by heron", Tag::Open),
        written::add("claimed by heron", Tag::Open),
        written::claim(1, "rook"),
        written::claim(3, "heron"),
        written::done(3, "heron"),
        written::claim(4, "heron"),
    ]);
    let ended = claims_ended(&l.state, &[ItemId(1), ItemId(2), ItemId(3), ItemId(4)]);
    assert_eq!(
        ended,
        vec![
            (ItemId(1), written::seat("rook")),
            (ItemId(4), written::seat("heron")),
        ]
    );
}

/// A released claim is no claim the retire ends.
#[test]
fn a_released_claim_is_not_ended_by_the_retire() {
    let l = written::loaded([
        written::open("work"),
        written::add("released", Tag::Open),
        written::claim(1, "rook"),
        ris_core::command::Command::Release {
            item: ItemId(1),
            by: written::agent("rook"),
        },
    ]);
    assert_eq!(claims_ended(&l.state, &[ItemId(1)]), vec![]);
}

/// The handoff says the seat no longer holds the item, that it stops
/// work on it, where to read why, and what to do with what it had not
/// committed.
#[test]
fn the_handoff_says_the_claim_ended_and_what_comes_next() {
    assert_eq!(
        handoff(ItemId(7)),
        "I-7 was retired by the person while you held it: it is out of the work for good, and \
         you no longer hold it. Stop work on it; `ris show I-7` says why it was retired. What \
         you had not committed of it stays in your worktree and is no part of any item: clear \
         it before you claim another, and take your next item from `ris ready`."
    );
}
