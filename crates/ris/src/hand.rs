//! What the items a seat had when its run stopped wait for, and which
//! event after the stop is the one that each waits for: the supervisor
//! starts such a seat again when it comes (`crate::supervise`), and
//! `ris status` says what it waits for. What is decided here has no
//! effect.
//!
//! A seat's items at its stop are its hand ([`Hand`]): those it had in
//! hand (`State::in_hand`), finished and not merged or claimed, and
//! those it had claimed that were set aside, each with what it was set
//! aside on. Each kind waits for its own event ([`Wake`]):
//!
//! - [`Wake::Refused`]: a finished item, the refusal of its merge. A
//!   merge cut off by `ris down` writes nothing to the log, and `ris
//!   down` pauses the seat, so only `ris up` starts it again.
//! - [`Wake::Decided`]: an item set aside on a decision, the decision
//!   taken.
//! - [`Wake::Landed`]: an item set aside on another item, that item
//!   merged.
//! - [`Wake::Told`]: any of them, a message about it or to the seat.
//! - [`Wake::Once`]: an item in hand that the run which stopped did not
//!   start with, at once: the seat is started for it once, and not again
//!   for that item until one of the others comes, since the run started
//!   for it begins holding it.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId};
use ris_core::primitives::{Blocker, ItemState};
use ris_core::state::State;

/// The items a seat had when its run stopped, by what each waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hand {
    /// Finished and not merged: each waits for its merge's refusal.
    pub done: Vec<ItemId>,
    /// Claimed.
    pub claimed: Vec<ItemId>,
    /// Claimed by the seat and set aside, each with what it waits on: a
    /// decision or another item. An item set aside on several is here
    /// once for each.
    pub aside: Vec<(ItemId, Blocker)>,
}

impl Hand {
    /// `seat`'s hand in `state`, the state as the log stood at its stop.
    pub fn at(state: &State, seat: &AgentName) -> Self {
        let in_hand: Vec<_> = state.in_hand(seat).collect();
        let of = |done: bool| {
            in_hand
                .iter()
                .filter(|i| matches!(i.state, ItemState::Done { .. }) == done)
                .map(|i| i.id)
                .collect()
        };
        Self {
            done: of(true),
            claimed: of(false),
            aside: state
                .items
                .values()
                .filter(|i| i.author.as_ref() == Some(seat))
                .flat_map(|i| match &i.state {
                    ItemState::Blocked { on } => on
                        .iter()
                        .filter(|b| matches!(b, Blocker::Decision(_) | Blocker::Item(_)))
                        .map(|b| (i.id, b.clone()))
                        .collect(),
                    _ => Vec::new(),
                })
                .collect(),
        }
    }

    /// Every item of the hand, in hand or set aside, each once.
    pub fn items(&self) -> Vec<ItemId> {
        let all: std::collections::BTreeSet<ItemId> = self
            .done
            .iter()
            .chain(&self.claimed)
            .copied()
            .chain(self.aside.iter().map(|(i, _)| *i))
            .collect();
        all.into_iter().collect()
    }
}

/// What, of what a hand waits for, came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Refused,
    Decided,
    Landed,
    Told,
    Once,
}

impl Wake {
    /// What came, as the supervisor's output names it.
    pub fn said(self) -> &'static str {
        match self {
            Self::Refused => "the merge of an item it finished was refused",
            Self::Decided => "a decision an item it set aside waits on was taken",
            Self::Landed => "an item that an item it set aside waits on merged",
            Self::Told => "a message about its item, or to it, was sent",
            Self::Once => "it stopped with an item in hand that its run did not start with",
        }
    }
}

/// What `hand`, `seat`'s at its stop, is woken by: the first event of
/// `after`, the log since that stop, that one of its items waits for;
/// else, where an item in hand is one the run that stopped did not
/// start holding (`started_holding`), [`Wake::Once`].
pub fn wakes(
    hand: &Hand,
    seat: &AgentName,
    after: &[Event],
    started_holding: &[ItemId],
) -> Option<Wake> {
    after
        .iter()
        .find_map(|e| woken_by(hand, seat, &e.structure))
        .or_else(|| {
            hand.done
                .iter()
                .chain(&hand.claimed)
                .any(|i| !started_holding.contains(i))
                .then_some(Wake::Once)
        })
}

/// What of `hand`, `seat`'s, the event `e` is what it waits for, if
/// anything.
fn woken_by(hand: &Hand, seat: &AgentName, e: &Structure) -> Option<Wake> {
    let aside_on = |wanted: &Blocker| hand.aside.iter().any(|(_, b)| b == wanted);
    match e {
        Structure::MergeRefused { item, .. } if hand.done.contains(item) => Some(Wake::Refused),
        Structure::DecisionTaken { decision, .. } if aside_on(&Blocker::Decision(*decision)) => {
            Some(Wake::Decided)
        }
        Structure::ItemMerged { item, .. } if aside_on(&Blocker::Item(*item)) => Some(Wake::Landed),
        Structure::MessageSent { to, about, .. }
            if !hand.items().is_empty()
                && (to == seat || about.is_some_and(|i| hand.items().contains(&i))) =>
        {
            Some(Wake::Told)
        }
        _ => None,
    }
}

/// What `hand`, `seat`'s, waits for, each in a few words, in the order
/// of its items: empty where it holds nothing.
pub fn waits_on(hand: &Hand, seat: &AgentName) -> Vec<String> {
    let items = hand.items();
    hand.done
        .iter()
        .map(|i| format!("a refusal of {i}'s merge"))
        .chain(hand.aside.iter().map(|(i, b)| match b {
            Blocker::Decision(d) => format!("{d} to be taken, for {i}"),
            Blocker::Item(x) => format!("{x} to merge, for {i}"),
            Blocker::Action(a) => format!("{a} to be done, for {i}"),
        }))
        .chain((!items.is_empty()).then(|| {
            let named: Vec<String> = items.iter().map(ToString::to_string).collect();
            format!("a message about {} or to {seat}", named.join(" or "))
        }))
        .collect()
}

#[cfg(test)]
#[path = "tests/hand.rs"]
mod tests;
