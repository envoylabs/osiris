//! What a seat's items at its stop wait for, each from events the test
//! makes: each wake at its own event and at no other.

use ris_core::event::{Event, Salt, Structure};
use ris_core::ids::{Actor, CommitHash, DecisionId, Hash, MessageId};
use ris_core::primitives::{MergeReason, MessageKind};

use super::*;

fn rook() -> AgentName {
    AgentName("rook".to_owned())
}

/// `structure` as event `seq` of the log.
fn event_at(seq: u64, structure: Structure) -> Event {
    Event::new(
        seq,
        Hash::ZERO,
        0,
        structure,
        Default::default(),
        Salt([0; 16]),
    )
}

/// `structure` as an event of the log since the stop, at 0.
fn event(structure: Structure) -> Event {
    event_at(1, structure)
}

/// What `hand` is woken by after the one event `structure`, the run that
/// stopped at event 0 having started holding `started`.
fn woken(hand: &Hand, structure: Structure, started: &[ItemId]) -> Option<Wake> {
    wakes(hand, &rook(), &[event(structure)], 0, started)
}

fn failed(item: u32) -> Structure {
    Structure::CheckRan {
        item: ItemId(item),
        check: ris_core::ids::CheckId("test".to_owned()),
        passed: false,
        evidence: ris_core::ids::EvidenceId(Hash::ZERO),
    }
}

/// I-1 claimed and handed over at event 5; its run stopped at event 8.
fn handed() -> Hand {
    Hand {
        claimed: vec![ItemId(1)],
        handed: vec![(ItemId(1), 5)],
        ..Hand::default()
    }
}

/// What a hand-over waits for comes from its hand-over on, before the
/// run that handed it over had stopped as well as after: a failed check,
/// a refused merge, or its merge.
#[test]
fn an_item_handed_over_is_woken_by_what_comes_of_its_work_from_its_hand_over() {
    let at = |seq, structure| wakes(&handed(), &rook(), &[event_at(seq, structure)], 8, &[]);
    assert_eq!(at(6, failed(1)), Some(Wake::Failed));
    assert_eq!(at(9, failed(1)), Some(Wake::Failed));
    assert_eq!(at(6, refused(1)), Some(Wake::Refused));
    assert_eq!(at(9, merged(1)), Some(Wake::Merged));
    // Before its hand-over, and of another item, nothing.
    assert_eq!(at(4, failed(1)), None);
    assert_eq!(at(9, failed(2)), None);
    // A check that passed is no failure.
    let passed = Structure::CheckRan {
        item: ItemId(1),
        check: ris_core::ids::CheckId("test".to_owned()),
        passed: true,
        evidence: ris_core::ids::EvidenceId(Hash::ZERO),
    };
    assert_eq!(at(9, passed), None);
}

fn left(item: u32) -> Structure {
    Structure::MergeLeft { item: ItemId(item) }
}

/// A merge of an item handed over that leaves the line of merges, its
/// process gone, wakes the seat, from the hand-over on; one of another
/// item, or before the hand-over, does not.
#[test]
fn an_item_handed_over_is_woken_by_its_merge_leaving_the_line() {
    let at = |seq, structure| wakes(&handed(), &rook(), &[event_at(seq, structure)], 8, &[]);
    assert_eq!(at(6, left(1)), Some(Wake::Left));
    assert_eq!(at(9, left(1)), Some(Wake::Left));
    assert_eq!(at(4, left(1)), None);
    assert_eq!(at(9, left(2)), None);
}

/// The inbox says why an item handed over did not land: what its work
/// printed, and, where its merge left the line after its latest
/// hand-over, that it did and that `ris done` asks for it again. A
/// worker that failed saying nothing is a failure all the same, and one
/// that did not fail, its merge not having left, is none.
#[test]
fn the_inbox_says_a_merge_left_the_line_after_the_hand_over() {
    let handed_at = |seq| {
        let state = ris_core::state::State::default();
        ris_core::state::State {
            handed_over: [(ItemId(1), seq)].into_iter().collect(),
            ..state
        }
    };
    let log = [event_at(7, left(1))];
    let gone = "I-1's merge (rook) left the line of merges: its process is gone, and `ris done \
                I-1` asks for it again";
    let said = |state: &ris_core::state::State, work: Option<&str>| {
        not_landed(&log, state, ItemId(1), &rook(), work.map(str::to_owned))
    };
    assert_eq!(said(&handed_at(5), Some("")), Some(gone.to_owned()));
    assert_eq!(said(&handed_at(5), None), Some(gone.to_owned()));
    assert_eq!(
        said(&handed_at(5), Some("check test FAILED")),
        Some(format!("check test FAILED\n{gone}"))
    );
    // Handed over again since it left: only what the latest work said.
    assert_eq!(said(&handed_at(9), Some("")), Some(String::new()));
    assert_eq!(said(&handed_at(9), None), None);
    assert_eq!(
        said(&handed_at(9), Some("check test FAILED")),
        Some("check test FAILED".to_owned())
    );
}

/// An item handed over is not one its seat is started for at once: ris
/// carries its checks and its merge.
#[test]
fn an_item_handed_over_does_not_wake_its_seat_once() {
    assert_eq!(wakes(&handed(), &rook(), &[], 8, &[]), None);
}

fn refused(item: u32) -> Structure {
    Structure::MergeRefused {
        item: ItemId(item),
        reason: MergeReason::Check,
    }
}

fn taken(decision: u32) -> Structure {
    Structure::DecisionTaken {
        decision: DecisionId(decision),
        by: Actor::Person,
        chosen: 0,
    }
}

fn merged(item: u32) -> Structure {
    Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("abc".to_owned()),
    }
}

fn message(to: &str, about: Option<u32>) -> Structure {
    Structure::MessageSent {
        message: MessageId(1),
        from: Actor::Person,
        to: AgentName(to.to_owned()),
        kind: MessageKind::Handoff,
        about: about.map(ItemId),
    }
}

#[test]
fn a_finished_item_is_woken_by_its_merge_s_refusal_and_no_other() {
    let hand = Hand {
        done: vec![ItemId(1)],
        ..Hand::default()
    };
    let started = [ItemId(1)];
    assert_eq!(woken(&hand, refused(1), &started), Some(Wake::Refused));
    assert_eq!(woken(&hand, refused(2), &started), None);
    assert_eq!(woken(&hand, taken(1), &started), None);
}

#[test]
fn an_item_set_aside_on_a_decision_is_woken_by_its_taking() {
    let hand = Hand {
        aside: vec![(ItemId(2), AsideOn::Decision(DecisionId(3)))],
        ..Hand::default()
    };
    assert_eq!(woken(&hand, taken(3), &[]), Some(Wake::Decided));
    assert_eq!(woken(&hand, taken(4), &[]), None);
    assert_eq!(woken(&hand, merged(3), &[]), None);
}

#[test]
fn an_item_set_aside_on_another_is_woken_by_its_merge() {
    let hand = Hand {
        aside: vec![(ItemId(2), AsideOn::Item(ItemId(5)))],
        ..Hand::default()
    };
    assert_eq!(woken(&hand, merged(5), &[]), Some(Wake::Landed));
    assert_eq!(woken(&hand, merged(6), &[]), None);
    assert_eq!(woken(&hand, refused(5), &[]), None);
}

#[test]
fn a_hand_is_woken_by_a_message_about_its_item_or_to_the_seat() {
    let hand = Hand {
        claimed: vec![ItemId(1)],
        ..Hand::default()
    };
    let started = [ItemId(1)];
    assert_eq!(
        woken(&hand, message("rook", None), &started),
        Some(Wake::Told)
    );
    assert_eq!(
        woken(&hand, message("wren", Some(1)), &started),
        Some(Wake::Told)
    );
    assert_eq!(woken(&hand, message("wren", Some(9)), &started), None);
    assert_eq!(woken(&hand, message("wren", None), &started), None);
    // A seat that held nothing is not woken by a message.
    assert_eq!(woken(&Hand::default(), message("rook", None), &[]), None);
}

#[test]
fn an_item_in_hand_its_run_did_not_start_with_wakes_it_once() {
    let hand = Hand {
        claimed: vec![ItemId(1)],
        ..Hand::default()
    };
    // Nothing came since the stop: the item its run took up wakes it.
    assert_eq!(wakes(&hand, &rook(), &[], 0, &[]), Some(Wake::Once));
    // A run that started holding it had its go: nothing wakes it alone.
    assert_eq!(wakes(&hand, &rook(), &[], 0, &[ItemId(1)]), None);
    // An item set aside is not in hand, and does not.
    let aside = Hand {
        aside: vec![(ItemId(2), AsideOn::Decision(DecisionId(3)))],
        ..Hand::default()
    };
    assert_eq!(wakes(&aside, &rook(), &[], 0, &[]), None);
}

#[test]
fn what_a_hand_waits_for_is_said_item_by_item() {
    let hand = Hand {
        done: vec![ItemId(1), ItemId(6)],
        claimed: Vec::new(),
        aside: vec![
            (ItemId(2), AsideOn::Decision(DecisionId(3))),
            (ItemId(4), AsideOn::Item(ItemId(5))),
        ],
        handed: vec![(ItemId(6), 2)],
    };
    assert_eq!(
        waits_on(&hand, &rook()),
        [
            "a refusal of I-1's merge",
            "what comes of I-6's checks and merge, handed over",
            "D-3 to be taken, for I-2",
            "I-5 to merge, for I-4",
            "a message about I-1 or I-2 or I-4 or I-6 or to rook",
        ]
    );
    assert!(waits_on(&Hand::default(), &rook()).is_empty());
}
