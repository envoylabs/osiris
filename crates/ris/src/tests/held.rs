//! What a seat's items wait on, from logs the tests write: each with the
//! state of what it waits on, in the words a seat's line gives it.

use ris_core::command::Tag;
use ris_core::primitives::DecisionClass;

use super::*;
use crate::config::SpotScope;
use crate::written::{
    action_done, add, agent, claim, done, loaded, open, raise, raise_action, seat, send_back,
};

/// The words of each of `seat`'s waits in `l`.
fn said(l: &Loaded, name: &str) -> Vec<String> {
    waits(l, &seat(name)).into_iter().map(|w| w.said).collect()
}

/// heron's I-1, set aside on its decision D-1, and then on the person's
/// action A-1 as well.
fn set_aside() -> Loaded {
    loaded([
        open("first"),
        add("the work", Tag::Open),
        claim(1, "heron"),
        raise(
            agent("heron"),
            Some(1),
            DecisionClass::Substantive,
            "which store?",
            &["a", "b"],
        ),
        raise_action("grant access", "access granted", &[1], &[]),
    ])
}

/// An item set aside waits on each thing it is set aside on, each with
/// its state; the seat that holds nothing else has nothing more, and
/// another seat has nothing.
#[test]
fn an_item_set_aside_waits_on_each_decision_and_action_with_its_state() {
    let l = set_aside();
    assert_eq!(
        said(&l, "heron"),
        [
            "I-1 waits on D-1 (not taken)",
            "I-1 waits on A-1 (not done)"
        ]
    );
    assert_eq!(said(&l, "kite"), Vec::<String>::new());
    let back = crate::written::after(set_aside(), [send_back(1, "say what each store costs")]);
    assert_eq!(
        said(&back, "heron"),
        [
            "I-1 waits on D-1 (sent back to be written again)",
            "I-1 waits on A-1 (not done)"
        ]
    );
}

/// What an item waits on that is no longer there is no longer said: an
/// action done clears it from the item.
#[test]
fn a_wait_cleared_is_not_said() {
    let l = crate::written::after(set_aside(), [action_done(1, "granted")]);
    assert_eq!(said(&l, "heron"), ["I-1 waits on D-1 (not taken)"]);
}

/// An item in hand waits on each dependency not yet merged, saying of
/// one finished that it has not merged. No command records a
/// dependency on an item once it is claimed yet, so the test gives the
/// claimed item its dependency in the state it loads.
#[test]
fn an_item_in_hand_waits_on_a_dependency_done_and_not_merged() {
    let l = loaded([
        open("first"),
        add("the first", Tag::Open),
        add("the second", Tag::Open),
        claim(1, "kite"),
        done(1, "kite"),
        claim(2, "rook"),
    ]);
    let second = ris_core::primitives::Item {
        depends_on: vec![ItemId(1)],
        ..l.state.items[&ItemId(2)].clone()
    };
    let items = l
        .state
        .items
        .iter()
        .map(|(id, i)| {
            (
                *id,
                if *id == ItemId(2) {
                    second.clone()
                } else {
                    i.clone()
                },
            )
        })
        .collect();
    let state = ris_core::state::State {
        items,
        ..l.state.clone()
    };
    let depending = Loaded::new(l.log.clone(), state, SpotScope::Off);
    assert_eq!(
        said(&depending, "rook"),
        ["I-2 waits on I-1 (done, not merged)"]
    );
    // The seat whose item is waited on has nothing waiting itself.
    assert_eq!(said(&depending, "kite"), Vec::<String>::new());
}
