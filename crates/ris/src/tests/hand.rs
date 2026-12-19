//! What a seat's items at its stop wait for, each from events the test
//! makes: each wake at its own event and at no other.

use ris_core::event::{Event, Salt, Structure};
use ris_core::ids::{Actor, CommitHash, DecisionId, Hash, MessageId};
use ris_core::primitives::{MergeReason, MessageKind};

use super::*;

fn rook() -> AgentName {
    AgentName("rook".to_owned())
}

/// `structure` as an event of the log since the stop.
fn event(structure: Structure) -> Event {
    Event::new(
        1,
        Hash::ZERO,
        0,
        structure,
        Default::default(),
        Salt([0; 16]),
    )
}

/// What `hand` is woken by after the one event `structure`, the run that
/// stopped having started holding `started`.
fn woken(hand: &Hand, structure: Structure, started: &[ItemId]) -> Option<Wake> {
    wakes(hand, &rook(), &[event(structure)], started)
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
        aside: vec![(ItemId(2), Blocker::Decision(DecisionId(3)))],
        ..Hand::default()
    };
    assert_eq!(woken(&hand, taken(3), &[]), Some(Wake::Decided));
    assert_eq!(woken(&hand, taken(4), &[]), None);
    assert_eq!(woken(&hand, merged(3), &[]), None);
}

#[test]
fn an_item_set_aside_on_another_is_woken_by_its_merge() {
    let hand = Hand {
        aside: vec![(ItemId(2), Blocker::Item(ItemId(5)))],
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
    assert_eq!(wakes(&hand, &rook(), &[], &[]), Some(Wake::Once));
    // A run that started holding it had its go: nothing wakes it alone.
    assert_eq!(wakes(&hand, &rook(), &[], &[ItemId(1)]), None);
    // An item set aside is not in hand, and does not.
    let aside = Hand {
        aside: vec![(ItemId(2), Blocker::Decision(DecisionId(3)))],
        ..Hand::default()
    };
    assert_eq!(wakes(&aside, &rook(), &[], &[]), None);
}

#[test]
fn what_a_hand_waits_for_is_said_item_by_item() {
    let hand = Hand {
        done: vec![ItemId(1)],
        claimed: Vec::new(),
        aside: vec![
            (ItemId(2), Blocker::Decision(DecisionId(3))),
            (ItemId(4), Blocker::Item(ItemId(5))),
        ],
    };
    assert_eq!(
        waits_on(&hand, &rook()),
        [
            "a refusal of I-1's merge",
            "D-3 to be taken, for I-2",
            "I-5 to merge, for I-4",
            "a message about I-1 or I-2 or I-4 or to rook",
        ]
    );
    assert!(waits_on(&Hand::default(), &rook()).is_empty());
}
