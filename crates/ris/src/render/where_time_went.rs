//! Where the time of a phase's items went between their adding and
//! their merge, and how full the line of merges was. Worked out from the
//! events the log records for them, by kind and by the ids they carry:
//! `item_added`, `item_claimed`, `item_handed_over`, `item_done`,
//! `merge_asked`, `check_started` and `check_ran`, `merge_refused`,
//! `merge_left` and `item_merged`, within the phase's openings. A turn
//! is read from the line of merges as `crate::merge_line` keeps it.

use std::collections::{BTreeSet, HashMap};

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{CheckId, ItemId};
use ris_core::primitives::{CheckStage, MergeReason};

use super::{elapsed, median, name};
use crate::merge_line::{self, Line};
use crate::schema::metrics::{CheckTimes, LineUse, Measure, StepTimes, WhereTimeWent};

#[cfg(test)]
#[path = "tests/where_time_went.rs"]
mod tests;

/// A merge's turn at the head of the line, as the log records it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Turn {
    item: ItemId,
    /// When its merge was asked for.
    asked: u64,
    /// When it came to the head of the line.
    began: u64,
    /// When it left the line, and how.
    ended: u64,
    end: TurnEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TurnEnd {
    Merged,
    Refused(MergeReason),
    Left,
}

/// How a merge leaves the line by `s`, if `s` is a record of that.
fn turn_end(s: &Structure) -> Option<TurnEnd> {
    match s {
        Structure::ItemMerged { .. } => Some(TurnEnd::Merged),
        Structure::MergeRefused { reason, .. } => Some(TurnEnd::Refused(*reason)),
        Structure::MergeLeft { .. } => Some(TurnEnd::Left),
        _ => None,
    }
}

/// Every turn `log` records as ended, oldest first: a merge at the head
/// of the line when an event takes it out of the line. Each step holds
/// how many events were read, the line after them, and the turn the last
/// of them ended.
fn turns(log: &[Event]) -> Vec<Turn> {
    std::iter::successors(Some((0, Line::default(), None)), |(read, line, _)| {
        log.get(*read).map(|e| {
            let after = merge_line::next(line.clone(), e.at, &e.structure);
            let ended = line
                .asked
                .first()
                .filter(|h| merge_line::place(&after, h.item).is_none())
                .zip(turn_end(&e.structure))
                .map(|(h, end)| Turn {
                    item: h.item,
                    asked: h.at,
                    began: line.turn_since,
                    ended: e.at,
                    end,
                });
            (read + 1, after, ended)
        })
    })
    .filter_map(|(_, _, ended)| ended)
    .collect()
}

/// Where the time of `items`, the items tagged for a phase whose events
/// are `during`, went; `log` is the whole log.
pub(super) fn where_time_went(
    log: &[Event],
    during: &[&Event],
    items: &BTreeSet<ItemId>,
) -> WhereTimeWent {
    let all_turns = turns(log);
    let turns: Vec<&Turn> = all_turns
        .iter()
        .filter(|t| items.contains(&t.item))
        .collect();
    let by_item = by_item(log, items);
    let of_items: Vec<&[&Event]> = items
        .iter()
        .map(|i| by_item.get(i).map_or(&[][..], Vec::as_slice))
        .collect();
    let attempts: Vec<Vec<Attempt>> = of_items.iter().map(|of| attempts(of)).collect();
    // How many times each item handed over at least once was.
    let hand_overs: Vec<usize> = attempts.iter().map(Vec::len).filter(|n| *n > 0).collect();
    let checks = check_runs(log, items);
    let started_recorded = !checks.is_empty() || !checks_ran(log, items);
    WhereTimeWent {
        hand_overs: hand_overs.iter().sum(),
        items_handed_over: hand_overs.len(),
        items_handed_over_again: hand_overs.iter().filter(|n| **n > 1).count(),
        added_to_claimed: step(
            of_items.iter().map(|of| added_to_claimed(of)),
            "no item of the phase was claimed",
        ),
        claimed_to_handed_over: step(
            attempts.iter().flatten().map(claimed_to_handed_over),
            "no item of the phase was handed over",
        ),
        handed_over_to_checks_passed: step(
            attempts.iter().flatten().map(handed_over_to_checks_passed),
            "no item of the phase was handed over",
        ),
        asked_to_turn: step(
            turns
                .iter()
                .map(|t| known(elapsed(Some(t.asked), Some(t.began), ""))),
            "no merge of the phase's items has had its turn",
        ),
        turn: step(
            turns
                .iter()
                .map(|t| known(elapsed(Some(t.began), Some(t.ended), ""))),
            "no merge of the phase's items has had its turn",
        ),
        turns: turns.len(),
        turns_merged: turns.iter().filter(|t| t.end == TurnEnd::Merged).count(),
        turns_refused: turns
            .iter()
            .filter_map(|t| match t.end {
                TurnEnd::Refused(reason) => Some(name(&reason)),
                _ => None,
            })
            .counts()
            .into_iter()
            .collect(),
        turns_left: turns.iter().filter(|t| t.end == TurnEnd::Left).count(),
        turns_rechecked: if started_recorded {
            Measure::Known(turns.iter().filter(|t| rechecked(&checks, t)).count())
        } else {
            Measure::unknown(NO_CHECK_STARTED)
        },
        checks: if started_recorded {
            Measure::Known(check_times(&checks))
        } else {
            Measure::unknown(NO_CHECK_STARTED)
        },
        line: line_use(during, &all_turns),
    }
}

/// Why a check's time is not known on a log written before ris recorded
/// when a check starts.
const NO_CHECK_STARTED: &str =
    "the log records no check_started for the checks that ran on the phase's items";

/// One time a step was taken: how long it took, or why it is not
/// measured.
type Taken = Result<u64, &'static str>;

/// A measure as a step's time: its value, or that no event time
/// measures it.
fn known(m: Measure<u64>) -> Taken {
    match m {
        Measure::Known(n) => Ok(n),
        Measure::Unknown { .. } => Err("no_time"),
    }
}

/// A step over the times it was `taken`: not known as `none` where none
/// is measured.
fn step(taken: impl Iterator<Item = Taken>, none: &str) -> StepTimes {
    let (kept, left): (Vec<u64>, Vec<&str>) = taken.partition_result();
    StepTimes {
        measured: kept.len(),
        median_ms: median(&kept).map_or_else(|| Measure::unknown(none), Measure::Known),
        total_ms: if kept.is_empty() {
            Measure::unknown(none)
        } else {
            Measure::Known(kept.iter().sum())
        },
        left_out: left
            .into_iter()
            .map(str::to_owned)
            .counts()
            .into_iter()
            .collect(),
    }
}

/// The events of `log` the steps read, for each of `items` they record
/// something of, each item's oldest first: one reading of the log for
/// every item.
fn by_item<'a>(log: &'a [Event], items: &BTreeSet<ItemId>) -> HashMap<ItemId, Vec<&'a Event>> {
    log.iter()
        .filter_map(|e| {
            about(&e.structure)
                .filter(|i| items.contains(i))
                .map(|i| (i, e))
        })
        .into_group_map()
}

/// From an item's adding to its first claim, among `of_item`, the events
/// of the item.
fn added_to_claimed(of_item: &[&Event]) -> Taken {
    let added = of_item
        .iter()
        .find(|e| matches!(e.structure, Structure::ItemAdded { .. }));
    let claimed = of_item
        .iter()
        .find(|e| matches!(e.structure, Structure::ItemClaimed { .. }));
    match (added, claimed) {
        (_, None) => Err("not_claimed"),
        (added, Some(c)) => known(elapsed(added.map(|a| a.at), Some(c.at), "")),
    }
}

/// One of an item's hand-overs, with the events of the item between it
/// and the one before it (`before`) and between it and the one after it
/// (`after`), each oldest first.
struct Attempt<'a> {
    at: u64,
    before: Vec<&'a Event>,
    after: Vec<&'a Event>,
}

/// An item's hand-overs as [`Attempt`]s, oldest first, from `of_item`,
/// the events of the item.
fn attempts<'a>(of_item: &[&'a Event]) -> Vec<Attempt<'a>> {
    let handed: Vec<&Event> = of_item
        .iter()
        .filter(|e| matches!(e.structure, Structure::ItemHandedOver { .. }))
        .copied()
        .collect();
    let between = |from: u64, to: u64| -> Vec<&'a Event> {
        of_item
            .iter()
            .filter(|e| e.seq > from && e.seq < to)
            .copied()
            .collect()
    };
    handed
        .iter()
        .enumerate()
        .map(|(n, h)| Attempt {
            at: h.at,
            before: between(n.checked_sub(1).map_or(0, |p| handed[p].seq), h.seq),
            after: between(h.seq, handed.get(n + 1).map_or(u64::MAX, |next| next.seq)),
        })
        .collect()
}

/// The item an event of a step records something of, for the kinds the
/// steps read: its adding, its hand-overs, and what happens between them.
fn about(s: &Structure) -> Option<ItemId> {
    match s {
        Structure::ItemAdded { item, .. }
        | Structure::ItemClaimed { item, .. }
        | Structure::ItemHandedOver { item, .. }
        | Structure::ItemDone { item, .. }
        | Structure::CheckRan { item, .. }
        | Structure::MergeRefused { item, .. }
        | Structure::MergeLeft { item } => Some(*item),
        _ => None,
    }
}

/// Whether `s` gives an item back to its seat to build again: its claim,
/// a check that failed, or its merge refused or gone.
fn gives_back(s: &Structure) -> bool {
    matches!(
        s,
        Structure::ItemClaimed { .. }
            | Structure::CheckRan { passed: false, .. }
            | Structure::MergeRefused { .. }
            | Structure::MergeLeft { .. }
    )
}

/// From what last gave an item to its seat to build before the hand-over
/// `a` (its claim, or the failure of the hand-over before) to the
/// hand-over.
fn claimed_to_handed_over(a: &Attempt) -> Taken {
    match a.before.iter().rev().find(|e| gives_back(&e.structure)) {
        Some(from) => known(elapsed(Some(from.at), Some(a.at), "")),
        None => Err("no_claim_or_failure_before_it"),
    }
}

/// From the hand-over `a` to the item's checks passed on the commit
/// handed over (`item_done`).
fn handed_over_to_checks_passed(a: &Attempt) -> Taken {
    let failed = a
        .after
        .iter()
        .position(|e| matches!(e.structure, Structure::CheckRan { passed: false, .. }));
    let done = a
        .after
        .iter()
        .position(|e| matches!(e.structure, Structure::ItemDone { .. }));
    match (done, failed) {
        (Some(d), f) if f.is_none_or(|f| d < f) => {
            known(elapsed(Some(a.at), Some(a.after[d].at), ""))
        }
        (_, Some(_)) => Err("check_failed"),
        _ => Err("no_item_done"),
    }
}

/// One run of a check on an item, from its `check_started` to its
/// `check_ran`.
struct CheckRun {
    item: ItemId,
    check: CheckId,
    stage: CheckStage,
    started: u64,
    ran: u64,
}

/// Whether a check ran on any of `items`.
fn checks_ran(log: &[Event], items: &BTreeSet<ItemId>) -> bool {
    log.iter()
        .any(|e| matches!(&e.structure, Structure::CheckRan { item, .. } if items.contains(item)))
}

/// Each run of a check on `items` whose start and end the log records:
/// a `check_started` and the first `check_ran` after it of the same item
/// and check, with no other start of them between.
fn check_runs(log: &[Event], items: &BTreeSet<ItemId>) -> Vec<CheckRun> {
    log.iter()
        .enumerate()
        .filter_map(|(n, e)| match &e.structure {
            Structure::CheckStarted { item, check, stage } if items.contains(item) => log[n + 1..]
                .iter()
                .find_map(|later| match &later.structure {
                    Structure::CheckStarted {
                        item: i, check: c, ..
                    }
                    | Structure::CheckRan {
                        item: i, check: c, ..
                    } if i == item && c == check => Some(
                        matches!(later.structure, Structure::CheckRan { .. }).then_some(later.at),
                    ),
                    _ => None,
                })
                .flatten()
                .map(|ran| CheckRun {
                    item: *item,
                    check: check.clone(),
                    stage: *stage,
                    started: e.at,
                    ran,
                }),
            _ => None,
        })
        .collect()
}

/// The median time of each check at each stage over `runs`, by check and
/// then stage.
fn check_times(runs: &[CheckRun]) -> Vec<CheckTimes> {
    let kinds: BTreeSet<(&CheckId, CheckStage)> =
        runs.iter().map(|r| (&r.check, r.stage)).collect();
    kinds
        .into_iter()
        .map(|(check, stage)| {
            let times: Vec<u64> = runs
                .iter()
                .filter(|r| &r.check == check && r.stage == stage)
                .map(|r| r.ran.saturating_sub(r.started))
                .collect();
            CheckTimes {
                check: check.clone(),
                stage,
                runs: times.len(),
                median_ms: median(&times).unwrap_or_default(),
            }
        })
        .collect()
}

/// Whether a check began on the tree of `turn`'s merge in its turn.
fn rechecked(runs: &[CheckRun], turn: &Turn) -> bool {
    runs.iter().any(|r| {
        r.item == turn.item
            && r.stage == CheckStage::Merge
            && r.started >= turn.began
            && r.started <= turn.ended
    })
}

/// How full the line was in the building window of a phase whose events
/// are `during`, from its first event (its opening) to its last merge,
/// over `turns`, every item's.
fn line_use(during: &[&Event], turns: &[Turn]) -> Measure<LineUse> {
    let opened = during.first().map(|e| e.at);
    let last_merge = during
        .iter()
        .rev()
        .find(|e| matches!(e.structure, Structure::ItemMerged { .. }))
        .map(|e| e.at);
    let (Some(from), Some(to)) = (opened, last_merge) else {
        return Measure::unknown("no item merged while the phase was open");
    };
    let window_ms = to.saturating_sub(from);
    if window_ms == 0 {
        return Measure::unknown("the phase's opening and its last merge have one time");
    }
    let busy_ms = turns
        .iter()
        .map(|t| t.ended.min(to).saturating_sub(t.began.max(from)))
        .sum();
    Measure::Known(LineUse {
        window_ms,
        busy_ms,
        busy_share: busy_ms as f64 / window_ms as f64,
    })
}
