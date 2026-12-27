//! What a phase cost, in the few figures its measurements open with:
//! its spend, the spend, the runs and the agent time for each merge,
//! whose spend it was by model and by seat, how much of its tokens were
//! cache reads, and how many of its runs ended on a usage limit. Each is
//! worked out from the events the log records for the phase's runs: a
//! run's usage report, its stop, and the merges made beside them.

use std::collections::BTreeMap;

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, PhaseId};
use ris_core::primitives::RunUsage;

use super::{reported, runs_of, usage_reports};
use crate::project::{Loaded, during};
use crate::schema::metrics::{Cost, CostBefore, Covered, Measure, ModelShare};

#[cfg(test)]
#[path = "tests/cost.rs"]
mod tests;

/// Why a figure for each merged item is not known.
const NONE_MERGED: &str = "nothing merged while the phase was open";

/// Each run's usage report, by the run, as [`usage_reports`] gives them.
type Reports<'a> = BTreeMap<u64, (u64, &'a RunUsage)>;

/// What a run spent on each of its models, each with the model as the
/// run's usage report names it.
type Spent<'a> = Vec<(Option<&'a str>, u64)>;

/// One of the lines a phase's measurements open with: its label, and what
/// it says of a cost.
type Figure = (&'static str, fn(&Cost) -> String);

/// What `phase` cost, `merged` being the merges its tally counts.
pub(super) fn of(l: &Loaded, phase: PhaseId, merged: usize) -> Cost {
    let during: Vec<&Event> = during(&l.log, phase).collect();
    let runs = runs_of(&during);
    let reports = usage_reports(l);
    let spends: Vec<(&AgentName, Spent)> = runs
        .iter()
        .filter_map(|(run, seat)| Some((seat, spend_of(l, &reports, run)?)))
        .collect();
    let total: u64 = spends.iter().flat_map(|(_, m)| m).map(|(_, n)| n).sum();
    let spend = if spends.is_empty() {
        Measure::unknown("no run of the phase reported a spend")
    } else {
        Measure::Known(total)
    };
    let tokens: Vec<(u64, u64)> = runs
        .keys()
        .filter_map(|run| tokens_of(&reports, run))
        .collect();
    let stops = stops(&during);
    let running_ms: u64 = crate::seats_running::of(&l.log, phase)
        .waiting_to_merge
        .values()
        .map(|seat| seat.running_ms)
        .sum();
    Cost {
        merged,
        spend_per_merged_nano_usd: match &spend {
            Measure::Known(n) => per_merged(*n, merged),
            unknown => unknown.clone(),
        },
        spend_nano_usd: spend,
        spend_runs: covered(spends.len(), runs.len()),
        runs_per_merged: match merged {
            0 => Measure::unknown(NONE_MERGED),
            _ => Measure::Known(crate::seats_running::hundredths(
                runs.len() as f64 / merged as f64,
            )),
        },
        agent_ms_per_merged: per_merged(running_ms, merged),
        spend_by_model: shares(
            spends
                .iter()
                .flat_map(|(_, models)| models)
                .map(|(model, n)| (model.map(str::to_owned), *n)),
            total,
        )
        .into_iter()
        .sorted_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)))
        .map(|(model, share)| ModelShare { model, share })
        .collect(),
        spend_by_seat: shares(
            spends
                .iter()
                .map(|(seat, models)| ((*seat).clone(), models.iter().map(|(_, n)| n).sum())),
            total,
        ),
        cache_read_share: match tokens.iter().map(|(_, all)| all).sum::<u64>() {
            0 => Measure::unknown("no run of the phase reported its tokens of every kind"),
            all => Measure::Known(share(tokens.iter().map(|(reads, _)| reads).sum(), all)),
        },
        token_runs: covered(tokens.len(), runs.len()),
        ended_on_limit: stops
            .iter()
            .filter(|(_, on_limit)| *on_limit == Some(true))
            .map(|(seat, _)| (*seat).clone())
            .counts()
            .into_iter()
            .collect(),
        stops: covered(
            stops.iter().filter(|(_, known)| known.is_some()).count(),
            stops.len(),
        ),
    }
}

/// A figure over `over` of a phase's `all` runs or stops.
fn covered(over: usize, all: usize) -> Covered {
    Covered {
        runs: over,
        left_out: all - over,
    }
}

/// What `run` spent on each of its models, with the model as its usage
/// report names it: none for a run with no report, or with a model that
/// reported no spend, so that a run's spend is whole or left out.
fn spend_of<'a>(l: &'a Loaded, reports: &Reports<'_>, run: &u64) -> Option<Spent<'a>> {
    let (seq, usage) = reported(reports, run)?;
    usage
        .models
        .iter()
        .enumerate()
        .map(|(n, tokens)| Some((super::super::used_model(l, *seq, n), tokens.spend_nano_usd?)))
        .collect()
}

/// The cache reads of `run` and its tokens of every kind, cache reads
/// among them, summed over its models: none for a run with no report, or
/// with a model whose output has no closing count.
fn tokens_of(reports: &Reports<'_>, run: &u64) -> Option<(u64, u64)> {
    let (_, usage) = reported(reports, run)?;
    let of_models: Vec<(u64, u64)> = usage
        .models
        .iter()
        .map(|t| {
            Some((
                t.cache_read,
                t.input + t.output? + t.cache_read + t.cache_write,
            ))
        })
        .collect::<Option<_>>()?;
    Some((
        of_models.iter().map(|(reads, _)| reads).sum(),
        of_models.iter().map(|(_, all)| all).sum(),
    ))
}

/// Each stop among `during`, with its seat and whether its run ended on
/// a usage limit: as the stop records it, or true for a stop that
/// records when its limit resets, as one written before stops recorded
/// the first does; none where it records neither.
fn stops<'a>(during: &[&'a Event]) -> Vec<(&'a AgentName, Option<bool>)> {
    during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::RunStopped {
                seat,
                usage_limit,
                resets_at,
                ..
            } => Some((seat, usage_limit.or(resets_at.map(|_| true)))),
            _ => None,
        })
        .collect()
}

/// `n` for each of `merged`; not known where nothing merged.
fn per_merged(n: u64, merged: usize) -> Measure<u64> {
    match merged {
        0 => Measure::unknown(NONE_MERGED),
        _ => Measure::Known(n / merged as u64),
    }
}

/// `part` of `whole`, as a fraction to a thousandth.
fn share(part: u64, whole: u64) -> f64 {
    (part as f64 / whole as f64 * 1000.0).round() / 1000.0
}

/// The share of `total` each key of `spent` has, its amounts summed;
/// none where `total` is nothing.
fn shares<K: Ord + std::hash::Hash>(
    spent: impl Iterator<Item = (K, u64)>,
    total: u64,
) -> BTreeMap<K, f64> {
    spent
        .into_grouping_map()
        .sum()
        .into_iter()
        .filter(|_| total > 0)
        .map(|(key, n)| (key, share(n, total)))
        .collect()
}

/// The lines a phase's measurements open with: what `phase` cost, each
/// figure with that of the phase `before` it beside it, where there is
/// one.
pub(super) fn opening(phase: PhaseId, cost: &Cost, before: Option<&CostBefore>) -> Vec<String> {
    let head = match before {
        Some(b) => format!("what {phase} cost, with {} beside it:", b.phase),
        None => format!("what {phase} cost; no phase came before it:"),
    };
    let figures: [Figure; 8] = [
        ("spend", spend),
        ("spend for each merged item", |c| {
            known(&c.spend_per_merged_nano_usd, |n| usd(*n))
        }),
        ("runs for each merged item", |c| {
            known(&c.runs_per_merged, |n| format!("{n:.2}"))
        }),
        ("agent time for each merged item", |c| {
            known(&c.agent_ms_per_merged, |ms| {
                format!("{:.2} h", *ms as f64 / crate::seats_running::HOUR_MS)
            })
        }),
        ("spend by model", |c| {
            by(c.spend_by_model.iter().map(|m| {
                let model = m.model.as_deref().unwrap_or("model not recorded");
                format!("{model} {}", percent(m.share, 0))
            }))
        }),
        ("spend by seat", |c| {
            by(c.spend_by_seat
                .iter()
                .map(|(seat, share)| format!("{seat} {}", percent(*share, 0))))
        }),
        ("tokens that are cache reads", cache_reads),
        ("runs ended on a usage limit", ended_on_limit),
    ];
    std::iter::once(head)
        .chain(figures.iter().map(|(label, text)| {
            let beside = before
                .map(|b| format!("; {}: {}", b.phase, text(&b.cost)))
                .unwrap_or_default();
            format!("  {label}: {}{beside}", text(cost))
        }))
        .collect()
}

/// A measure as `text` writes it, or that it is not known and why.
fn known<T>(measure: &Measure<T>, text: impl Fn(&T) -> String) -> String {
    match measure {
        Measure::Known(value) => text(value),
        Measure::Unknown { unknown } => format!("not known ({unknown})"),
    }
}

/// A spend in US dollars, as the Metrics view writes one (`nano_usd` in
/// `crates/ris/assets/metrics.html`): to the cent, and a spend under a
/// cent but not none to two significant digits, a trailing zero left
/// off, so that a measured spend never reads as nothing.
fn usd(nano: u64) -> String {
    let usd = nano as f64 / 1e9;
    if nano == 0 || nano >= 10_000_000 {
        return format!("${usd:.2}");
    }
    let places = (1.0 - usd.log10().floor()) as usize;
    format!("${usd:.places$}").trim_end_matches('0').to_owned()
}

/// A fraction as a percentage with `places` decimal places.
fn percent(share: f64, places: usize) -> String {
    format!("{:.places$}%", share * 100.0)
}

/// Shares listed on a line, or that none is known.
fn by(shares: impl Iterator<Item = String>) -> String {
    match shares.collect::<Vec<_>>() {
        none if none.is_empty() => "not known (no spend is known)".to_owned(),
        some => some.join(", "),
    }
}

/// What a figure is over: `c`'s `what`, and how many more it leaves out,
/// with what each of those `lacked`.
fn over(c: Covered, what: &str, lacked: &str) -> String {
    match c.left_out {
        0 => format!("over {} {what}", c.runs),
        n => format!("over {} {what}, and {n} more {lacked}", c.runs),
    }
}

/// The phase's spend and the runs it is over.
fn spend(c: &Cost) -> String {
    format!(
        "{}, {}",
        known(&c.spend_nano_usd, |n| usd(*n)),
        over(c.spend_runs, "run(s)", "reported no spend")
    )
}

/// The share of the phase's tokens that are cache reads, and the runs it
/// is over.
fn cache_reads(c: &Cost) -> String {
    format!(
        "{}, {}",
        known(&c.cache_read_share, |share| percent(*share, 1)),
        over(c.token_runs, "run(s)", "reported no count of every kind")
    )
}

/// How many of the phase's runs ended on a usage limit, by seat, and the
/// stops that is counted over.
fn ended_on_limit(c: &Cost) -> String {
    let seats = c
        .ended_on_limit
        .iter()
        .map(|(seat, n)| format!("{seat} {n}"))
        .join(", ");
    let by_seat = if seats.is_empty() {
        String::new()
    } else {
        format!(" ({seats})")
    };
    format!(
        "{}{by_seat}, {}",
        c.ended_on_limit.values().sum::<usize>(),
        over(c.stops, "stop(s)", "did not record how its run ended")
    )
}
