//! What the person's retire of an item a seat holds tells that seat.
//! The retire of a claimed item ends the claim with it (`ris item
//! retire`); the seat is told by a handoff, as it is told of an item ris
//! passes on (`crate::pass_on`), so that it stops work on the item. What
//! is decided here has no effect.

use ris_core::ids::{AgentName, ItemId};
use ris_core::primitives::ItemState;
use ris_core::state::State;

/// Each of `items` that a seat had claimed in `before`, the state as
/// the log stood before the retire, with that seat: the claims the
/// retire ends, in the order the items are given.
pub fn claims_ended(before: &State, items: &[ItemId]) -> Vec<(ItemId, AgentName)> {
    items
        .iter()
        .filter_map(|item| match &before.items.get(item)?.state {
            ItemState::Claimed { agent } => Some((*item, agent.clone())),
            _ => None,
        })
        .collect()
}

/// What the handoff to the seat whose claim of `item` the retire ended
/// says: that it no longer holds the item, that it stops work on it, and
/// what became of the work it had not committed.
pub fn handoff(item: ItemId) -> String {
    format!(
        "{item} was retired by the person while you held it: it is out of the work for good, \
         and you no longer hold it. Stop work on it; `ris show {item}` says why it was \
         retired. What you had not committed of it stays in your worktree and is no part of \
         any item: clear it before you claim another, and take your next item from `ris ready`."
    )
}

#[cfg(test)]
#[path = "tests/retired.rs"]
mod tests;
