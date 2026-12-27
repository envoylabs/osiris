//! What a seat has in hand, on a log the test writes: the items it
//! claimed and the items it finished that have not merged. A seat whose
//! item is done and not merged, its hand-over's merge held back, reads
//! from `ris inbox` what held it back, that it holds the item, and that
//! `ris done` hands it over again; once merged, or once the item's
//! phase has closed, it holds nothing. What the inbox is given of why
//! the hand-over did not land is `hand::not_landed`'s, tested beside it;
//! what `ris status` says of the item a seat holds is
//! `status::in_hand_of`'s and the seat's line, tested in
//! `tests/status.rs`.

use std::collections::BTreeMap;

use ris_core::command::{Command, Tag};
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::StopAt;

use super::{Held, Output, inbox, show, work_unrecorded};
use crate::project::Loaded;
use crate::status::in_hand_of;
use crate::style::Styling;
use crate::written::{add, after, agent, claim, done, loaded, open, seat};

/// A phase open with one item, claimed by rook.
fn claimed() -> Loaded {
    loaded([open("in hand"), add("a task", Tag::Open), claim(1, "rook")])
}

/// rook's I-1 handed over while the person has rook paused at its
/// commit: its checks pass and it is done, and its merge waits for `ris
/// up`, so it is done and not merged.
fn done_not_merged() -> Loaded {
    let commit = || ris_core::ids::CommitHash("abc".to_owned());
    after(
        claimed(),
        [
            Command::Pause {
                seats: vec![seat("rook")],
                at: StopAt::Commit,
                actor: ris_core::ids::Actor::Person,
            },
            Command::HandOver {
                item: ItemId(1),
                by: seat("rook"),
                commit: commit(),
            },
            done(1, "rook"),
        ],
    )
}

/// What the shell reads of rook's hand once I-1 is done: its branch
/// carries the commit, and its work ended with no failure recorded
/// since the hand-over, so what it printed is not shown.
fn held_back() -> Held {
    Held {
        commits: BTreeMap::from([(ItemId(1), true)]),
        working: Default::default(),
        failed: BTreeMap::from([(ItemId(1), work_unrecorded().to_owned())]),
    }
}

/// `ris inbox` as `name`, given `held`.
fn inbox_of(l: &Loaded, name: &str, held: &Held) -> Output {
    inbox(l, &agent(name), false, Vec::new(), held, Styling::PLAIN)
}

#[test]
fn a_claimed_item_is_held_with_what_finishes_it() {
    let inbox = inbox_of(&claimed(), "rook", &Held::default()).text;
    assert!(
        inbox.contains("holding I-1")
            && inbox
                .contains("  next: finish it, commit it once with its trailers, then ris done I-1"),
        "{inbox}"
    );
    assert_eq!(
        in_hand_of(&claimed(), "rook"),
        Some(("I-1".to_owned(), "claimed"))
    );
}

#[test]
fn a_done_item_not_merged_is_held_until_its_merge() {
    let l = done_not_merged();
    assert_eq!(
        show(&l, "I-1", &ris_core::ids::Actor::Person, Styling::PLAIN)
            .unwrap()
            .json["state"],
        "done"
    );

    // Done and not merged: held, with its hand-over first.
    let inbox = inbox_of(&l, "rook", &held_back()).text;
    let lines: Vec<&str> = inbox.lines().collect();
    assert!(
        lines[0].starts_with("I-1: its hand-over did not land"),
        "{inbox}"
    );
    assert!(
        inbox.contains("ris recorded no failure of it since the hand-over"),
        "{inbox}"
    );
    let at = lines
        .iter()
        .position(|l| l.starts_with("holding I-1"))
        .unwrap_or_else(|| panic!("{inbox}"));
    assert!(lines[at].contains("done"), "{inbox}");
    assert_eq!(
        lines[at + 1],
        "  next: fix what failed, above; change its one commit; then ris done I-1",
        "{inbox}"
    );
    assert_eq!(
        lines[at + 2],
        "finish what you hold before you claim another",
        "{inbox}"
    );
    let data = inbox_of(&l, "rook", &held_back()).json;
    assert_eq!(data["holding"][0]["id"], "I-1", "{data}");
    assert_eq!(data["holding"][0]["state"], "done", "{data}");
    assert_eq!(data["next"][0]["item"], "I-1", "{data}");

    // ris status gives the seat the item, with its state.
    assert_eq!(in_hand_of(&l, "rook"), Some(("I-1".to_owned(), "done")));

    // Another seat holds nothing.
    let kite = inbox_of(&l, "kite", &Held::default()).text;
    assert!(
        kite.starts_with("holding nothing; see `ris ready`"),
        "{kite}"
    );

    // Resumed and handed over again: merged, nothing in hand.
    let merged = after(
        l,
        [
            Command::Resume {
                seats: vec![seat("rook")],
                actor: ris_core::ids::Actor::Person,
            },
            Command::Merge {
                item: ItemId(1),
                commit: ris_core::ids::CommitHash("abc".to_owned()),
                lines: None,
            },
        ],
    );
    let inbox = inbox_of(&merged, "rook", &Held::default()).text;
    assert!(
        inbox.starts_with("holding nothing; see `ris ready`"),
        "{inbox}"
    );
    assert_eq!(in_hand_of(&merged, "rook"), None);
}

/// A done item whose phase closed without its merge is not held: no
/// merge is left to carry it to, so the seat is not told to finish it,
/// with no phase open or in the phase opened after.
#[test]
fn a_done_item_of_a_closed_phase_is_not_held() {
    let l = done_not_merged();
    assert!(
        inbox_of(&l, "rook", &held_back())
            .text
            .contains("holding I-1")
    );

    let nothing_held = |l: &Loaded, when: &str| {
        let out = inbox_of(l, "rook", &held_back());
        assert!(
            out.text.starts_with("holding nothing; see `ris ready`"),
            "{when}: {}",
            out.text
        );
        assert_eq!(
            out.json["holding"].as_array().map(Vec::len),
            Some(0),
            "{when}: {}",
            out.json
        );
        assert_eq!(in_hand_of(l, "rook"), None, "{when}");
    };
    let closed = after(l, [Command::PhaseClose]);
    nothing_held(&closed, "with no phase open");
    let next = after(closed, [open("the one after")]);
    nothing_held(&next, "in the phase after");
    assert_eq!(next.state.open_phase().map(|p| p.id), Some(PhaseId(2)));
    assert_eq!(
        show(&next, "I-1", &ris_core::ids::Actor::Person, Styling::PLAIN)
            .unwrap()
            .json["state"],
        "done",
        "the item is as it was"
    );
}
