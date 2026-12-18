//! Item and phase measurements from a loaded event log.

use std::collections::{BTreeMap, BTreeSet};

use ris_core::event::Structure;
use ris_core::ids::PhaseId;
use ris_core::primitives::{Item, MessageKind, ModelTokens, ShareTo};
use serde::Serialize;
use serde_json::Value;

#[cfg(test)]
#[path = "tests/metrics.rs"]
pub(super) mod tests;

use super::{Output, show::item_tokens};
use crate::project::Loaded;
use crate::schema::{self, ItemTokens, metrics::*};

pub fn item(l: &Loaded, i: &Item) -> Output {
    let data = item_metrics(l, i, item_tokens(l, i.id));
    Output::of(measurements_text(&data), &data)
}

pub fn phase(l: &Loaded, phase: PhaseId) -> Output {
    let data = phase_metrics(l, phase);
    Output::of(measurements_text(&data), &data)
}

fn measurements_text(record: &impl Serialize) -> String {
    let mut lines = Vec::new();
    fields(
        &serde_json::to_value(record).expect("metric record serializes"),
        "",
        &mut lines,
    );
    lines.join("\n")
}

fn fields(value: &Value, indent: &str, lines: &mut Vec<String>) {
    for (key, value) in value.as_object().into_iter().flatten() {
        let label = key.replace('_', " ");
        let line = format!("{indent}{label}");
        match value {
            Value::Object(v) if v.contains_key("unknown") => lines.push(format!(
                "{line}: not known ({})",
                v["unknown"].as_str().unwrap_or_default()
            )),
            Value::Object(v) if !v.is_empty() => {
                lines.push(line);
                fields(value, &format!("{indent}  "), lines);
            }
            Value::Array(rows) if rows.iter().any(Value::is_object) => {
                lines.push(line);
                for row in rows {
                    fields(row, &format!("{indent}  "), lines);
                }
            }
            Value::Null => lines.push(format!("{line}: not recorded")),
            Value::String(s) => lines.push(format!("{line}: {s}")),
            _ => lines.push(format!("{line}: {value}")),
        }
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
    let mut done = None;
    let mut merged = None;
    let mut closed = None;
    let mut runs = BTreeSet::new();
    let mut seats = BTreeSet::new();
    let mut active = BTreeMap::new();
    let mut holder = None;
    let mut refusals = BTreeMap::new();
    let mut findings = 0;
    let mut attributed = BTreeSet::new();
    for e in &l.log {
        match &e.structure {
            Structure::ItemDone { item, .. } if *item == i.id => done = Some(e.at),
            Structure::ItemMerged { item, .. } if *item == i.id => {
                merged = Some(e.at);
                holder = None;
            }
            Structure::ItemReady { item, .. } | Structure::ItemBlocked { item, .. }
                if *item == i.id =>
            {
                holder = None
            }
            Structure::PhaseClosed { phase, .. } if Some(*phase) == i.phase => closed = Some(e.at),
            Structure::RunStarted { seat, holding, .. } => {
                active.insert(seat, e.seq);
                if holder == Some(seat) || holding.contains(&i.id) {
                    seats.insert(seat.clone());
                    runs.insert(e.seq);
                }
            }
            Structure::RunStopped { seat, .. } => {
                active.remove(seat);
            }
            Structure::ItemClaimed { item, agent } if *item == i.id => {
                seats.insert(agent.clone());
                holder = Some(agent);
                if let Some(run) = active.get(agent) {
                    runs.insert(*run);
                }
            }
            Structure::RunUsed {
                seat, run, usage, ..
            } if usage.shares.iter().any(|s| match &s.to {
                ShareTo::Item(id) => *id == i.id,
                ShareTo::Shared(ids) => ids.contains(&i.id),
                ShareTo::Overhead => false,
            }) =>
            {
                seats.insert(seat.clone());
                runs.insert(*run);
                attributed.insert(*run);
            }
            Structure::MergeRefused { item, reason } if *item == i.id => {
                *refusals.entry(name(reason)).or_default() += 1;
            }
            Structure::MessageSent {
                about,
                kind: MessageKind::Finding,
                ..
            } if *about == Some(i.id) => findings += 1,
            _ => {}
        }
    }
    let mut rework = Rework::default();
    for id in l.state.reworked_by(i.id) {
        match (i.phase, l.state.items[id].phase) {
            (Some(a), Some(b)) if a == b => rework.within_phase.push(*id),
            (Some(a), Some(b)) if a < b => rework.after_phase.push(*id),
            _ => rework.unscoped.push(*id),
        }
    }
    let start = l.log.iter().find(|e| e.seq == i.at).map(|e| e.at);
    let output_tokens = if tokens.is_empty() || runs != attributed {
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
    };
    let mut models = BTreeSet::new();
    for e in &l.log {
        if runs.contains(&e.seq)
            && let Some(model) = l.log_text(e.seq, "model")
        {
            models.insert(model.to_owned());
        }
        if let Structure::RunUsed { run, usage, .. } = &e.structure
            && runs.contains(run)
        {
            for n in 0..usage.models.len() {
                if let Some(model) = l.log_text(e.seq, &format!("model.{n}")) {
                    models.insert(model.to_owned());
                }
            }
        }
    }
    ItemMetrics {
        item: i.id,
        tokens: Some(tokens),
        output_tokens,
        run_count: runs.len(),
        runs: runs.into_iter().collect(),
        seats: seats.into_iter().collect(),
        models: models.into_iter().collect(),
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
        refused_merges: refusals,
        findings,
        rework,
    }
}

fn name(v: &impl Serialize) -> String {
    serde_json::to_value(v)
        .expect("enum serializes")
        .as_str()
        .expect("enum is a name")
        .to_owned()
}

fn sum<'a>(values: impl Iterator<Item = &'a Measure<u64>>) -> Measure<u64> {
    let mut sum = 0;
    for value in values {
        match value {
            Measure::Known(n) => sum += n,
            unknown => return unknown.clone(),
        }
    }
    Measure::Known(sum)
}

fn sizes(values: Vec<Option<u64>>) -> RunSizes {
    let why = if values.is_empty() {
        "phase has no runs"
    } else {
        "one or more runs did not report the measure"
    };
    let Some(mut values) = values
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
    else {
        return RunSizes {
            largest: Measure::unknown(why),
            median: Measure::unknown(why),
        };
    };
    values.sort_unstable();
    let n = values.len();
    RunSizes {
        largest: Measure::Known(values[n - 1]),
        median: Measure::Known((values[(n - 1) / 2] as f64 + values[n / 2] as f64) / 2.),
    }
}

fn phase_metrics(l: &Loaded, phase: PhaseId) -> PhaseMetrics {
    phase_of_items(l, phase, &items_of(l, phase))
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
    let phases: Vec<schema::PhaseMeasures> = l
        .state
        .phases
        .values()
        .rev()
        .map(|p| {
            let items = items_of(l, p.id);
            schema::PhaseMeasures {
                phase: super::phase_head(l, p),
                metrics: phase_of_items(l, p.id, &items),
                items,
            }
        })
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

/// What the Metrics view says at its top, for a log of `phases` phases.
fn view_line(phases: usize) -> String {
    match phases {
        0 => "no phase has opened, so there is nothing to measure yet".to_owned(),
        n => format!(
            "what the work cost and how it went, by phase and by item: {n} phase(s), the newest first"
        ),
    }
}

/// The measurements of `phase`, whose items measure `items`.
fn phase_of_items(l: &Loaded, phase: PhaseId, items: &[ItemMetrics]) -> PhaseMetrics {
    let totals = Totals {
        output_tokens: sum(items.iter().map(|i| &i.output_tokens)),
        to_done_ms: sum(items.iter().map(|i| &i.to_done_ms)),
        to_merge_ms: sum(items.iter().map(|i| &i.to_merge_ms)),
        to_phase_close_ms: sum(items.iter().map(|i| &i.to_phase_close_ms)),
        to_push_ms: sum(items.iter().map(|i| &i.to_push_ms)),
        failed_checks: items.iter().map(|i| i.failed_checks).sum(),
        refused_merges: items.iter().flat_map(|i| i.refused_merges.values()).sum(),
        findings: items.iter().map(|i| i.findings).sum(),
        rework_within_phase: items.iter().map(|i| i.rework.within_phase.len()).sum(),
        rework_after_phase: items.iter().map(|i| i.rework.after_phase.len()).sum(),
    };
    let mut in_phase = false;
    let mut runs = BTreeMap::new();
    let mut decisions_raised = 0;
    let mut decisions_taken = BTreeMap::new();
    let mut items_added = Vec::new();
    for e in &l.log {
        match &e.structure {
            Structure::PhaseOpened { phase: id } => in_phase = *id == phase,
            Structure::PhaseClosed { .. } => in_phase = false,
            Structure::RunStarted { seat, .. } if in_phase => {
                runs.insert(e.seq, seat.clone());
            }
            Structure::DecisionRaised { .. } if in_phase => decisions_raised += 1,
            Structure::DecisionTaken { decision, .. } if in_phase => {
                *decisions_taken
                    .entry(name(&l.state.decisions[decision].class))
                    .or_default() += 1;
            }
            Structure::ItemAdded {
                item,
                phase: Some(id),
                ..
            } if in_phase && phase == *id => items_added.push(*item),
            _ => {}
        }
    }
    let usage: BTreeMap<_, _> = l
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::RunUsed { run, usage, .. } => Some((*run, (e.seq, usage))),
            _ => None,
        })
        .collect();
    let mut turns = Vec::new();
    let mut prompts = Vec::new();
    let mut by_seat: BTreeMap<_, Measure<ModelTokens>> = BTreeMap::new();
    let mut models = BTreeMap::<Option<String>, ModelTokens>::new();
    let mut notes = BTreeSet::new();
    for (run, seat) in &runs {
        let report = usage.get(run);
        turns.push(report.and_then(|(_, u)| u.turns));
        prompts.push(report.and_then(|(_, u)| u.largest_prompt));
        let Some((seq, u)) = report.filter(|(_, u)| !u.models.is_empty()) else {
            notes.insert(format!(
                "run {run}: token use and spend not known (no usage report)"
            ));
            by_seat.insert(seat.clone(), Measure::unknown("run has no usage report"));
            continue;
        };
        if u.partial {
            notes.insert(format!(
                "run {run}: output tokens and spend not known (no closing report)"
            ));
        }
        for (n, t) in u.models.iter().enumerate() {
            let model = l.log_text(*seq, &format!("model.{n}")).map(str::to_owned);
            models
                .entry(model)
                .and_modify(|total| total.add(t))
                .or_insert_with(|| t.clone());
            by_seat
                .entry(seat.clone())
                .and_modify(|total| {
                    if let Measure::Known(total) = total {
                        total.add(t);
                    }
                })
                .or_insert_with(|| Measure::Known(t.clone()));
        }
    }
    let counts = crate::steps::count(&l.log)
        .remove(&phase)
        .unwrap_or_default();
    PhaseMetrics {
        phase,
        reviews: crate::reviews::standing(l, phase),
        spot_check_review: crate::reviews::spot_check(l, phase),
        review_items: crate::reviews::raised(l, phase),
        totals,
        close_to_push_ms: close_to_push(
            crate::push::closed_at(l, phase),
            l.state.pushed.get(&phase).map(|p| p.at),
        ),
        push_source: l.state.pushed.get(&phase).map(|p| p.source),
        items: items.iter().map(|i| i.item).collect(),
        run_count: runs.len(),
        runs: runs.into_keys().collect(),
        turns: sizes(turns),
        largest_prompt: sizes(prompts),
        by_seat: by_seat
            .into_iter()
            .map(|(seat, usage)| {
                let usage = match usage {
                    Measure::Known(t) => Measure::Known(t.into()),
                    Measure::Unknown { unknown } => Measure::Unknown { unknown },
                };
                (seat, usage)
            })
            .collect(),
        by_model: models
            .into_iter()
            .map(|(model, tokens)| ModelUsage {
                model,
                tokens: tokens.into(),
            })
            .collect(),
        usage_notes: notes.into_iter().collect(),
        items_added,
        decisions_raised,
        decisions_taken,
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
    }
}
