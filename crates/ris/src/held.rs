//! What a seat's items wait on, as the log records it: for each item it
//! has in hand (`State::in_hand`), the dependencies not yet merged, and
//! for each it set aside (`crate::hand::set_aside_by`), what it is set
//! aside on; each with the state of what it waits on. `ris status`,
//! `ris summary` and the Progress view each say it on a seat's line, in
//! the words [`said`] gives.

use ris_core::ids::{AgentName, ItemId};
use ris_core::primitives::{ActionState, Blocker, DecisionState, ItemState};

use crate::project::Loaded;
use crate::schema::SeatWait;

/// What the items `seat` holds and set aside wait on: the items in hand
/// first, then those set aside, each in id order, and for each what it
/// waits on in the order the log gives it. Empty where nothing waits.
pub fn waits(l: &Loaded, seat: &AgentName) -> Vec<SeatWait> {
    let in_hand = l.state.in_hand(seat).flat_map(|i| {
        l.state
            .unlanded_dependencies(i)
            .into_iter()
            .map(move |on| wait(i.id, on.to_string(), item_state(l, on)))
    });
    let aside = crate::hand::set_aside_by(&l.state, seat).flat_map(|(i, on)| {
        on.iter()
            .map(move |b| wait(i.id, crate::render::blocker_id(b), blocker_state(l, b)))
    });
    in_hand.chain(aside).collect()
}

/// One wait, with its words.
fn wait(item: ItemId, on: String, state: String) -> SeatWait {
    SeatWait {
        said: said(item, &on, &state),
        item,
        on,
        state,
    }
}

/// A wait in words: `I-7 waits on I-3 (done, not merged)`.
pub fn said(item: ItemId, on: &str, state: &str) -> String {
    format!("{item} waits on {on} ({state})")
}

/// The state of what `b` names, in words.
fn blocker_state(l: &Loaded, b: &Blocker) -> String {
    match b {
        Blocker::Item(i) => item_state(l, *i),
        Blocker::Decision(d) => match l.state.decisions.get(d).map(|d| &d.state) {
            Some(DecisionState::Taken { .. }) => "taken".to_owned(),
            Some(DecisionState::SentBack { .. }) => "sent back to be written again".to_owned(),
            Some(DecisionState::Open) => "not taken".to_owned(),
            Some(DecisionState::Superseded(by)) => format!("replaced by {by}"),
            None => "not in the log".to_owned(),
        },
        Blocker::Action(a) => match l.state.actions.get(a).map(|a| &a.state) {
            Some(ActionState::Done { .. }) => "done".to_owned(),
            Some(ActionState::Open) => "not done".to_owned(),
            None => "not in the log".to_owned(),
        },
    }
}

/// An item's state, in words: one finished and not merged says so, and
/// a claimed one names its seat; any other is its state as `ris summary`
/// shows it.
fn item_state(l: &Loaded, item: ItemId) -> String {
    match l.state.items.get(&item) {
        Some(i) => match &i.state {
            ItemState::Done { .. } => "done, not merged".to_owned(),
            ItemState::Claimed { agent } => format!("claimed by {agent}"),
            _ => crate::render::shown_state(l, i).to_owned(),
        },
        None => "not in the log".to_owned(),
    }
}

#[cfg(test)]
#[path = "tests/held.rs"]
mod tests;
