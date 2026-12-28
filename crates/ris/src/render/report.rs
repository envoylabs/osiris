//! `ris report`: the phase as the person reads it, and its tally.

use std::collections::BTreeMap;

use ris_core::command::report_hash;
use ris_core::event::{Event, Structure};
use ris_core::ids::{Hash, ItemId, PhaseId};
use ris_core::primitives::{Decision, DecisionClass, DecisionState, Item, ItemState, PhaseState};
use ris_core::state::State;
use schemars::JsonSchema;
use serde::Serialize;

use super::{
    Output, Scope, ahead_of_the_person, branch_line, decision_block, decision_json, decision_line,
    item_json, item_line, phase_head, phase_line, state_counts,
};
use crate::project::{Loaded, phase_spans};
use crate::schema;
use crate::style::Styling;

/// `ris report`: the phase as the person reads it. Substantive
/// decisions in full, mechanical ones one line each, items by state,
/// and the chain head.
pub fn report(l: &Loaded, styling: Styling) -> Output {
    let (text, data) = report_data(l, styling);
    Output::of(text, &data)
}

/// The report as text and as data, for a command that carries it
/// inside its own (`ris phase close`).
pub fn report_data(l: &Loaded, styling: Styling) -> (String, schema::Report) {
    report_in(l, Scope::All, styling)
}

/// The report with its items and decisions limited to `scope`. Under
/// [`Scope::All`] it lists the latest phase's items and every item
/// still in motion from earlier ones, and every decision.
pub(super) fn report_in(l: &Loaded, scope: Scope, styling: Styling) -> (String, schema::Report) {
    let Some((_, phase)) = l.state.phases.last() else {
        return (
            "no phase yet".to_owned(),
            schema::Report::NoPhase { phase: () },
        );
    };
    let items: Vec<&Item> = l
        .state
        .items
        .values()
        // A retired item is out of the work: counted below, never listed.
        .filter(|i| {
            scope.item(i)
                && (!i.state.is_settled()
                    || (i.phase == Some(phase.id) && !matches!(i.state, ItemState::Retired { .. })))
        })
        .collect();
    let (substantive, mechanical): (Vec<&Decision>, Vec<&Decision>) = l
        .state
        .decisions
        .values()
        .filter(|d| scope.decision(l, d))
        .partition(|d| d.class == DecisionClass::Substantive);
    let spot_check = crate::spot::totals(l, phase.id)
        .map(|(places, items)| schema::SpotTotals { places, items });
    let spot_line = spot_check
        .as_ref()
        .map(|t| super::spot_line(t.places, t.items))
        .unwrap_or_default();
    let items_part = format!(
        "items: {}\n{}",
        state_counts(l, items.iter().copied()),
        items
            .iter()
            .map(|i| format!("  {}\n", item_line(l, i, styling)))
            .collect::<String>()
    );
    let open = matches!(phase.state, PhaseState::Open);
    let t = tally(l, phase.id);
    let tally_line = tally_line(phase.id, &t, open);
    let outside = l
        .state
        .decisions
        .values()
        .filter(|d| scope.decision(l, d))
        .filter(
            |d| matches!(&d.state, DecisionState::Taken { chosen, .. } if d.is_own_answer(*chosen)),
        )
        .count();
    let substantive_part = section(
        styling,
        &format!("substantive decisions ({outside} answered outside the offered options):"),
        substantive.iter().flat_map(|d| {
            decision_block(l, d, styling)
                .lines()
                .map(|line| format!("  {line}\n"))
                .collect::<Vec<_>>()
        }),
    );
    let mechanical_part = section(
        styling,
        "mechanical decisions (check the class):",
        mechanical
            .iter()
            .map(|d| format!("  {}\n", decision_line(l, d))),
    );
    let failed: Vec<String> = items
        .iter()
        .flat_map(|i| {
            i.check_runs
                .iter()
                .filter(|r| !r.passed)
                .map(move |r| format!("  {} {} failed ({})", i.id, r.check, r.evidence))
        })
        .collect();
    let failed_part = section(
        styling,
        "failed checks:",
        failed.iter().map(|line| format!("{line}\n")),
    );
    // The report's hash is taken over the previous report and the log
    // head, never over this rendering, so removing text later does not
    // break the chain of reports.
    let report_hash = match phase.state {
        PhaseState::Closed { report } => report,
        PhaseState::Open => report_hash(&l.state.last_report, &l.state.head),
    };
    let finished: Vec<&&Item> = items
        .iter()
        .filter(|i| matches!(i.state, ItemState::Done { .. } | ItemState::Merged { .. }))
        .collect();
    let audited = finished.iter().filter(|i| !i.audited_by.is_empty()).count();
    let ahead = ahead_of_the_person(l);
    let ahead_part = section(
        styling,
        "merged ahead of the person:",
        ahead.iter().map(|(item, action)| {
            format!(
                "  {item} merged before {action} was done: {}\n",
                l.text(l.state.actions[action].at, "what")
            )
        }),
    );
    let audited_line = format!("audited: {audited} of {} done or merged\n", finished.len());
    let retired = l
        .state
        .items
        .values()
        .filter(|i| matches!(i.state, ItemState::Retired { .. }))
        .count();
    let retired_line = if retired > 0 {
        format!(
            "retired: {retired} item{}, out of the work for good\n",
            if retired == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };
    let tail = format!(
        "messages: {}\nlog: {} events, head {}\nreport: {}{}\nprevious report: {}",
        l.state.messages.len(),
        l.state.len,
        l.state.head,
        report_hash,
        if matches!(phase.state, PhaseState::Open) {
            " (if closed now)"
        } else {
            ""
        },
        previous_report(l, phase.id)
    );
    // The tally straight under the phase's own line, so how the phase
    // grows against how it merges is read before the lists.
    let s = [
        phase_line(l, phase),
        tally_line,
        spot_line,
        branch_line(l, phase),
        items_part,
        substantive_part,
        mechanical_part,
        failed_part,
        ahead_part,
        audited_line,
        retired_line,
        tail,
    ]
    .concat();
    (
        s,
        schema::Report::Phase(Box::new(schema::PhaseReport {
            spot_check,
            phase: phase_head(l, phase),
            items: items.iter().map(|i| item_json(l, i)).collect(),
            tally: t,
            substantive: substantive.iter().map(|d| decision_json(l, d)).collect(),
            mechanical: mechanical.iter().map(|d| decision_json(l, d)).collect(),
            messages: l.state.messages.len(),
            answered_outside_options: outside,
            merged_ahead: ahead
                .iter()
                .map(|(item, action)| schema::MergedAhead {
                    item: *item,
                    action: *action,
                })
                .collect(),
            retired,
            log: schema::LogHead {
                len: l.state.len,
                head: l.state.head,
            },
            report: report_hash,
            previous_report: previous_report(l, phase.id),
        })),
    )
}

/// What a phase came to: the items it opened with, the items planned
/// in it, the merges made while it was open (an item carried in from an
/// earlier phase counts where it merged), and the items left unsettled,
/// neither merged, superseded nor retired, which the next phase
/// inherits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Tally {
    /// The items tagged for the phase before it opened that it opened
    /// with: those `ris phase open` brought in, not those it moved on.
    pub opened_with: usize,
    /// The items added while the phase was open, wherever each was
    /// tagged for.
    pub planned: usize,
    /// Those of `planned` added to the phase itself: not added with a
    /// tag for another phase or for the backlog.
    pub added_to_phase: usize,
    pub merged: usize,
    /// The items tagged for the phase that are neither merged,
    /// superseded nor retired: as they stand for the open phase, and as
    /// its close found them for a closed one.
    pub in_the_work: usize,
    /// The items added in any phase up to this one, or with no phase
    /// open before it closed, that are neither merged, superseded nor
    /// retired, the backlog included: for the open phase, what would
    /// carry over if it closed now. A wider set than `in_the_work`.
    pub carried_over: usize,
}

#[cfg(test)]
#[path = "tests/report.rs"]
mod tests;

/// The line of `phase`'s tally, as `ris report` prints it; `open` is
/// whether the phase is open, when what it carries over is not settled
/// yet. The two last counts are over different sets, and the line says
/// which: the phase's own items for the first, the backlog included for
/// the second.
pub fn tally_line(phase: PhaseId, t: &Tally, open: bool) -> String {
    format!(
        "{phase}: opened with {}, {} planned, {} of them added to it, {} merged, {} of its own still in the work, {} {}, the backlog included\n",
        t.opened_with,
        t.planned,
        t.added_to_phase,
        t.merged,
        t.in_the_work,
        t.carried_over,
        if open {
            "carry over if closed now"
        } else {
            "carried over"
        }
    )
}

/// The state of the work at two places in a phase's life.
struct Stood {
    /// Just before the phase opened.
    before_open: State,
    /// Just before the phase closed, or as the log ends while it is open.
    at_end: State,
}

/// The state as each place of `at` in `log` found it, the fold of the
/// events before the place; the places ascend, so the log is folded
/// once. None where the log does not fold.
fn states_at(log: &[Event], at: &[usize]) -> Option<Vec<State>> {
    at.iter()
        .try_fold(
            (State::default(), 0, Vec::new()),
            |(state, from, found): (State, usize, Vec<State>), n| {
                let state = state.after(&log[from..*n]).ok()?;
                let found = found.into_iter().chain([state.clone()]).collect();
                Some((state, *n, found))
            },
        )
        .map(|(_, _, found)| found)
}

/// How the work stood before each phase of the log opened and as it
/// ended, by phase, from the phases' bounds (`phase_spans`).
fn stood(l: &Loaded) -> BTreeMap<PhaseId, Stood> {
    let spans = phase_spans(&l.log);
    let places: Vec<usize> = spans
        .iter()
        .flat_map(|(_, span)| {
            let closed = matches!(l.log[span.end - 1].structure, Structure::PhaseClosed { .. });
            [span.start, span.end - usize::from(closed)]
        })
        .collect();
    let states = states_at(&l.log, &places).unwrap_or_default();
    spans
        .iter()
        .zip(states.as_chunks::<2>().0)
        .map(|((phase, _), [before_open, at_end])| {
            (
                *phase,
                Stood {
                    before_open: before_open.clone(),
                    at_end: at_end.clone(),
                },
            )
        })
        .collect()
}

/// The tally of every phase the log has, by phase.
pub fn tallies(l: &Loaded) -> BTreeMap<PhaseId, Tally> {
    stood(l)
        .iter()
        .map(|(phase, stood)| (*phase, tally_of(l, *phase, stood)))
        .collect()
}

/// The tally of `phase`; every count zero for a phase the log does not
/// have.
pub fn tally(l: &Loaded, phase: PhaseId) -> Tally {
    tallies(l).get(&phase).copied().unwrap_or_default()
}

/// The items added to `phase` itself while it was open, in the order
/// they were added: each `ItemAdded` event the phase holds that is not
/// followed at once by the harness's own tag of the item for somewhere
/// else, which is how an add with a tag for another phase or for the
/// backlog is written.
pub fn added_to(l: &Loaded, phase: PhaseId) -> Vec<ItemId> {
    phase_spans(&l.log)
        .into_iter()
        .filter(|(p, _)| *p == phase)
        .flat_map(|(_, span)| span)
        .filter_map(|n| match &l.log[n].structure {
            Structure::ItemAdded {
                item,
                phase: Some(p),
                ..
            } if *p == phase && !tagged_elsewhere(l.log.get(n + 1), *item) => Some(*item),
            _ => None,
        })
        .collect()
}

/// Whether `next`, the event after an item's add, is the harness's tag
/// of `item` that an add with a tag writes.
fn tagged_elsewhere(next: Option<&Event>, item: ItemId) -> bool {
    matches!(
        next.map(|e| &e.structure),
        Some(Structure::ItemScoped { item: i, by: None, .. }) if *i == item
    )
}

/// The tally of `phase`, from the log and how the work `stood`: its
/// merges are the `ItemMerged` events between its opening and its close
/// (or the head, while open).
fn tally_of(l: &Loaded, phase: PhaseId, stood: &Stood) -> Tally {
    let opened = l.state.phases.get(&phase).map_or(u64::MAX, |p| p.at);
    let closed = l
        .log
        .iter()
        .find_map(|e| match e.structure {
            Structure::PhaseClosed { phase: p, .. } if p == phase => Some(e.seq),
            _ => None,
        })
        .unwrap_or(u64::MAX);
    let merged = l
        .log
        .iter()
        .filter(|e| e.seq > opened && e.seq < closed)
        .filter(|e| matches!(e.structure, Structure::ItemMerged { .. }))
        .count();
    // By the phase each item was added in, which never changes, so a
    // closed phase's tally stays what it was when an item it left is
    // later tagged for another phase. An item added with no phase open
    // is planned in none, and counts as carried over by each phase
    // that closed after it was added, as one added in a phase does.
    let items = l.state.items.values().filter(|i| match i.added_in {
        Some(added_in) => added_in <= phase,
        None => i.at < closed,
    });
    let (planned, carried_over) = items.fold((0, 0), |(planned, carried_over), i| {
        let unsettled = !i.state.is_settled();
        (
            planned + usize::from(i.added_in == Some(phase)),
            carried_over + usize::from(unsettled),
        )
    });
    Tally {
        opened_with: opened_with(l, phase, &stood.before_open),
        planned,
        added_to_phase: added_to(l, phase).len(),
        merged,
        in_the_work: stood
            .at_end
            .tagged(phase)
            .filter(|i| !i.state.is_settled())
            .count(),
        carried_over,
    }
}

/// How many items `phase` opened with: those tagged for it, and not
/// superseded, in `before`, the state just before its `PhaseOpened`
/// event, which is what `ris phase open` reads, less those whose tag the open moved
/// on to the next phase. The open writes those moves straight after
/// its `PhaseOpened` event, and it moves every tagged item or none, so
/// the open moved them on only when the run of `ItemScoped` events
/// there moves every tagged item to the next phase. A shorter run is
/// the person retagging some of them afterwards, which does not change
/// what the phase opened with. The log does not mark which events an
/// open wrote, so the person retagging every one of them, one command
/// each with nothing between, reads as a move-on. Zero for a phase not
/// opened.
fn opened_with(l: &Loaded, phase: PhaseId, before: &State) -> usize {
    let Some(opened) = l.state.phases.get(&phase).map(|p| p.at) else {
        return 0;
    };
    let at = l.log.partition_point(|e| e.seq < opened);
    let tagged: std::collections::BTreeSet<_> = before.tagged(phase).map(|i| i.id).collect();
    let next = Some(PhaseId(phase.0.saturating_add(1)));
    // The run of moves straight after the open, each of a tagged item to
    // the next phase; a second move of an item ends it.
    let moves: Vec<ItemId> = l
        .log
        .iter()
        .skip(at + 1)
        .map_while(|e| match &e.structure {
            Structure::ItemScoped {
                item, phase: to, ..
            } if *to == next && tagged.contains(item) => Some(*item),
            _ => None,
        })
        .collect();
    let moved = (0..moves.len())
        .take_while(|n| !moves[..*n].contains(&moves[*n]))
        .count();
    if moved == tagged.len() {
        0
    } else {
        tagged.len()
    }
}

/// A titled part of the report: its heading on a line of its own, then
/// `lines`, each ending in a newline; nothing where there are no lines.
fn section(styling: Styling, title: &str, lines: impl Iterator<Item = String>) -> String {
    super::listed(&format!("{}\n", styling.heading(title)), lines)
}

/// The report hash of the phase closed before `phase`, or zero.
fn previous_report(l: &Loaded, phase: PhaseId) -> Hash {
    l.state
        .phases
        .values()
        .filter(|p| p.id < phase)
        .filter_map(|p| match p.state {
            PhaseState::Closed { report } => Some(report),
            PhaseState::Open => None,
        })
        .next_back()
        .unwrap_or(Hash::ZERO)
}
