//! Item and phase measurements from a loaded event log.

use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::{Item, ItemState, MessageKind, ModelTokens, Phase, RunUsage, ShareTo};
use serde::Serialize;
use serde_json::Value;

#[cfg(test)]
#[path = "tests/metrics.rs"]
pub(super) mod tests;

#[path = "cost.rs"]
mod cost;

#[path = "not_checked_first.rs"]
mod not_checked_first;

#[path = "usage_limits.rs"]
mod usage_limits;

#[path = "where_time_went.rs"]
mod where_time_went;

use super::{Output, show::item_tokens};
use crate::project::{Loaded, during};
use crate::schema::{self, ItemTokens, metrics::*};

pub fn item(l: &Loaded, i: &Item) -> Output {
    let data = item_metrics(l, i, item_tokens(l, i.id));
    Output::of(measurements_text(&data), &data)
}

pub fn phase(l: &Loaded, phase: PhaseId) -> Output {
    let data = phase_metrics(l, phase);
    Output::of(phase_text(&data), &data)
}

/// A phase's measurements as text: the lines they open with, then every
/// field but `opening` itself and `cost_before`, which those lines say,
/// with the ratios `as_the_text_gives` rounds.
fn phase_text(data: &PhaseMetrics) -> String {
    let rest: serde_json::Map<String, Value> = serde_json::to_value(as_the_text_gives(data))
        .expect("metric record serializes")
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| !["opening", "cost_before"].contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    data.opening
        .iter()
        .cloned()
        .chain(fields(&Value::Object(rest), ""))
        .join("\n")
}

fn measurements_text(record: &impl Serialize) -> String {
    fields(
        &serde_json::to_value(record).expect("metric record serializes"),
        "",
    )
    .join("\n")
}

/// The lines of an object's fields, each indented by `indent`, and the
/// fields of a nested object or a list of objects beneath its own line.
fn fields(value: &Value, indent: &str) -> Vec<String> {
    let deeper = format!("{indent}  ");
    value
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(key, value)| {
            let line = format!("{indent}{}", key.replace('_', " "));
            match value {
                Value::Object(v) if v.contains_key("unknown") => vec![format!(
                    "{line}: not known ({})",
                    v["unknown"].as_str().unwrap_or_default()
                )],
                Value::Object(v) if !v.is_empty() => std::iter::once(line)
                    .chain(fields(value, &deeper))
                    .collect(),
                Value::Array(rows) if rows.iter().any(Value::is_object) => std::iter::once(line)
                    .chain(rows.iter().flat_map(|row| fields(row, &deeper)))
                    .collect(),
                Value::Null => vec![format!("{line}: not recorded")],
                Value::String(s) => vec![format!("{line}: {s}")],
                _ => vec![format!("{line}: {value}")],
            }
        })
        .collect()
}

/// `data` as the text gives it: each ratio that is not rounded where it
/// is made (the growth's two, and how full the line of merges was) to a
/// hundredth, as the cost lines give theirs, and every other number as
/// it is made, a share worked out to a thousandth among them. The JSON
/// keeps every digit.
fn as_the_text_gives(data: &PhaseMetrics) -> PhaseMetrics {
    let wtw = &data.where_time_went;
    PhaseMetrics {
        growth: Growth {
            merged_per_opened_with: data
                .growth
                .merged_per_opened_with
                .clone()
                .map(crate::seats_running::hundredths),
            reworks_per_merged: data
                .growth
                .reworks_per_merged
                .clone()
                .map(crate::seats_running::hundredths),
            ..data.growth.clone()
        },
        where_time_went: WhereTimeWent {
            line: wtw.line.clone().map(|line| LineUse {
                busy_share: crate::seats_running::hundredths(line.busy_share),
                ..line
            }),
            ..wtw.clone()
        },
        ..data.clone()
    }
}

pub(super) fn item_text(metrics: &ItemMetrics) -> String {
    format!(
        "  metrics:\n{}\n",
        measurements_text(metrics)
            .lines()
            .map(|s| format!("    {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    )
}

fn elapsed(start: Option<u64>, end: Option<u64>, missing: &str) -> Measure<u64> {
    let Some(end) = end else {
        return Measure::unknown(missing);
    };
    start
        .filter(|s| *s > 0 && end > 0)
        .and_then(|s| end.checked_sub(s))
        .map(Measure::Known)
        .unwrap_or_else(|| Measure::unknown("event time unavailable or clock moved backwards"))
}

/// A phase's time from its close to its push. Work that reached the
/// remote before ris recorded the close (merged there and fetched before
/// `ris phase close`, or a push recorded by hand at an earlier time) has
/// no such time, and says so rather than reading as a clock fault.
fn close_to_push(closed: Option<u64>, pushed: Option<u64>) -> Measure<u64> {
    match (closed, pushed) {
        (Some(closed), Some(pushed)) if closed > 0 && pushed > 0 && pushed < closed => {
            Measure::unknown("pushed before the phase's close was recorded")
        }
        _ => elapsed(closed, pushed, "no push recorded for phase"),
    }
}

pub(super) fn item_metrics(l: &Loaded, i: &Item, tokens: Vec<ItemTokens>) -> ItemMetrics {
    let worked = l
        .log
        .iter()
        .fold(Worked::default(), |w, e| worked(w, e, i.id));
    let start = l.event(i.at).map(|e| e.at);
    let done = done_at(l, i.id);
    let merged = merged_at(l, i.id);
    let closed = i.phase.and_then(|phase| crate::push::closed_at(l, phase));
    ItemMetrics {
        item: i.id,
        output_tokens: output_tokens(&tokens, &worked),
        tokens: Some(tokens),
        run_count: worked.runs.len(),
        models: run_models(l, &worked.runs).into_iter().collect(),
        runs: worked.runs.into_iter().collect(),
        seats: worked.seats.into_iter().collect(),
        to_done_ms: elapsed(start, done, "item has not finished"),
        to_merge_ms: elapsed(start, merged, "item has not merged"),
        to_phase_close_ms: elapsed(start, closed, "no phase close recorded for item"),
        to_push_ms: elapsed(
            start,
            i.phase
                .and_then(|phase| l.state.pushed.get(&phase))
                .map(|p| p.at),
            "no push recorded for item's phase",
        ),
        failed_checks: i.check_runs.iter().filter(|r| !r.passed).count(),
        refused_merges: refusals(l, i.id),
        findings: findings(l, i.id),
        rework: rework(l, i),
    }
}

/// The time `item` was last handed over as done.
fn done_at(l: &Loaded, item: ItemId) -> Option<u64> {
    last_at(
        l,
        |s| matches!(s, Structure::ItemDone { item: x, .. } if *x == item),
    )
}

/// The time `item` last merged.
fn merged_at(l: &Loaded, item: ItemId) -> Option<u64> {
    last_at(
        l,
        |s| matches!(s, Structure::ItemMerged { item: x, .. } if *x == item),
    )
}

/// The time of the last event of the log that `is`.
fn last_at(l: &Loaded, is: impl Fn(&Structure) -> bool) -> Option<u64> {
    l.log.iter().rev().find(|e| is(&e.structure)).map(|e| e.at)
}

/// Which runs worked an item and which seats, as the log tells it up to
/// an event: what [`worked`] folds the log into.
#[derive(Default)]
struct Worked {
    /// Each seat's run going on, by the seq of its start.
    active: BTreeMap<AgentName, u64>,
    /// The seat that holds the item.
    holder: Option<AgentName>,
    /// The runs that worked it: started while holding it or by its
    /// holder, going on when it was claimed, or giving it a share.
    runs: BTreeSet<u64>,
    seats: BTreeSet<AgentName>,
    /// The runs whose usage report gives the item a share.
    attributed: BTreeSet<u64>,
}

/// `set` with `more` in it, as a new set.
fn with<T: Ord>(set: BTreeSet<T>, more: impl IntoIterator<Item = T>) -> BTreeSet<T> {
    set.into_iter().chain(more).collect()
}

/// `w` after event `e`, for `item`.
fn worked(w: Worked, e: &Event, item: ItemId) -> Worked {
    match &e.structure {
        Structure::ItemMerged { item: x, .. }
        | Structure::ItemReady { item: x, .. }
        | Structure::ItemBlocked { item: x, .. }
            if *x == item =>
        {
            Worked { holder: None, ..w }
        }
        Structure::RunStarted { seat, holding, .. } => {
            let ours = w.holder.as_ref() == Some(seat) || holding.contains(&item);
            Worked {
                active: w
                    .active
                    .into_iter()
                    .filter(|(s, _)| s != seat)
                    .chain([(seat.clone(), e.seq)])
                    .collect(),
                runs: with(w.runs, ours.then_some(e.seq)),
                seats: with(w.seats, ours.then(|| seat.clone())),
                ..w
            }
        }
        Structure::RunStopped { seat, .. } => Worked {
            active: w.active.into_iter().filter(|(s, _)| s != seat).collect(),
            ..w
        },
        Structure::ItemClaimed { item: x, agent } if *x == item => {
            let going_on = w.active.get(agent).copied();
            Worked {
                runs: with(w.runs, going_on),
                seats: with(w.seats, [agent.clone()]),
                holder: Some(agent.clone()),
                ..w
            }
        }
        Structure::RunUsed {
            seat, run, usage, ..
        } if usage.shares.iter().any(|s| match &s.to {
            ShareTo::Item(id) => *id == item,
            ShareTo::Shared(ids) => ids.contains(&item),
            ShareTo::Overhead => false,
        }) =>
        {
            Worked {
                runs: with(w.runs, [*run]),
                seats: with(w.seats, [seat.clone()]),
                attributed: with(w.attributed, [*run]),
                ..w
            }
        }
        _ => w,
    }
}

/// An item's output tokens, from its `tokens` by run and the runs that
/// `worked` it: unknown where a run gave it no share, where output was
/// shared with other work, or where a run has no closing count.
fn output_tokens(tokens: &[ItemTokens], worked: &Worked) -> Measure<u64> {
    if tokens.is_empty() || worked.runs != worked.attributed {
        Measure::unknown("no item usage report for one or more runs")
    } else if tokens
        .iter()
        .any(|r| r.shared.iter().any(|s| s.tokens.output != Some(0)))
    {
        Measure::unknown("output shared with other work")
    } else {
        tokens
            .iter()
            .map(|r| r.exact.output)
            .sum::<Option<u64>>()
            .map(Measure::Known)
            .unwrap_or_else(|| Measure::unknown("run has no closing output count"))
    }
}

/// The models `runs` used: each run's own, and each its usage reports
/// name.
fn run_models(l: &Loaded, runs: &BTreeSet<u64>) -> BTreeSet<String> {
    l.log
        .iter()
        .flat_map(|e| {
            let started = runs
                .contains(&e.seq)
                .then(|| l.log_text(e.seq, "model"))
                .flatten();
            let reported: Vec<&str> = match &e.structure {
                Structure::RunUsed { run, usage, .. } if runs.contains(run) => {
                    (0..usage.models.len())
                        .filter_map(|n| super::used_model(l, e.seq, n))
                        .collect()
                }
                _ => Vec::new(),
            };
            started.into_iter().chain(reported)
        })
        .map(str::to_owned)
        .collect()
}

/// How many times a merge of `item` was refused, by reason.
fn refusals(l: &Loaded, item: ItemId) -> BTreeMap<String, usize> {
    l.log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::MergeRefused { item: x, reason } if *x == item => Some(name(reason)),
            _ => None,
        })
        .counts()
        .into_iter()
        .collect()
}

/// How many findings were sent about `item`.
fn findings(l: &Loaded, item: ItemId) -> usize {
    l.log
        .iter()
        .filter(|e| {
            matches!(&e.structure, Structure::MessageSent {
                about,
                kind: MessageKind::Finding,
                ..
            } if *about == Some(item))
        })
        .count()
}

/// Where an item that reworks another stands to the other's phase.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reworked {
    WithinPhase,
    AfterPhase,
    /// Either has no phase, or the rework's is the earlier.
    Unscoped,
}

/// Where a rework tagged for `by` stands to an item tagged for `of`.
fn reworked(of: Option<PhaseId>, by: Option<PhaseId>) -> Reworked {
    match (of, by) {
        (Some(a), Some(b)) if a == b => Reworked::WithinPhase,
        (Some(a), Some(b)) if a < b => Reworked::AfterPhase,
        _ => Reworked::Unscoped,
    }
}

/// The items that rework `i`, by where each stands to its phase.
fn rework(l: &Loaded, i: &Item) -> Rework {
    let standing = |class: Reworked| -> Vec<ItemId> {
        l.state
            .reworked_by(i.id)
            .iter()
            .filter(|id| reworked(i.phase, l.state.items[*id].phase) == class)
            .copied()
            .collect()
    };
    Rework {
        within_phase: standing(Reworked::WithinPhase),
        after_phase: standing(Reworked::AfterPhase),
        unscoped: standing(Reworked::Unscoped),
    }
}

fn name(v: &impl Serialize) -> String {
    serde_json::to_value(v)
        .expect("enum serializes")
        .as_str()
        .expect("enum is a name")
        .to_owned()
}

/// The sum of `values`, or the first of them that is not known.
fn sum<'a>(values: impl Iterator<Item = &'a Measure<u64>>) -> Measure<u64> {
    values
        .map(|value| match value {
            Measure::Known(n) => Ok(*n),
            unknown => Err(unknown.clone()),
        })
        .sum::<Result<u64, _>>()
        .map_or_else(|unknown| unknown, Measure::Known)
}

/// Why an item's time to a point is left out of its phase's total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LeftOut {
    /// Taken out of the work for good: it will never reach the point.
    Retired,
    /// Replaced by another item, whose own time stands for the work.
    Superseded,
    NotFinished,
    NotMerged,
    /// It reached the point, but no event time measures it.
    NoTime,
}

/// An item's time to a point as its phase's total takes it: the time,
/// or why it is left out. The item is in `state`, has `reached` the
/// point or not, and measures `time` to it; `unreached` is the reason
/// for an item still short of the point. A time the item has is taken
/// whatever its state.
fn standing(
    state: &ItemState,
    reached: bool,
    time: &Measure<u64>,
    unreached: LeftOut,
) -> Result<u64, LeftOut> {
    match (time, state) {
        (Measure::Known(n), _) => Ok(*n),
        (_, ItemState::Retired { .. }) => Err(LeftOut::Retired),
        (_, ItemState::Superseded { .. }) => Err(LeftOut::Superseded),
        _ if !reached => Err(unreached),
        _ => Err(LeftOut::NoTime),
    }
}

/// A phase's total of its items' `times` to a point, each as
/// [`standing`] gives it: the sum over the items that have the time,
/// not known as `none` where no item has, and what the sum covers.
fn total(times: impl Iterator<Item = Result<u64, LeftOut>>, none: &str) -> (Measure<u64>, Covers) {
    let (kept, left): (Vec<u64>, Vec<LeftOut>) = times.partition_result();
    let sum = if kept.is_empty() {
        Measure::unknown(none)
    } else {
        Measure::Known(kept.iter().sum())
    };
    let covers = Covers {
        items: kept.len(),
        left_out: left.iter().map(name).counts().into_iter().collect(),
    };
    (sum, covers)
}

/// The phase's totals of its `items`' times to done and to merge.
fn to_done_and_merge(
    l: &Loaded,
    items: &[ItemMetrics],
) -> ((Measure<u64>, Covers), (Measure<u64>, Covers)) {
    let state = |i: &ItemMetrics| &l.state.items[&i.item].state;
    let done = total(
        items.iter().map(|i| {
            let reached = done_at(l, i.item).is_some();
            standing(state(i), reached, &i.to_done_ms, LeftOut::NotFinished)
        }),
        "no item of the phase has finished",
    );
    let merged = total(
        items.iter().map(|i| {
            let reached = merged_at(l, i.item).is_some();
            standing(state(i), reached, &i.to_merge_ms, LeftOut::NotMerged)
        }),
        "no item of the phase has merged",
    );
    (done, merged)
}

fn sizes(values: Vec<Option<u64>>) -> RunSizes {
    let why = if values.is_empty() {
        "phase has no runs"
    } else {
        "one or more runs did not report the measure"
    };
    let Some((largest, median)) = values
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .and_then(|v| v.iter().max().copied().zip(median(&v)))
    else {
        return RunSizes {
            largest: Measure::unknown(why),
            median: Measure::unknown(why),
        };
    };
    RunSizes {
        largest: Measure::Known(largest),
        median: Measure::Known(median),
    }
}

/// The median of `values`, the mean of the middle two where they are
/// even in number; none for none.
fn median(values: &[u64]) -> Option<f64> {
    let sorted: Vec<u64> = values.iter().copied().sorted_unstable().collect();
    let n = sorted.len();
    (n > 0).then(|| (sorted[(n - 1) / 2] as f64 + sorted[n / 2] as f64) / 2.)
}

fn phase_metrics(l: &Loaded, phase: PhaseId) -> PhaseMetrics {
    let counts = crate::steps::count(&l.log)
        .remove(&phase)
        .unwrap_or_default();
    let tallies = super::report::tallies(l);
    let tally = |phase: PhaseId| tallies.get(&phase).copied().unwrap_or_default();
    let growth = super::growth::growth(l, phase, tally(phase));
    let reports = usage_reports(l);
    let cost_before = before(l, phase).map(|before| CostBefore {
        phase: before,
        cost: cost_of(l, before, &reports, tally(before).merged),
    });
    let items = items_of(l, phase);
    phase_of_items(l, phase, &items, counts, growth, cost_before, &reports)
}

/// What `phase` cost, `reports` being every run's usage report and
/// `merged` the merges its tally counts.
fn cost_of(l: &Loaded, phase: PhaseId, reports: &Reports<'_>, merged: usize) -> Cost {
    let during: Vec<&Event> = during(&l.log, phase).collect();
    cost::of(
        l,
        &during,
        &runs_of(&during),
        reports,
        merged,
        seat_figures(l, phase).running_ms(),
    )
}

/// The figures of `phase` by the writing seats running
/// (`crate::seats_running`), each item's phase being the state's.
fn seat_figures(l: &Loaded, phase: PhaseId) -> crate::seats_running::Figures {
    crate::seats_running::of(&l.log, phase, |id| {
        l.state.items.get(&id).and_then(|item| item.phase)
    })
}

/// The phase before `phase`: the one with the next lower number.
fn before(l: &Loaded, phase: PhaseId) -> Option<PhaseId> {
    l.state.phases.keys().filter(|p| **p < phase).max().copied()
}

/// The runs started among `during`, a phase's events, each by the place
/// in the log of its start, with its seat.
fn runs_of(during: &[&Event]) -> BTreeMap<u64, AgentName> {
    during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::RunStarted { seat, .. } => Some((e.seq, seat.clone())),
            _ => None,
        })
        .collect()
}

/// The measurements of each item tagged for `phase`, in id order.
fn items_of(l: &Loaded, phase: PhaseId) -> Vec<ItemMetrics> {
    l.state
        .items
        .values()
        .filter(|i| i.phase == Some(phase))
        .map(|i| item_metrics(l, i, item_tokens(l, i.id)))
        .collect()
}

/// The Metrics view's document (`ris ui`): every phase the log has, the
/// newest first, each with what `ris metrics P-n --json` gives and what
/// `ris metrics I-n --json` gives for each of its items, built by the
/// same functions; it opens on the newest phase, the open one or else
/// the last closed, as `ris metrics` with no id does. Built at
/// `built_at` (milliseconds since the Unix epoch). No look has failed
/// for a document just built.
pub fn view(l: &Loaded, built_at: u64) -> schema::MetricsView {
    let steps = crate::steps::count(&l.log);
    let growth = super::growth::every(l);
    let reports = usage_reports(l);
    // A phase's measurements, beside those of the phase `before` it,
    // whose cost they take.
    let measures = |p: &Phase, before: Option<&schema::PhaseMeasures>| {
        let items = items_of(l, p.id);
        schema::PhaseMeasures {
            phase: super::phase_head(l, p),
            metrics: phase_of_items(
                l,
                p.id,
                &items,
                steps.get(&p.id).cloned().unwrap_or_default(),
                grown(l, &growth, p.id),
                before.map(|b| CostBefore {
                    phase: b.metrics.phase,
                    cost: b.metrics.cost.clone(),
                }),
                &reports,
            ),
            items,
        }
    };
    // Built the oldest first, each phase from the one built before it,
    // which stands one place earlier among `oldest_first`, then turned
    // round.
    let oldest_first: Vec<&Phase> = l.state.phases.values().collect();
    let phases: Vec<schema::PhaseMeasures> = std::iter::successors(
        oldest_first.first().map(|p| (1, measures(p, None))),
        |(next, built)| {
            let p = oldest_first.get(*next)?;
            Some((next + 1, measures(p, Some(built))))
        },
    )
    .map(|(_, built)| built)
    .collect::<Vec<_>>()
    .into_iter()
    .rev()
    .collect();
    schema::MetricsView {
        line: view_line(phases.len()),
        opens_on: phases.first().map(|p| p.phase.id),
        phases,
        built_at,
        stale_after_seconds: crate::progress::STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// The growth of `phase` from `every` phase's; a phase `every` lacks is
/// given the growth of an empty tally, as `report::tally` gives one, so
/// that no phase is left out of the view.
fn grown(l: &Loaded, every: &BTreeMap<PhaseId, Growth>, phase: PhaseId) -> Growth {
    every
        .get(&phase)
        .cloned()
        .unwrap_or_else(|| super::growth::growth(l, phase, Default::default()))
}

/// What the Metrics view says at its top, for a log of `phases` phases.
fn view_line(phases: usize) -> String {
    match phases {
        0 => "no phase has opened, so there is nothing to measure yet".to_owned(),
        n => format!(
            "what the work cost and how it went, by phase and by item: {n} phase(s), the newest first"
        ),
    }
}

/// The measurements of `phase`, whose items measure `items`, whose
/// steps of the person's and answers `counts` counts, which grew as
/// `growth` says, and the phase before which cost `cost_before`;
/// `reports` being every run's usage report, as [`usage_reports`] gives
/// them.
fn phase_of_items(
    l: &Loaded,
    phase: PhaseId,
    items: &[ItemMetrics],
    counts: crate::steps::Counts,
    growth: Growth,
    cost_before: Option<CostBefore>,
    reports: &Reports<'_>,
) -> PhaseMetrics {
    let seats = seat_figures(l, phase);
    let during: Vec<&Event> = during(&l.log, phase).collect();
    let runs = runs_of(&during);
    let cost = cost::of(
        l,
        &during,
        &runs,
        reports,
        growth.tally.merged,
        seats.running_ms(),
    );
    let ((to_done_ms, to_done_covers), (to_merge_ms, to_merge_covers)) =
        to_done_and_merge(l, items);
    let totals = Totals {
        output_tokens: sum(items.iter().map(|i| &i.output_tokens)),
        to_done_ms,
        to_done_covers,
        to_merge_ms,
        to_merge_covers,
        to_phase_close_ms: sum(items.iter().map(|i| &i.to_phase_close_ms)),
        to_push_ms: sum(items.iter().map(|i| &i.to_push_ms)),
        failed_checks: items.iter().map(|i| i.failed_checks).sum(),
        refused_merges: items.iter().flat_map(|i| i.refused_merges.values()).sum(),
        findings: items.iter().map(|i| i.findings).sum(),
        rework_within_phase: items.iter().map(|i| i.rework.within_phase.len()).sum(),
        rework_after_phase: items.iter().map(|i| i.rework.after_phase.len()).sum(),
    };
    let decisions_raised = during
        .iter()
        .filter(|e| matches!(e.structure, Structure::DecisionRaised { .. }))
        .count();
    let decisions_taken: BTreeMap<String, usize> = during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::DecisionTaken { decision, .. } => {
                Some(name(&l.state.decisions[decision].class))
            }
            _ => None,
        })
        .counts()
        .into_iter()
        .collect();
    // Each item added to the phase while it was open, with what it
    // reworks and who added it.
    let added: Vec<(ItemId, Option<ItemId>, Option<&Actor>)> = during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemAdded {
                item,
                phase: Some(id),
                reworks,
                by,
                ..
            } if *id == phase => Some((*item, *reworks, by.as_ref())),
            _ => None,
        })
        .collect();
    let items_added: Vec<ItemId> = added.iter().map(|(item, ..)| *item).collect();
    let turns = runs
        .keys()
        .map(|run| reports.get(run).and_then(|(_, u)| u.turns))
        .collect();
    let prompts = runs
        .keys()
        .map(|run| reports.get(run).and_then(|(_, u)| u.largest_prompt))
        .collect();
    PhaseMetrics {
        by_seats_running: seats.by_seats_running,
        waiting_to_merge: seats.waiting_to_merge,
        phase,
        opening: cost::opening(phase, &cost, cost_before.as_ref()),
        cost,
        cost_before,
        growth,
        reviews: crate::reviews::standing(l, phase),
        spot_check_review: crate::reviews::spot_check(l, phase),
        leaps: crate::leap::totals(l, phase),
        review_items: crate::reviews::raised(l, phase),
        totals,
        close_to_push_ms: close_to_push(
            crate::push::closed_at(l, phase),
            l.state.pushed.get(&phase).map(|p| p.at),
        ),
        push_source: l.state.pushed.get(&phase).map(|p| p.source),
        items: items.iter().map(|i| i.item).collect(),
        run_count: runs.len(),
        runs: runs.keys().copied().collect(),
        turns: sizes(turns),
        largest_prompt: sizes(prompts),
        by_seat: by_seat(&runs, reports)
            .into_iter()
            .map(|(seat, usage)| (seat, usage.map(Into::into)))
            .collect(),
        by_model: by_model(l, &runs, reports)
            .into_iter()
            .map(|(model, tokens)| ModelUsage {
                model,
                tokens: tokens.into(),
            })
            .collect(),
        usage_notes: usage_notes(&runs, reports),
        items_added,
        added_by: added_by(&added),
        decisions_raised,
        decisions_taken,
        decisions_written: crate::standard::by_seat(&l.log, &during),
        not_checked_first: not_checked_first::not_checked_first(&l.log, &during),
        steps: counts
            .steps
            .into_iter()
            .map(|(k, n)| (name(&k), n))
            .collect(),
        answers: counts
            .answers
            .into_iter()
            .map(|(k, n)| (name(&k), n))
            .collect(),
        usage_limits: usage_limits::usage_limits(&l.log, &during),
        where_time_went: where_time_went::where_time_went(
            &l.log,
            &during,
            &items.iter().map(|i| i.item).collect(),
        ),
    }
}

/// The items `added`, each with what it reworks and who added it,
/// counted by who added them, in the order [`AddedBy`]'s list gives: the
/// person, each seat by its name, then those that do not record it.
fn added_by(added: &[(ItemId, Option<ItemId>, Option<&Actor>)]) -> Vec<AddedBy> {
    added
        .iter()
        .into_group_map_by(|(_, _, by)| by.cloned())
        .into_iter()
        .map(|(by, items)| {
            let reworks = items.iter().filter(|(_, r, _)| r.is_some()).count();
            AddedBy {
                items: items.len() - reworks,
                reworks,
                by,
            }
        })
        .sorted_by_key(|a| match &a.by {
            Some(Actor::Person) => (0, String::new()),
            Some(Actor::Agent(seat)) => (1, seat.0.clone()),
            None => (2, String::new()),
        })
        .collect()
}

/// How the substantive decisions seats raised while `phase` was open
/// were written, every seat's together: the sum of what the phase's
/// measurements give by seat.
pub fn decisions_written(l: &Loaded, phase: PhaseId) -> DecisionsWritten {
    let during: Vec<&Event> = during(&l.log, phase).collect();
    crate::standard::total(crate::standard::by_seat(&l.log, &during).values())
}

/// Each run's usage report, by the run's seq: the seq of the report's
/// event, where its text gives the models, and the report.
type Reports<'a> = BTreeMap<u64, (u64, &'a RunUsage)>;

/// Every run's usage report. Where a run has more than one, the last.
fn usage_reports(l: &Loaded) -> Reports<'_> {
    l.log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::RunUsed { run, usage, .. } => Some((*run, (e.seq, usage))),
            _ => None,
        })
        .collect()
}

/// A run's report where it gives any model: one that gives none says
/// nothing of the run's use.
fn reported<'a>(reports: &'a Reports<'a>, run: &u64) -> Option<&'a (u64, &'a RunUsage)> {
    reports.get(run).filter(|(_, u)| !u.models.is_empty())
}

/// The tokens each seat's `runs` used, summed over every model: not
/// known for a seat any of whose runs has no report.
fn by_seat(
    runs: &BTreeMap<u64, AgentName>,
    reports: &Reports<'_>,
) -> BTreeMap<AgentName, Measure<ModelTokens>> {
    runs.iter()
        .map(|(run, seat)| (seat.clone(), reported(reports, run)))
        .into_group_map()
        .into_iter()
        .map(|(seat, of_runs)| {
            let used = of_runs
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .and_then(|of_runs| {
                    of_runs
                        .iter()
                        .flat_map(|(_, u)| u.models.iter())
                        .cloned()
                        .reduce(|a, b| a.plus(&b))
                });
            (
                seat,
                used.map(Measure::Known)
                    .unwrap_or_else(|| Measure::unknown("run has no usage report")),
            )
        })
        .collect()
}

/// The tokens `runs` used, by model as each report's text gives it.
fn by_model(
    l: &Loaded,
    runs: &BTreeMap<u64, AgentName>,
    reports: &Reports<'_>,
) -> BTreeMap<Option<String>, ModelTokens> {
    runs.keys()
        .filter_map(|run| reported(reports, run))
        .flat_map(|(seq, u)| {
            u.models
                .iter()
                .enumerate()
                .map(move |(n, t)| (super::used_model(l, *seq, n).map(str::to_owned), t))
        })
        .into_group_map()
        .into_iter()
        .filter_map(|(model, used)| {
            used.into_iter()
                .cloned()
                .reduce(|a, b| a.plus(&b))
                .map(|sum| (model, sum))
        })
        .collect()
}

/// What is not known of `runs`' use: a run with no report, and one
/// whose report has no closing count.
fn usage_notes(runs: &BTreeMap<u64, AgentName>, reports: &Reports<'_>) -> Vec<String> {
    runs.keys()
        .filter_map(|run| match reported(reports, run) {
            None => Some(format!(
                "run {run}: token use and spend not known (no usage report)"
            )),
            Some((_, u)) if u.partial => Some(format!(
                "run {run}: output tokens and spend not known (no closing report)"
            )),
            Some(_) => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
