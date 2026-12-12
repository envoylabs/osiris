//! The Backlog view's document: the items outside the open phase, for
//! the window's page to draw. Every item that has no phase or is tagged
//! for a phase not yet open, and is not merged, retired or superseded,
//! grouped by that phase and drawn as `ris summary` draws a tree, by the
//! same code ([`crate::graph::Graph`]). Built from the loaded log alone,
//! with no call to git.

use std::collections::BTreeMap;

use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{Item, ItemState};

use super::progress::{goal_start, waits_on};
use super::shown_state;
use crate::graph::Graph;
use crate::project::Loaded;
use crate::schema;

/// The items outside the open phase as `l` has them, built at
/// `built_at` (milliseconds since the Unix epoch). No look has failed
/// for a document just built.
pub fn backlog(l: &Loaded, built_at: u64) -> schema::Backlog {
    let open = l.state.open_phase().map(|p| p.id);
    let waiting: Vec<&Item> = l.state.items.values().filter(|i| outside(l, i)).collect();
    schema::Backlog {
        open,
        line: line(open, &waiting),
        items: waiting.iter().map(|i| backlog_item(l, i, open)).collect(),
        groups: groups(l, &waiting),
        built_at,
        stale_after_seconds: crate::progress::STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// Whether `i` waits outside the open phase: it has no phase, or one
/// not yet opened, and it is not merged, retired or superseded.
fn outside(l: &Loaded, i: &Item) -> bool {
    let unopened = match i.phase {
        None => true,
        Some(p) => l.state.takes_items(p) && l.state.open_phase().is_none_or(|o| o.id != p),
    };
    unopened
        && !matches!(
            i.state,
            ItemState::Merged { .. } | ItemState::Retired { .. } | ItemState::Superseded { .. }
        )
}

/// What the view says at its top: how many items wait outside the open
/// phase, and how they divide between phases not yet open and none.
fn line(open: Option<PhaseId>, waiting: &[&Item]) -> String {
    let tagged = waiting.iter().filter(|i| i.phase.is_some()).count();
    let none = waiting.len() - tagged;
    let outside = match open {
        Some(p) => format!("outside the open phase, {p}"),
        None => "with no phase open".to_owned(),
    };
    if waiting.is_empty() {
        return format!("no items {outside}");
    }
    format!(
        "{} item(s) {outside}: {tagged} tagged for a phase not yet open, {none} in no phase",
        waiting.len()
    )
}

/// An item as the view lists it; `open` is the phase it is brought into.
fn backlog_item(l: &Loaded, i: &Item, open: Option<PhaseId>) -> schema::BacklogItem {
    let goal = l.text(i.at, "goal");
    schema::BacklogItem {
        id: i.id,
        phase: i.phase,
        goal_start: goal_start(goal),
        goal: goal.to_owned(),
        state: shown_state(l, i),
        waits_on: waits_on(l, i),
        depends_on: i.depends_on.iter().map(|d| l.state.current(*d)).collect(),
        bring_in: open.map(|_| format!("ris item bring-in {}", i.id)),
    }
}

/// The items by the phase they wait for, later phases in order and then
/// none, each drawn as the summary's tree of those items.
fn groups(l: &Loaded, waiting: &[&Item]) -> Vec<schema::BacklogGroup> {
    let mut by_phase: BTreeMap<PhaseId, Vec<ItemId>> = BTreeMap::new();
    let mut none = Vec::new();
    for i in waiting {
        match i.phase {
            Some(p) => by_phase.entry(p).or_default().push(i.id),
            None => none.push(i.id),
        }
    }
    let mut out: Vec<(Option<PhaseId>, Vec<ItemId>)> = by_phase
        .into_iter()
        .map(|(p, items)| (Some(p), items))
        .collect();
    if !none.is_empty() {
        out.push((None, none));
    }
    out.into_iter()
        .map(|(phase, items)| schema::BacklogGroup {
            phase,
            lines: Graph::of_items(l, items)
                .rows()
                .into_iter()
                .map(|r| schema::TreeLine {
                    id: r.node.to_string(),
                    branch: r.branch,
                    above: r.above,
                })
                .collect(),
        })
        .collect()
}
