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
/// that its work on the item, a commit it made as well as what it had
/// not committed, is dropped before its next claim, by putting its
/// branch back on `landing`, the branch merges land on
/// (`crate::status::landing_branch`), where that is known. A commit left
/// on the branch would sit under the seat's next item, whose merge takes
/// exactly one commit beyond that branch.
pub fn handoff(item: ItemId, landing: Option<&str>) -> String {
    let drop = match landing {
        Some(branch) => format!(
            "in your worktree, `git reset --hard {branch}` and `git clean -fd`, which put your \
             branch back on {branch} holding nothing of it"
        ),
        None => "by putting your branch back on the branch merges land on, holding nothing of it"
            .to_owned(),
    };
    format!(
        "{item} was retired by the person while you held it: it is out of the work for good, \
         and you no longer hold it. Stop work on it; `ris show {item}` says why it was \
         retired. What you made of it is no part of any item, a commit of it as well as what \
         you had not committed: drop it before you claim another, {drop}, and take your next \
         item from `ris ready`."
    )
}

#[cfg(test)]
#[path = "tests/retired.rs"]
mod tests;
