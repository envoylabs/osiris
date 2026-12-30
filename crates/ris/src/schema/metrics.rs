//! Measurements derived from the event log.

use std::collections::BTreeMap;

use ris_core::ids::{Actor, AgentName, CheckId, ItemId, PhaseId};
use ris_core::primitives::{CheckStage, ModelTokens, PushSource};
use schemars::JsonSchema;
use serde::Serialize;

use super::{ItemTokens, KindReview, RaisedByReview};

#[cfg(test)]
#[path = "tests/metrics.rs"]
mod tests;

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

    /// The known value given by `f`, or the same reason it is not known.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Measure<U> {
        self.and_then(|value| Measure::Known(f(value)))
    }

    /// The measure `f` gives from the known value, or the same reason it
    /// is not known.
    pub fn and_then<U>(self, f: impl FnOnce(T) -> Measure<U>) -> Measure<U> {
        match self {
            Self::Known(value) => f(value),
            Self::Unknown { unknown } => Measure::Unknown { unknown },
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

/// How a phase grew against how it merged, and the rework its items
/// brought after them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Growth {
    /// The phase's tally, as `ris report --json` gives it.
    pub tally: crate::render::Tally,
    /// The merges made while the phase was open for each item it
    /// opened with; not known for a phase that opened with none.
    pub merged_per_opened_with: Measure<f64>,
    /// The items added with a reworks link (`ris item add --reworks`)
    /// to an item tagged for the phase, counted from the link alone:
    /// an item added to fix merged work without the link is not among
    /// them.
    pub reworks: usize,
    /// `reworks` for each item tagged for the phase that has merged;
    /// not known where none has.
    pub reworks_per_merged: Measure<f64>,
    /// The items in the longest chain of reworks that starts at an item
    /// tagged for the phase, that item among them: three for a fix of a
    /// fix of an item. Zero where no item of the phase is reworked.
    pub longest_rework_chain: usize,
    /// Of the items added to the phase itself while it was open (the
    /// tally's `added_to_phase`), those that rework nothing and depend
    /// on nothing: beside a low `reworks`, it says how many adds could
    /// have carried a link and carry none.
    pub added_unlinked: usize,
}

/// What a phase cost, in the few figures its measurements open with,
/// over the runs started while it was open.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Cost {
    /// The merges made while the phase was open, as its tally counts
    /// them: what each figure "for each merged item" divides by.
    pub merged: usize,
    /// The spend of the runs that reported one, summed; not known where
    /// none did.
    pub spend_nano_usd: Measure<u64>,
    /// The runs `spend_nano_usd` is over, and those it leaves out: a run
    /// with no usage report, or one a model of which reported no spend.
    pub spend_runs: Covered,
    /// `spend_nano_usd` for each of `merged`; not known where the spend
    /// is not, or nothing merged.
    pub spend_per_merged_nano_usd: Measure<u64>,
    /// The phase's runs, every one, for each of `merged`, to a
    /// hundredth; not known where nothing merged.
    pub runs_per_merged: Measure<f64>,
    /// The time the writing seats had a run going while the phase was
    /// open (each seat's `running_ms` in `waiting_to_merge`, summed), for
    /// each of `merged`, in milliseconds; not known where nothing merged.
    pub agent_ms_per_merged: Measure<u64>,
    /// Each model's share of `spend_nano_usd`, the largest first: a
    /// fraction to a thousandth. Empty where no spend is known.
    pub spend_by_model: Vec<ModelShare>,
    /// Each seat's share of `spend_nano_usd`, the same way.
    pub spend_by_seat: BTreeMap<AgentName, f64>,
    /// Cache reads as a share of the tokens of every kind (input,
    /// output, cache read and cache write, added up as the tool counts
    /// each), a fraction to a thousandth, over the runs of `token_runs`;
    /// not known where no such run reported every kind. A run counts
    /// only where its tool's counts of each kind are known to be apart,
    /// none part of another, since a sum across kinds that overlap counts
    /// a token twice.
    pub cache_read_share: Measure<f64>,
    /// The runs `cache_read_share` is over, and those it leaves out: a
    /// run with no usage report, with no closing count of its output, or
    /// on a tool whose counts of each kind are not known to be apart.
    pub token_runs: Covered,
    /// Of the runs `token_runs` leaves out, those that reported every
    /// kind on a tool whose counts of each kind are not known to be
    /// apart. The tool is the one that started the run, as its
    /// `run_started` event records it (`runner`); a run whose record
    /// names no tool known here is among them.
    pub token_runs_not_apart: usize,
    /// The runs that ended on their agent tool's usage limit, by seat: a
    /// stop recorded as one (`usage_limit` on `run_stopped`), or one that
    /// records when its limit resets (`resets_at`). A seat with none is
    /// absent.
    pub ended_on_limit: BTreeMap<AgentName, usize>,
    /// The stops `ended_on_limit` is counted over, and those it leaves
    /// out, which do not record how the run ended.
    pub stops: Covered,
    /// The lines the merges made while the phase was open changed (each
    /// merge's `lines_added` and `lines_removed` on `item_merged`, added
    /// up), over the merges that record them; not known where nothing
    /// merged, or no merge recorded them.
    pub lines_merged: Measure<u64>,
    /// The merges `lines_merged` is over, and those it leaves out, which
    /// record no count of their lines.
    pub line_merges: CoveredMerges,
    /// `spend_nano_usd` for each thousand of `lines_merged`; not known
    /// where either is not, or the merges changed no line. The spend is
    /// that of every run that reported one, and the lines those of the
    /// merges that record them, so where `line_merges` leaves merges out
    /// the figure is higher than the phase's whole change would give.
    pub spend_per_thousand_lines_nano_usd: Measure<u64>,
    /// How the cost of the phase's tokens divides between the kinds of
    /// token, at the prices the project's configuration gives
    /// (`[prices."<model>"]`), over the runs of `token_runs`. It is a
    /// share of what those tokens cost at those prices and not of
    /// `spend_nano_usd`, the spend the tools reported, and the two need
    /// not agree. Not known where the configuration gives no price, where
    /// a model that used tokens has none (the reason lists each such
    /// model), where no run reported every kind, or where the tokens cost
    /// nothing at the prices given.
    pub spend_by_kind: Measure<KindSpend>,
}

/// What a phase's tokens cost at the configuration's prices, and each
/// kind of token's share of it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct KindSpend {
    /// The tokens of every kind, each model's at its own prices, in
    /// billionths of a US dollar: what the shares are shares of.
    pub priced_nano_usd: u64,
    /// The input tokens' share, a fraction to a thousandth, as the three
    /// beside it.
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

/// How many of a phase's runs a figure is over, and how many it leaves
/// out because they do not record what it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Covered {
    pub runs: usize,
    pub left_out: usize,
}

/// How many of a phase's merges a figure is over, and how many it leaves
/// out because they do not record what it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CoveredMerges {
    pub merges: usize,
    pub left_out: usize,
}

/// One model's share of a phase's spend.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ModelShare {
    /// The model as the run's usage report gives it; null where it gives
    /// none.
    pub model: Option<String>,
    pub share: f64,
}

/// The cost of the phase before another.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct CostBefore {
    pub phase: PhaseId,
    pub cost: Cost,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseMetrics {
    pub phase: PhaseId,
    /// The lines `ris metrics` and the Metrics view open with: what the
    /// phase cost (`cost`), each figure with that of the phase before
    /// (`cost_before`) beside it.
    pub opening: Vec<String>,
    /// What the phase cost.
    pub cost: Cost,
    /// What the phase before it cost: the phase with the next lower
    /// number. Null for the first phase.
    pub cost_before: Option<CostBefore>,
    /// How the phase grew against how it merged.
    pub growth: Growth,
    pub reviews: Vec<KindReview>,
    /// The spot check, as a row of `reviews`: recorded, skipped at the
    /// close, or neither.
    pub spot_check_review: KindReview,
    /// The person's leaps in the phase, and the items their answers
    /// added.
    pub leaps: crate::schema::LeapTotals,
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
    /// The items of `items_added` counted by who added them: the person
    /// first, then each seat by its name, then those whose adding does
    /// not record who added them (`by` null), each present only where it
    /// added one.
    pub added_by: Vec<AddedBy>,
    pub decisions_raised: usize,
    pub decisions_taken: BTreeMap<String, usize>,
    /// How the substantive decisions seats raised for the person while
    /// the phase was open were written, by the seat that raised them; a
    /// seat that raised none and was refused none is absent.
    pub decisions_written: BTreeMap<AgentName, DecisionsWritten>,
    /// How often work was spent on something not checked first.
    pub not_checked_first: NotCheckedFirst,
    pub steps: BTreeMap<String, u64>,
    pub answers: BTreeMap<String, u64>,
    pub usage_limits: UsageLimits,
    pub where_time_went: WhereTimeWent,
    /// What the phase did at each number of writing seats with a run
    /// going, the fewest first (`crate::seats_running`): a number at
    /// which no time was spent and nothing merged is absent.
    pub by_seats_running: Vec<AtSeats>,
    /// For each writing seat that had a run going while the phase was
    /// open, or an item of the phase handed over and not yet merged, its
    /// running time and the time it was tied up waiting to merge.
    pub waiting_to_merge: BTreeMap<AgentName, SeatWaiting>,
}

/// How many of a phase's added items one adder added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AddedBy {
    /// The person or a seat; null for items whose adding was recorded
    /// before the log recorded who added an item.
    pub by: Option<Actor>,
    /// The items it added that correct no merged item's work.
    pub items: usize,
    /// The items it added that correct a merged item's work
    /// (`ris item add --reworks`), counted apart from `items`.
    pub reworks: usize,
}

/// Where the time of a phase's items went between their adding and
/// their merge, step by step, and how full the line of merges was,
/// worked out from the events the log records for them.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct WhereTimeWent {
    /// The hand-overs of the phase's items (`item_handed_over`), each
    /// counted.
    pub hand_overs: usize,
    /// The phase's items handed over at least once.
    pub items_handed_over: usize,
    /// Those of them handed over more than once.
    pub items_handed_over_again: usize,
    /// From an item's adding to its first claim, one for each item.
    pub added_to_claimed: StepTimes,
    /// From the claim, or from the failure of the hand-over before, to
    /// a hand-over, one for each hand-over.
    pub claimed_to_handed_over: StepTimes,
    /// From a hand-over to its checks passed on the commit handed over
    /// (`item_done`), one for each hand-over.
    pub handed_over_to_checks_passed: StepTimes,
    /// From a merge's asking to the start of its turn, one for each
    /// turn.
    pub asked_to_turn: StepTimes,
    /// From the start of a turn to its end, one for each turn.
    pub turn: StepTimes,
    /// The turns of the phase's items' merges that have ended: the
    /// merge at the head of the line, from when it came to the head to
    /// when it left the line, made, refused or gone.
    pub turns: usize,
    pub turns_merged: usize,
    /// The turns that ended refused, by the reason of the refusal.
    pub turns_refused: BTreeMap<String, usize>,
    /// The turns whose merge left the line neither made nor refused.
    pub turns_left: usize,
    /// The turns in which a check ran on the rebased tree.
    pub turns_rechecked: Measure<usize>,
    /// The time of each check at each stage, over the phase's items.
    pub checks: Measure<Vec<CheckTimes>>,
    /// How much of the phase's building window a turn was running in.
    pub line: Measure<LineUse>,
}

/// One step of an item's way to its merge, over each time a phase's
/// items took it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct StepTimes {
    /// How many times the step is measured, and so summed.
    pub measured: usize,
    pub median_ms: Measure<f64>,
    pub total_ms: Measure<u64>,
    /// The times the step is left out of the sum, by reason:
    /// `not_claimed`, `no_claim_or_failure_before_it`, `check_failed`,
    /// `no_item_done`, or `no_time` where no event time measures it. A
    /// reason nothing has is not listed.
    pub left_out: BTreeMap<String, usize>,
}

/// How long one check took at one stage, from its `check_started` to
/// its `check_ran`.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct CheckTimes {
    pub check: CheckId,
    pub stage: CheckStage,
    pub runs: usize,
    pub median_ms: f64,
}

/// How full the line of merges was in a phase's building window, from
/// its opening to its last merge.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct LineUse {
    pub window_ms: u64,
    /// The part of the window in which a turn of any item was running.
    pub busy_ms: u64,
    /// `busy_ms` over `window_ms`.
    pub busy_share: f64,
}

/// What the agent tools' usage limits came to while a phase was open,
/// counted from the events written in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct UsageLimits {
    /// The runs the supervisor started at the reset of the usage limit a
    /// seat's previous run stopped on (`at_reset` on `run_started`, after
    /// a `run_stopped` recorded as on a limit by `usage_limit`, or one
    /// that does not say and records `resets_at`). A start once a hold
    /// near the limit ends is not among them.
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
    /// How often each seat held back near its usage limit while the
    /// phase was open, and for how long, by seat; a seat that did not
    /// hold back is absent, so a phase in which none did gives none.
    pub held_back: BTreeMap<AgentName, HeldBack>,
}

/// An item a seat held when its run ended on a usage limit, and for how
/// long it held it stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct HeldAtLimit {
    pub item: ItemId,
    pub seat: AgentName,
    /// From the run's end to what `until` gives; 0 for an item passed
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

/// How often one seat held back near its usage limit in a phase, and
/// for how long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct HeldBack {
    /// The holds that began while the phase was open (`hold_began`).
    pub times: usize,
    /// The time from the beginning of each of them to its end
    /// (`hold_ended`), summed; not known while one of them has not
    /// ended.
    pub held_ms: Measure<u64>,
}

/// What a phase did while one number of writing seats had a run going.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct AtSeats {
    /// The number of writing seats with a run going; 0 is the time no
    /// such seat ran.
    pub seats: usize,
    /// The time the phase spent at that number, in milliseconds.
    pub ms: u64,
    /// The items that merged while that number of seats ran.
    pub merged: usize,
    /// `merged` for each hour of `ms`, to a hundredth; not known where
    /// no time was spent at the number.
    pub merged_per_hour: Measure<f64>,
}

/// A seat's time in a phase: its running time, and the time an item of
/// the phase it held was handed over and not yet merged.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct SeatWaiting {
    /// The time the seat had a run going while the phase was open, in
    /// milliseconds; 0 for a seat here only for its `tied_up_ms`.
    pub running_ms: u64,
    /// Superseded by `tied_up_ms`. The part of `running_ms` in which an
    /// item the seat held, of any phase, was done and not yet merged or
    /// refused, in milliseconds, the wait having no bound. A seat is not
    /// running while its item waits, so this is 0 for a seat with no
    /// item left done from an earlier phase, and all of `running_ms` for
    /// one with such an item.
    pub waiting_ms: u64,
    /// Superseded by `tied_up_share`. `waiting_ms` as a share of
    /// `running_ms`, to a hundredth: 0.5 is half; 0 where `running_ms`
    /// is 0.
    pub share: f64,
    /// The time, inside the phase's time, in which an item of the phase
    /// the seat held was handed over (`item_handed_over`, which `ris
    /// done` records before the item's checks run) and not yet merged or
    /// refused, whether the seat had a run going or not, in
    /// milliseconds: the time the seat was tied to its own checks and
    /// merge. Only a hand-over whose checks passed (`item_done`) is
    /// counted.
    pub tied_up_ms: u64,
    /// `tied_up_ms` as a share of the phase's time, to a hundredth: 0.5
    /// is half.
    pub tied_up_share: f64,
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

/// How often work in a phase was spent on something not checked first,
/// counted from the events written while the phase was open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct NotCheckedFirst {
    /// The items retired (`items_retired`), by the kind each retire
    /// records.
    pub retired: RetiredByKind,
    /// The claims (`item_claimed`) that ended with the item released by
    /// someone (an `item_ready` that records `by`) or retired, with no
    /// commit handed over since the claim (`item_handed_over`). A claim
    /// ris ended by passing the item on from a seat stopped on a usage
    /// limit is not among them, nor one a decision raised about the item
    /// set aside (an `item_blocked` on a decision), whatever followed.
    pub claims_ended_with_no_commit: usize,
    /// The decisions whose first reading by an auditor (`decision_read`)
    /// was recorded in the phase and failed the point `facts-checked`.
    pub decisions_failed_facts_checked: usize,
    /// The claims whose brief said that merged work had changed code the
    /// item cites since it was written (`cited_change_shown`).
    pub claims_shown_cited_change: usize,
}

/// A phase's retired items, counted by why each left the work, as the
/// retire records it (`kind` on `items_retired`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RetiredByKind {
    /// Merged work already did what the item asked.
    pub built: usize,
    /// Another item asked for the same work.
    pub duplicate: usize,
    /// The work was no longer wanted.
    pub unwanted: usize,
    /// The retire records no kind: none was given, or it was written
    /// before retires recorded one.
    pub kind_not_recorded: usize,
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
