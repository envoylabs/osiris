//! What a phase cost, in the few figures its measurements open with:
//! its spend, the spend, the runs and the writing seats' agent time for
//! each merge, the spend for each thousand lines merged, whose spend it
//! was by model and by seat, how much of its tokens were cache reads, how
//! the cost of its tokens divides between the kinds of token, and how
//! many of its runs ended on a usage limit. Each is worked out from the
//! events the log records for the phase's runs: a run's usage report, the
//! tool its start records, its stop, and the merges made beside them,
//! with the lines each changed.
//! The division by kind also takes the prices the project's configuration
//! gives (`Loaded::prices`), since the log holds no price.

use std::collections::BTreeMap;

use itertools::Itertools;
use ris_core::event::Event;
use ris_core::ids::{AgentName, PhaseId};
use ris_core::primitives::{MergedLines, RunUsage};

use super::{reported, runs_of, usage_reports};
use crate::prices::{Kinds, Prices};
use crate::project::{Loaded, during};
use crate::schema::metrics::{
    Cost, CostBefore, Covered, CoveredMerges, KindSpend, Measure, ModelShare,
};

#[cfg(test)]
#[path = "tests/cost.rs"]
mod tests;

/// Why a figure for each merged item is not known.
const NONE_MERGED: &str = "nothing merged while the phase was open";

/// Why a figure over the tokens of every kind is not known.
const NO_COUNT: &str = "no run of the phase reported its tokens of every kind";

/// Why a figure over the tokens of every kind is not known where runs
/// reported every kind, but none on a tool whose counts of each kind are
/// known to be apart.
const NOT_APART: &str = "no run of the phase on a tool whose counts of each kind are known to be \
                         apart reported its tokens of every kind";

/// What stands for a model a run's usage report does not give, where the
/// models with no price are listed.
const NO_MODEL: &str = "a model its run did not record";

/// The tokens of each kind a run used on one model, with the model as
/// the run's usage report gives it.
type Used<'a> = (Option<&'a str>, Kinds);

/// Each run's usage report, by the run, as [`usage_reports`] gives them.
type Reports<'a> = BTreeMap<u64, (u64, &'a RunUsage)>;

/// What a run spent on each of its models, each with the model as the
/// run's usage report gives it.
type Spent<'a> = Vec<(Option<&'a str>, u64)>;

/// One of the lines a phase's measurements open with: its label, and what
/// it says of a cost.
type Figure = (&'static str, fn(&Cost) -> String);

/// What `phase` cost, `merged` being the merges its tally counts and
/// `running_ms` the time its writing seats had a run going
/// (`crate::seats_running::Figures::running_ms`).
pub(super) fn of(l: &Loaded, phase: PhaseId, merged: usize, running_ms: u64) -> Cost {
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
    let (tokens, not_apart): (Vec<(u64, Vec<Used>)>, Vec<_>) = runs
        .keys()
        .filter_map(|run| Some((*run, tokens_of(l, &reports, run)?)))
        .partition(|(run, _)| counts_apart(l, *run));
    let none_counted = match not_apart.len() {
        0 => NO_COUNT,
        _ => NOT_APART,
    };
    let used: Vec<Used> = tokens.iter().flat_map(|(_, used)| used).copied().collect();
    let all: Kinds = used
        .iter()
        .fold(Kinds::default(), |sum, (_, kinds)| sum.plus(*kinds));
    let stops = stops(&during);
    let lines = lines_merged(&during);
    let spend_per_thousand_lines_nano_usd = per_thousand_lines(&spend, &lines.0);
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
        cache_read_share: match all.total() {
            0 => Measure::unknown(none_counted),
            total => Measure::Known(share(all.cache_read, total)),
        },
        spend_by_kind: spend_by_kind(&l.prices, &used, none_counted),
        token_runs: covered(tokens.len(), runs.len()),
        token_runs_not_apart: not_apart.len(),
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
        spend_per_thousand_lines_nano_usd,
        lines_merged: lines.0,
        line_merges: lines.1,
    }
}

/// The lines the merges among `during` changed, over those that record
/// them, and the merges that sum is over and leaves out.
fn lines_merged(during: &[&Event]) -> (Measure<u64>, CoveredMerges) {
    let merges: Vec<Option<MergedLines>> = during
        .iter()
        .filter_map(|e| e.structure.merged_lines())
        .collect();
    let counted: Vec<u64> = merges
        .iter()
        .flatten()
        .map(|l| l.added + l.removed)
        .collect();
    let lines = match (merges.len(), counted.len()) {
        (0, _) => Measure::unknown(NONE_MERGED),
        (_, 0) => Measure::unknown("no merge of the phase recorded the lines it changed"),
        _ => Measure::Known(counted.iter().sum()),
    };
    let over = CoveredMerges {
        merges: counted.len(),
        left_out: merges.len() - counted.len(),
    };
    (lines, over)
}

/// `spend` for each thousand of `lines`; not known where either is not,
/// or there are no lines.
fn per_thousand_lines(spend: &Measure<u64>, lines: &Measure<u64>) -> Measure<u64> {
    match (spend, lines) {
        (Measure::Known(_), Measure::Known(0)) => Measure::unknown("the merges changed no line"),
        (Measure::Known(n), Measure::Known(lines)) => {
            Measure::Known((*n as f64 * 1000.0 / *lines as f64).round() as u64)
        }
        (Measure::Known(_), unknown) | (unknown, _) => unknown.clone(),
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
/// report gives it: none for a run with no report, or with a model that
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

/// The tokens of each kind `run` used on each of its models, with the
/// model as its usage report gives it: none for a run with no report, or
/// with a model whose output has no closing count, so that a run's
/// tokens are whole or left out.
fn tokens_of<'a>(l: &'a Loaded, reports: &Reports<'_>, run: &u64) -> Option<Vec<Used<'a>>> {
    let (seq, usage) = reported(reports, run)?;
    usage
        .models
        .iter()
        .enumerate()
        .map(|(n, tokens)| {
            let kinds = Kinds {
                input: tokens.input,
                output: tokens.output?,
                cache_read: tokens.cache_read,
                cache_write: tokens.cache_write,
            };
            Some((super::super::used_model(l, *seq, n), kinds))
        })
        .collect()
}

/// Whether the counts of each kind of token `run` reported are known to
/// be apart, by the tool its `run_started` event records (`runner`); not
/// so for a run whose record names no tool known here.
fn counts_apart(l: &Loaded, run: u64) -> bool {
    l.log_text(run, "runner")
        .and_then(|runner| crate::adapter::named(Some(runner)))
        .is_some_and(|adapter| adapter.counts_apart())
}

/// How what the tokens `used` cost at `prices` divides between the kinds
/// of token, each model's tokens at its own prices. Not known where
/// nothing was used, for the reason `none_counted`; where there are no
/// prices; where a model that used tokens has none, which the reason
/// lists; or where the whole costs nothing. A model that used no token
/// needs no price.
fn spend_by_kind(prices: &Prices, used: &[Used], none_counted: &str) -> Measure<KindSpend> {
    let used: Vec<&Used> = used.iter().filter(|(_, kinds)| kinds.total() > 0).collect();
    let lacking: Vec<&str> = used
        .iter()
        .filter(|(model, _)| model.is_none_or(|model| !prices.contains_key(model)))
        .map(|(model, _)| model.unwrap_or(NO_MODEL))
        .unique()
        .sorted()
        .collect();
    let cost = used
        .iter()
        .filter_map(|(model, kinds)| Some(prices.get((*model)?)?.of(*kinds)))
        .fold(Kinds::default(), Kinds::plus);
    match (used.len(), prices.len(), lacking.len(), cost.total()) {
        (0, ..) => Measure::unknown(none_counted),
        (_, 0, ..) => Measure::unknown("the configuration gives no price under [prices]"),
        (_, _, 1.., _) => Measure::unknown(&format!(
            "[prices] in the configuration gives no price for {}",
            lacking.join(", ")
        )),
        (.., 0) => Measure::unknown("the tokens cost nothing at the prices under [prices]"),
        (.., total) => Measure::Known(KindSpend {
            priced_nano_usd: total,
            input: share(cost.input, total),
            output: share(cost.output, total),
            cache_read: share(cost.cache_read, total),
            cache_write: share(cost.cache_write, total),
        }),
    }
}

/// Each stop among `during`, with its seat and whether its run ended on
/// a usage limit, as [`Event::run_ended_on_limit`] reads it.
fn stops<'a>(during: &[&'a Event]) -> Vec<(&'a AgentName, Option<bool>)> {
    during
        .iter()
        .filter_map(|e| e.run_ended_on_limit())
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
    let figures: [Figure; 10] = [
        ("spend", spend),
        ("spend for each merged item", |c| {
            known(&c.spend_per_merged_nano_usd, |n| usd(*n))
        }),
        ("spend for each thousand lines merged", per_thousand),
        ("runs for each merged item", |c| {
            known(&c.runs_per_merged, |n| format!("{n:.2}"))
        }),
        (
            "agent time of the writing seats for each merged item",
            |c| {
                known(&c.agent_ms_per_merged, |ms| {
                    format!("{:.2} h", *ms as f64 / crate::seats_running::HOUR_MS)
                })
            },
        ),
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
        ("cost of the tokens by kind", by_kind),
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

/// What a figure is over: `count` of `what`, and how many more it leaves
/// out, `left_out`, with what each of those `lacked`.
fn over(count: usize, left_out: usize, what: &str, lacked: &str) -> String {
    match left_out {
        0 => format!("over {count} {what}"),
        n => format!("over {count} {what}, and {n} more {lacked}"),
    }
}

/// What a figure over runs or stops, `c`, is over.
fn over_runs(c: Covered, what: &str, lacked: &str) -> String {
    over(c.runs, c.left_out, what, lacked)
}

/// The phase's spend for each thousand lines merged, the lines, and the
/// merges they are over.
fn per_thousand(c: &Cost) -> String {
    let lines = match &c.lines_merged {
        Measure::Known(n) => format!("{n} line(s) "),
        Measure::Unknown { .. } => String::new(),
    };
    format!(
        "{}, {lines}{}",
        known(&c.spend_per_thousand_lines_nano_usd, |n| usd(*n)),
        over(
            c.line_merges.merges,
            c.line_merges.left_out,
            "merge(s)",
            "recorded no count of its lines"
        )
    )
}

/// The phase's spend and the runs it is over.
fn spend(c: &Cost) -> String {
    format!(
        "{}, {}",
        known(&c.spend_nano_usd, |n| usd(*n)),
        over_runs(c.spend_runs, "run(s)", "reported no spend")
    )
}

/// The share of the phase's tokens that are cache reads, and the runs it
/// is over.
fn cache_reads(c: &Cost) -> String {
    format!(
        "{}, {}",
        known(&c.cache_read_share, |share| percent(*share, 1)),
        over_tokens(c)
    )
}

/// The runs the figures over the tokens of every kind are over, those
/// they leave out that reported no count of every kind, and those they
/// leave out that are on a tool whose counts are not known to be apart.
fn over_tokens(c: &Cost) -> String {
    let no_count = c.token_runs.left_out - c.token_runs_not_apart;
    let counted = over(
        c.token_runs.runs,
        no_count,
        "run(s)",
        "reported no count of every kind",
    );
    match c.token_runs_not_apart {
        0 => counted,
        n => format!(
            "{counted}, and {n} more on a tool whose counts of each kind are not known to be apart"
        ),
    }
}

/// How what the phase's tokens cost at the configuration's prices
/// divides between the kinds of token, what that cost is, and the runs
/// it is over. It says that the cost is the priced one and not the spend
/// reported, since the two need not agree.
fn by_kind(c: &Cost) -> String {
    format!(
        "{}, {}",
        known(&c.spend_by_kind, |k| format!(
            "input {}, output {}, cache read {}, cache write {} of {} priced by [prices], not of \
             the spend reported",
            percent(k.input, 1),
            percent(k.output, 1),
            percent(k.cache_read, 1),
            percent(k.cache_write, 1),
            usd(k.priced_nano_usd)
        )),
        over_tokens(c)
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
        over_runs(c.stops, "stop(s)", "did not record how its run ended")
    )
}
