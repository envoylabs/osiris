//! How a phase grew against how it merged, and the rework its items
//! brought after them: what `ris metrics` gives for a phase beside its
//! other measurements, and what the window's Progress view lists for
//! every phase, so one phase can be read against another. Each count is
//! taken from the log's events and the links items were added with,
//! never from an item's text.

use std::collections::BTreeMap;

use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{Item, ItemState};

use super::report::{Tally, added_to, tallies};
use crate::project::Loaded;
use crate::schema;
use crate::schema::metrics::{Growth, Measure};

#[cfg(test)]
#[path = "tests/growth.rs"]
mod tests;

/// The growth of `phase`, whose tally is `tally`.
pub fn growth(l: &Loaded, phase: PhaseId, tally: Tally) -> Growth {
    let items: Vec<&Item> = l
        .state
        .items
        .values()
        .filter(|i| i.phase == Some(phase))
        .collect();
    let reworks = items
        .iter()
        .map(|i| l.state.reworked_by(i.id).len())
        .sum::<usize>();
    let merged = items
        .iter()
        .filter(|i| matches!(i.state, ItemState::Merged { .. }))
        .count();
    Growth {
        tally,
        merged_per_opened_with: for_each(
            tally.merged,
            tally.opened_with,
            "the phase opened with no items",
        ),
        reworks,
        reworks_per_merged: for_each(reworks, merged, "no item of the phase has merged"),
        longest_rework_chain: items
            .iter()
            .filter(|i| !l.state.reworked_by(i.id).is_empty())
            .map(|i| chain(l, i.id))
            .max()
            .unwrap_or(0),
        added_unlinked: added_to(l, phase)
            .iter()
            .map(|id| &l.state.items[id])
            .filter(|i| i.reworks.is_none() && i.depends_on.is_empty())
            .count(),
    }
}

/// `count` for each of `of`; not known, for the reason `none`, where
/// `of` is zero.
fn for_each(count: usize, of: usize, none: &str) -> Measure<f64> {
    match of {
        0 => Measure::unknown(none),
        _ => Measure::Known(count as f64 / of as f64),
    }
}

/// The items in the longest chain of reworks from `item` on, `item`
/// among them. A rework names an item that has merged, which was added
/// before it, so no chain comes back to where it began.
fn chain(l: &Loaded, item: ItemId) -> usize {
    1 + l
        .state
        .reworked_by(item)
        .iter()
        .map(|by| chain(l, *by))
        .max()
        .unwrap_or(0)
}

/// The growth of every phase the log has, by phase.
pub fn every(l: &Loaded) -> BTreeMap<PhaseId, Growth> {
    tallies(l)
        .into_iter()
        .map(|(phase, tally)| (phase, growth(l, phase, tally)))
        .collect()
}

/// The Progress view's rows: every phase the log has with its growth,
/// the newest first, so the open phase, where there is one, is the first.
pub fn rows(l: &Loaded) -> Vec<schema::PhaseGrowth> {
    let growth = every(l);
    l.state
        .phases
        .values()
        .rev()
        .filter_map(|p| {
            Some(schema::PhaseGrowth {
                phase: super::phase_head(l, p),
                growth: growth.get(&p.id)?.clone(),
            })
        })
        .collect()
}
