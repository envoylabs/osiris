//! What each further seat adds to a phase, worked out from the log
//! alone: for each number of writing seats with a run going, the time
//! the phase spent at that number and the items that merged in it; and
//! for each such seat, its running time and the time an item of the
//! phase it held was handed over and not yet merged. `ris metrics` gives
//! both for a phase ([`of`]), and prints no advice with them.
//!
//! What each word means here, each by a recorded event:
//!
//! - A seat is a writing seat where the log has it claim an item
//!   (`item_claimed`), in any phase: a seat's role is in the
//!   configuration and not in the log, and only a seat that writes may
//!   claim.
//! - A run goes from its `run_started` to the `run_stopped` of its seat
//!   that follows, at that event's `ended_at` where it has one; to the
//!   seat's next `run_started` where no stop is recorded between; and
//!   otherwise to the last event of the log.
//! - A phase's time is from the first to the last event of each of its
//!   openings (`crate::project::phase_spans`), so an open phase is
//!   measured to the last thing recorded and not to the clock.
//! - An item is done and waiting to merge from its `item_done` until the
//!   next event that merges it, refuses its merge, or takes it out of
//!   that state (`item_merged`, `merge_refused`, `item_ready`,
//!   `item_blocked`, `item_claimed`, another `item_done`,
//!   `item_superseded`, `items_retired`). The wait is its holder's: the
//!   seat of the `item_claimed` before the `item_done`.
//! - An item is handed over and not yet merged from the
//!   `item_handed_over` its `item_done` answers, the last one before the
//!   `item_done` with none of the events above between the two, until
//!   the event that ends its wait to merge. `ris done` records the
//!   hand-over before the item's checks run and the `item_done` once
//!   they pass, so this stretch holds the checks and the other does not.
//!   Where the log has no such hand-over, it starts at the `item_done`.
//! - A seat's time tied up is the time, inside the phase's time, in
//!   which an item of the phase it held was handed over and not yet
//!   merged, whether the seat had a run going or not: a seat's session ends when it
//!   hands an item over, so the wait mostly falls while it is not
//!   running. An item of the phase is one whose phase, as the log has
//!   it now (the last of its `item_added` and `item_scoped`), is the
//!   phase; an item of an earlier phase left done adds nothing.
//! - A seat's waiting time, the older figure, is the part of its running
//!   time in which any item it held, of any phase, was waiting to merge,
//!   with no bound on the wait. Since a seat is by design not running
//!   while its item waits, it is nothing for a seat with no stray item
//!   and the whole of its running time for one with such an item; the
//!   time tied up supersedes it, and it is kept with its meaning
//!   unchanged so that what reads it today reads the same.
//!
//! A merge is counted at the number of seats running at the time of its
//! `item_merged`, a run that starts or ends at that very time among
//! them. ris merges a handed-over item with no agent running,
//! so a merge may land in the time of fewer seats than built it.

use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId, PhaseId};

use crate::schema::metrics::{AtSeats, Measure, SeatWaiting};

/// The milliseconds in an hour.
pub(crate) const HOUR_MS: f64 = 3_600_000.0;

/// A stretch of time in milliseconds since the Unix epoch: from `from`
/// up to `to`, which is not part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    from: u64,
    to: u64,
}

impl Span {
    /// The stretch from `from` to `to`, where both times are known (an
    /// event upgraded from the first log format has none) and it has
    /// any length.
    fn known(from: u64, to: u64) -> Option<Span> {
        (from > 0 && from < to).then_some(Span { from, to })
    }

    fn ms(self) -> u64 {
        self.to - self.from
    }

    /// Whether the time `at` is in the stretch or is its end: a run
    /// still going at the last event of the log ends there, and a merge
    /// that is that event was made while it went.
    fn reaches(self, at: u64) -> bool {
        self.from <= at && at <= self.to
    }

    /// Whether all of `other` is in the stretch.
    fn covers(self, other: Span) -> bool {
        self.from <= other.from && other.to <= self.to
    }

    /// The part of the stretch inside `window`, where there is any.
    fn within(self, window: Span) -> Option<Span> {
        Span::known(self.from.max(window.from), self.to.min(window.to))
    }
}

/// A phase's figures: what it did at each number of writing seats
/// running, the fewest first, and each writing seat's running time and
/// time tied up waiting to merge.
#[derive(Clone, Debug, PartialEq)]
pub struct Figures {
    pub by_seats_running: Vec<AtSeats>,
    pub waiting_to_merge: BTreeMap<AgentName, SeatWaiting>,
}

impl Figures {
    /// The time the phase's writing seats had a run going, summed over
    /// the seats.
    pub fn running_ms(&self) -> u64 {
        self.waiting_to_merge
            .values()
            .map(|seat| seat.running_ms)
            .sum()
    }
}

/// The figures of `phase`, from `log`, where `phase_of` gives each
/// item's phase as the log has it now (`Item::phase` of the state the
/// log folds to).
pub fn of(log: &[Event], phase: PhaseId, phase_of: impl Fn(ItemId) -> Option<PhaseId>) -> Figures {
    let windows: Vec<Span> = crate::project::phase_spans(log)
        .into_iter()
        .filter(|(p, _)| *p == phase)
        .filter_map(|(_, events)| {
            let (first, last) = (log[events.clone()].first()?, log[events].last()?);
            Span::known(first.at, last.at)
        })
        .collect();
    let writing = writing_seats(log);
    let running = in_windows(runs(log), &writing, &windows);
    let all_waits = waits(log);
    let waiting = in_windows(
        all_waits
            .iter()
            .filter_map(|w| Some((w.seat.clone(), w.since_done?)))
            .collect(),
        &writing,
        &windows,
    );
    let tied = in_windows(
        all_waits
            .into_iter()
            .filter(|w| phase_of(w.item) == Some(phase))
            .filter_map(|w| Some((w.seat, w.since_hand_over?)))
            .collect(),
        &writing,
        &windows,
    );
    let merges: Vec<u64> = crate::project::during(log, phase)
        .filter(|e| matches!(e.structure, Structure::ItemMerged { .. }))
        .map(|e| e.at)
        .collect();
    let phase_ms = windows.iter().map(|w| w.ms()).sum();
    Figures {
        by_seats_running: by_number(&windows, &running, &merges),
        waiting_to_merge: by_seat(&running, &waiting, &tied, phase_ms),
    }
}

/// The seats `log` has claim an item.
fn writing_seats(log: &[Event]) -> BTreeSet<&AgentName> {
    log.iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemClaimed { agent, .. } => Some(agent),
            _ => None,
        })
        .collect()
}

/// The time of the last event of `log`; 0 for an empty one.
fn end_of(log: &[Event]) -> u64 {
    log.last().map_or(0, |e| e.at)
}

/// Each run `log` records, with its seat and the stretch it went on for.
fn runs(log: &[Event]) -> Vec<(AgentName, Span)> {
    log.iter()
        .enumerate()
        .filter_map(|(o, e)| {
            let Structure::RunStarted { seat, .. } = &e.structure else {
                return None;
            };
            let to = log[o + 1..]
                .iter()
                .find_map(|later| match (&later.structure, later.run_ended()) {
                    (_, Some((s, ended))) if s == seat => Some(ended),
                    (Structure::RunStarted { seat: s, .. }, _) if s == seat => Some(later.at),
                    _ => None,
                })
                .unwrap_or_else(|| end_of(log));
            Some((seat.clone(), Span::known(e.at, to)?))
        })
        .collect()
}

/// An item's wait to merge, of the seat that held it: from its hand-over
/// and from its `item_done`, each to the event that ends the wait, where
/// the stretch has any length.
struct Wait {
    seat: AgentName,
    item: ItemId,
    since_hand_over: Option<Span>,
    since_done: Option<Span>,
}

/// Each wait to merge `log` records, one for each `item_done`.
fn waits(log: &[Event]) -> Vec<Wait> {
    log.iter()
        .enumerate()
        .filter_map(|(o, e)| {
            let Structure::ItemDone { item, .. } = &e.structure else {
                return None;
            };
            let seat = crate::project::claimer(&log[..o], *item)?.clone();
            let to = log[o + 1..]
                .iter()
                .find(|later| ends_wait(&later.structure, *item))
                .map_or_else(|| end_of(log), |later| later.at);
            let handed_over = handed_over_at(&log[..o], *item).unwrap_or(e.at);
            Some(Wait {
                seat,
                item: *item,
                since_hand_over: Span::known(handed_over, to),
                since_done: Span::known(e.at, to),
            })
        })
        .collect()
}

/// The time of the hand-over that the `item_done` of `item` after
/// `before` answers: the last `item_handed_over` of the item in `before`
/// with no event after it that ends a wait of the item, so that a
/// hand-over of an earlier claim, or one whose merge was refused, is not
/// taken. None where the log records no such hand-over.
fn handed_over_at(before: &[Event], item: ItemId) -> Option<u64> {
    before
        .iter()
        .rev()
        .take_while(|e| !ends_wait(&e.structure, item))
        .find_map(|e| match &e.structure {
            Structure::ItemHandedOver { item: i, .. } if *i == item => Some(e.at),
            _ => None,
        })
}

/// Whether the event `s` ends the wait to merge of `item`, done before
/// it.
fn ends_wait(s: &Structure, item: ItemId) -> bool {
    match s {
        Structure::ItemMerged { item: i, .. }
        | Structure::MergeRefused { item: i, .. }
        | Structure::ItemReady { item: i, .. }
        | Structure::ItemBlocked { item: i, .. }
        | Structure::ItemClaimed { item: i, .. }
        | Structure::ItemDone { item: i, .. }
        | Structure::ItemSuperseded { item: i, .. } => *i == item,
        Structure::ItemsRetired { items, .. } => items.contains(&item),
        _ => false,
    }
}

/// The parts of the `spans` of the `writing` seats that are inside any
/// of `windows`.
fn in_windows(
    spans: Vec<(AgentName, Span)>,
    writing: &BTreeSet<&AgentName>,
    windows: &[Span],
) -> Vec<(AgentName, Span)> {
    spans
        .into_iter()
        .filter(|(seat, _)| writing.contains(seat))
        .flat_map(|(seat, span)| {
            windows
                .iter()
                .filter_map(|w| span.within(*w))
                .map(|part| (seat.clone(), part))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The stretches between each two neighbouring ends of `spans`, in
/// order: within one of them, each of `spans` either covers it whole or
/// does not touch it.
fn stretches(spans: impl Iterator<Item = Span>) -> Vec<Span> {
    spans
        .flat_map(|s| [s.from, s.to])
        .sorted_unstable()
        .dedup()
        .tuple_windows()
        .map(|(from, to)| Span { from, to })
        .collect()
}

/// A number to a hundredth.
pub(crate) fn hundredths(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

/// What the phase whose time is `windows` did at each number of seats
/// `running`, the fewest first, its items having merged at the times
/// `merges`.
fn by_number(windows: &[Span], running: &[(AgentName, Span)], merges: &[u64]) -> Vec<AtSeats> {
    let seats_where = |is: &dyn Fn(Span) -> bool| {
        running
            .iter()
            .filter(|(_, s)| is(*s))
            .map(|(seat, _)| seat)
            .unique()
            .count()
    };
    let ends = windows
        .iter()
        .chain(running.iter().map(|(_, s)| s))
        .copied();
    let spent: BTreeMap<usize, u64> = stretches(ends)
        .into_iter()
        .filter(|stretch| windows.iter().any(|w| w.covers(*stretch)))
        .map(|stretch| (seats_where(&|s| s.covers(stretch)), stretch.ms()))
        .into_grouping_map()
        .sum()
        .into_iter()
        .collect();
    let merged: BTreeMap<usize, usize> = merges
        .iter()
        .map(|at| seats_where(&|s| s.reaches(*at)))
        .counts()
        .into_iter()
        .collect();
    spent
        .keys()
        .chain(merged.keys())
        .copied()
        .sorted_unstable()
        .dedup()
        .map(|seats| {
            let ms = spent.get(&seats).copied().unwrap_or(0);
            let merged = merged.get(&seats).copied().unwrap_or(0);
            AtSeats {
                seats,
                ms,
                merged,
                merged_per_hour: if ms == 0 {
                    Measure::unknown("no time was spent at this number of seats")
                } else {
                    Measure::Known(hundredths(merged as f64 / (ms as f64 / HOUR_MS)))
                },
            }
        })
        .collect()
}

/// For each seat of `running` or of `tied`: the time it ran; how much of
/// that it spent in one of its stretches of `waiting`; and the time of
/// its stretches of `tied`, with its share of `phase_ms`, the phase's
/// time.
fn by_seat(
    running: &[(AgentName, Span)],
    waiting: &[(AgentName, Span)],
    tied: &[(AgentName, Span)],
    phase_ms: u64,
) -> BTreeMap<AgentName, SeatWaiting> {
    let of = |spans: &[(AgentName, Span)], seat: &AgentName| -> Vec<Span> {
        spans
            .iter()
            .filter(|(s, _)| s == seat)
            .map(|(_, span)| *span)
            .collect()
    };
    running
        .iter()
        .chain(tied)
        .map(|(seat, _)| seat)
        .unique()
        .map(|seat| {
            let (runs, waits) = (of(running, seat), of(waiting, seat));
            let running_ms = covered_ms(&[&runs]);
            let waiting_ms = covered_ms(&[&runs, &waits]);
            let tied_up_ms = covered_ms(&[&of(tied, seat)]);
            let share_of = |part: u64, whole: u64| {
                if whole == 0 {
                    0.0
                } else {
                    hundredths(part as f64 / whole as f64)
                }
            };
            (
                seat.clone(),
                SeatWaiting {
                    running_ms,
                    waiting_ms,
                    share: share_of(waiting_ms, running_ms),
                    tied_up_ms,
                    tied_up_share: share_of(tied_up_ms, phase_ms),
                },
            )
        })
        .collect()
}

/// The time covered by at least one span of each of `sets` at once:
/// with one set, the time any of its spans covers, overlaps counted
/// once.
fn covered_ms(sets: &[&[Span]]) -> u64 {
    let in_any = |stretch: Span, spans: &[Span]| spans.iter().any(|s| s.covers(stretch));
    stretches(sets.iter().flat_map(|set| set.iter()).copied())
        .into_iter()
        .filter(|stretch| sets.iter().all(|set| in_any(*stretch, set)))
        .map(|s| s.ms())
        .sum()
}

#[cfg(test)]
#[path = "tests/seats_running.rs"]
mod tests;
