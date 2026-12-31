//! How often work in a phase was spent on something not checked first:
//! the items retired, by the kind their retire records; the claims that
//! ended with no commit handed over; the decisions whose first reading
//! failed the point on checked facts; and the claims whose brief said
//! that cited code had changed. Each is counted from the events the log
//! records, by kind and by the ids they carry, and none from the words
//! of a reason, a goal or a finding.

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::ItemId;
use ris_core::primitives::{Blocker, RetireKind};
use ris_core::standard::ReaderPoint;

use crate::schema::metrics::{NotCheckedFirst, RetiredByKind};
use crate::standard::first_reading;

#[cfg(test)]
#[path = "tests/not_checked_first.rs"]
mod tests;

/// The counts of a phase whose events are `during`, `log` being the
/// whole log, for what came before and after them.
pub(super) fn not_checked_first(log: &[Event], during: &[&Event]) -> NotCheckedFirst {
    NotCheckedFirst {
        retired: retired(during),
        claims_ended_with_no_commit: during
            .iter()
            .filter(|e| match &e.structure {
                Structure::ItemClaimed { item, .. } => ended_with_no_commit(log, e.seq, *item),
                _ => false,
            })
            .count(),
        decisions_failed_facts_checked: during
            .iter()
            .filter(|e| match &e.structure {
                Structure::DecisionRead { decision, .. } => first_reading(log, *decision)
                    .is_some_and(|(seq, failed)| {
                        seq == e.seq && failed.contains(&ReaderPoint::FactsChecked)
                    }),
                _ => false,
            })
            .count(),
        claims_shown_cited_change: during
            .iter()
            .filter(|e| matches!(e.structure, Structure::CitedChangeShown { .. }))
            .count(),
    }
}

/// The items retired among `during`, counted by the kind each retire
/// records.
fn retired(during: &[&Event]) -> RetiredByKind {
    let by_kind = during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemsRetired { items, kind } => Some((*kind, items.len())),
            _ => None,
        })
        .into_grouping_map()
        .sum();
    let of = |kind: Option<RetireKind>| by_kind.get(&kind).copied().unwrap_or(0);
    RetiredByKind {
        built: of(Some(RetireKind::Built)),
        duplicate: of(Some(RetireKind::Duplicate)),
        unwanted: of(Some(RetireKind::Unwanted)),
        kind_not_recorded: of(None),
    }
}

/// Whether the claim of `item` recorded at `claimed` ended with no commit
/// handed over: the first event after it that settles the question is the
/// item's release by someone or its retirement, and not a hand-over (or
/// the finish that stood for one before hand-overs were recorded), a
/// later claim, or ris passing the item on from a seat stopped on a usage
/// limit, which is no choice of the seat's. A claim that still stands, or
/// that a decision set aside, has not ended so: the set-aside settles it,
/// told by the decision among what the block records the item set aside
/// on, whatever follows. A block on the seat's own request to retire the
/// item records no decision and settles nothing, so the retire after it
/// ends the claim.
fn ended_with_no_commit(log: &[Event], claimed: u64, item: ItemId) -> bool {
    log.iter()
        .filter(|e| e.seq > claimed)
        .find_map(|e| match &e.structure {
            Structure::ItemHandedOver { item: i, .. }
            | Structure::ItemDone { item: i, .. }
            | Structure::ItemClaimed { item: i, .. }
            | Structure::ItemPassedOn { item: i, .. }
                if *i == item =>
            {
                Some(false)
            }
            Structure::ItemBlocked { item: i, on }
                if *i == item && on.iter().any(|b| matches!(b, Blocker::Decision(_))) =>
            {
                Some(false)
            }
            Structure::ItemReady {
                item: i,
                by: Some(_),
            } if *i == item => Some(true),
            Structure::ItemsRetired { items, .. } if items.contains(&item) => Some(true),
            _ => None,
        })
        .unwrap_or(false)
}
