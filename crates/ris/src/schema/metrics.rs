//! Measurements derived from the event log.

use std::collections::BTreeMap;

use ris_core::ids::{AgentName, ItemId, PhaseId};
use ris_core::primitives::{ModelTokens, PushSource};
use schemars::JsonSchema;
use serde::Serialize;

use super::{ItemTokens, KindReview, RaisedByReview};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Measure<T> {
    Known(T),
    Unknown { unknown: String },
}

impl<T> Measure<T> {
    pub fn unknown(reason: &str) -> Self {
        Self::Unknown {
            unknown: reason.to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemMetrics {
    pub item: ItemId,
    pub to_done_ms: Measure<u64>,
    pub to_merge_ms: Measure<u64>,
    pub to_phase_close_ms: Measure<u64>,
    /// From the item's adding to its phase's push, where one is
    /// recorded.
    pub to_push_ms: Measure<u64>,
    pub failed_checks: usize,
    pub refused_merges: BTreeMap<String, usize>,
    pub findings: usize,
    pub rework: Rework,
    pub runs: Vec<u64>,
    /// How many runs `runs` lists, as a phase's `run_count`.
    pub run_count: usize,
    pub seats: Vec<AgentName>,
    pub models: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<ItemTokens>>,
    pub output_tokens: Measure<u64>,
}

#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
pub struct Rework {
    pub within_phase: Vec<ItemId>,
    pub after_phase: Vec<ItemId>,
    pub unscoped: Vec<ItemId>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RunSizes {
    pub largest: Measure<u64>,
    pub median: Measure<f64>,
}

/// What a phase's total of its items' times to a point covers.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Covers {
    /// How many of the phase's items the sum is over.
    pub items: usize,
    /// How many it leaves out, by reason: `retired`, `superseded`,
    /// `not_finished`, `not_merged`, or `no_time` for an item that
    /// reached the point with no event time to measure by. A reason no
    /// item has is not listed.
    pub left_out: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Totals {
    pub output_tokens: Measure<u64>,
    /// The sum over the phase's items that have finished; not known
    /// only where none has.
    pub to_done_ms: Measure<u64>,
    pub to_done_covers: Covers,
    /// The sum over the phase's items that have merged; not known only
    /// where none has.
    pub to_merge_ms: Measure<u64>,
    pub to_merge_covers: Covers,
    pub to_phase_close_ms: Measure<u64>,
    pub to_push_ms: Measure<u64>,
    pub failed_checks: usize,
    pub refused_merges: usize,
    pub findings: usize,
    pub rework_within_phase: usize,
    pub rework_after_phase: usize,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseMetrics {
    pub phase: PhaseId,
    pub reviews: Vec<KindReview>,
    /// The spot check, as a row of `reviews`: recorded, skipped at the
    /// close, or neither.
    pub spot_check_review: KindReview,
    pub review_items: Vec<RaisedByReview>,
    pub items: Vec<ItemId>,
    pub totals: Totals,
    /// From the phase's close to its push, where one is recorded.
    pub close_to_push_ms: Measure<u64>,
    /// How the push was learned; null where none is recorded. A
    /// `first_seen` push's time is when ris first saw it, not when it
    /// arrived.
    pub push_source: Option<PushSource>,
    pub runs: Vec<u64>,
    pub run_count: usize,
    pub turns: RunSizes,
    pub largest_prompt: RunSizes,
    pub by_seat: BTreeMap<AgentName, Measure<TokenTotals>>,
    pub by_model: Vec<ModelUsage>,
    pub usage_notes: Vec<String>,
    pub items_added: Vec<ItemId>,
    pub decisions_raised: usize,
    pub decisions_taken: BTreeMap<String, usize>,
    /// How the substantive decisions seats raised for the person while
    /// the phase was open were written, by the seat that raised them; a
    /// seat that raised none and was refused none is absent.
    pub decisions_written: BTreeMap<AgentName, DecisionsWritten>,
    pub steps: BTreeMap<String, u64>,
    pub answers: BTreeMap<String, u64>,
    pub usage_limits: UsageLimits,
}

/// What the agent tools' usage limits came to while a phase was open,
/// counted from the events written in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct UsageLimits {
    /// The runs the supervisor started because the time a seat's
    /// previous run, stopped on its usage limit, recorded for the limit
    /// to reset had come (`at_reset` on `run_started`, after a
    /// `run_stopped` with `resets_at`). A start once a hold near the
    /// limit ends is not among them.
    pub restarts: usize,
    /// The checkpoints made of work a seat left unfinished when its run
    /// ended on a usage limit (`checkpoint_made`).
    pub checkpoints: usize,
    /// The attempts at one that made none (`checkpoint_refused`).
    pub checkpoints_refused: usize,
    /// The items taken from a seat stopped on a usage limit for another
    /// seat to take (`item_passed_on`).
    pub passed_on: usize,
    /// Each item a seat held when its run ended on a usage limit (an
    /// item a checkpoint was due for), a row for each such stop.
    pub held: Vec<HeldAtLimit>,
}

/// An item a seat held when its run ended on a usage limit, and for how
/// long it held it stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct HeldAtLimit {
    pub item: ItemId,
    pub seat: AgentName,
    /// From the run's end to what `until` names; 0 for an item passed
    /// on, which ris takes from the seat before it records the stop.
    pub held_ms: Measure<u64>,
    pub until: HeldUntil,
}

/// What ended a stopped seat's hold on an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HeldUntil {
    /// The seat's next run started.
    Restarted,
    /// ris passed the item on to another seat.
    PassedOn,
    /// The item left the seat otherwise: returned to ready, set aside,
    /// merged or retired.
    Left,
    /// Nothing yet: the seat still holds it stopped, or its run's stop
    /// is not recorded yet.
    StillHeld,
}

/// How the substantive decisions seats raised for the person were
/// written: counts of one seat's in a phase, or of every seat's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DecisionsWritten {
    /// The substantive decisions raised.
    pub raised: usize,
    /// Those of them whose first reading by an auditor, against the
    /// points of the standard only a reader checks, passed.
    pub passed_first_reading: usize,
    /// Those of them whose case was attached again after it was first
    /// attached.
    pub case_replaced: usize,
    /// The substantive decisions `ris` refused as they were raised, for
    /// the points of the standard a program checks. None of them was
    /// raised, so none is among `raised`.
    pub refused_at_raising: usize,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ModelUsage {
    pub model: Option<String>,
    pub tokens: TokenTotals,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TokenTotals {
    pub input: u64,
    pub output: Measure<u64>,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning_output: Measure<u64>,
    pub spend_nano_usd: Measure<u64>,
}

impl From<ModelTokens> for TokenTotals {
    fn from(t: ModelTokens) -> Self {
        Self {
            input: t.input,
            output: t
                .output
                .map(Measure::Known)
                .unwrap_or_else(|| Measure::unknown("run has no closing output count")),
            cache_read: t.cache_read,
            cache_write: t.cache_write,
            reasoning_output: t.reasoning_output.map(Measure::Known).unwrap_or_else(|| {
                Measure::unknown("one or more runs did not report reasoning output")
            }),
            spend_nano_usd: t
                .spend_nano_usd
                .map(Measure::Known)
                .unwrap_or_else(|| Measure::unknown("one or more runs did not report spend")),
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Metrics {
    Item(Box<ItemMetrics>),
    Phase(Box<PhaseMetrics>),
}
