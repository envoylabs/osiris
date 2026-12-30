//! The `--json` contract as types, and the JSON Schema generated from
//! them.
//!
//! Every command's `data` is one of the types here (or a core type),
//! and [`Output::of`](crate::render::Output::of) takes nothing else, so
//! what a command prints and what the schema says of it come from the
//! same declaration and cannot drift. [`document`] assembles the schema
//! for format 1: the envelope, the error, and each command's data under
//! `$defs` as `data.<command>`, with spaces in a command written `_`
//! (`data.phase_open`), and the document each page draws as
//! `page.<page>`. `ris schema` prints it, and it is committed at
//! [`PATH`]; a test regenerates it and fails when the file differs.
//!
//! The schema describes what `ris` writes. Within a format, keys are
//! added and never removed, renamed or reshaped, so the objects here
//! are open: a client validating against an older copy of the schema
//! accepts a document from a newer `ris` of the same format.

use ris_core::event::Event;
use ris_core::ids::{
    ActionId, Actor, AgentName, CheckId, CommitHash, DecisionId, EvidenceId, Hash, ItemId,
    MessageId, PhaseId,
};
use ris_core::primitives::{Blocker, DecisionClass, MessageKind};
use ris_core::refusal::Refusal;
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde_json::{Value, json};

pub mod metrics;

use crate::config::Role;
use crate::render::JSON_FORMAT;

/// Where the schema is committed, relative to the repository root.
pub const PATH: &str = "docs/json.schema.json";

// ---- records shared by several commands ----

/// An item.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Item {
    pub id: ItemId,
    /// Its phase tag: the phase it is in or is planned for; null when
    /// it has none, which is the backlog.
    pub phase: Option<PhaseId>,
    pub goal: String,
    /// `ready`, `claimed`, `blocked`, `done`, `merged`, `superseded` or
    /// `retired`.
    pub state: &'static str,
    pub checks: Vec<CheckId>,
    pub depends_on: Vec<ItemId>,
    pub audited_by: Vec<AgentName>,
    /// The seat holding it, when claimed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentName>,
    /// What it waits on, when blocked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_on: Option<Vec<Blocker>>,
    /// Its evidence, when done or merged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<EvidenceId>>,
    /// Its commit, when merged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitHash>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<ItemId>,
    /// Why the person retired it, when retired.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retired_reason: Option<String>,
    /// The unmerged items a ready item depends on, when there are any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_on: Option<Vec<ItemId>>,
    /// The decisions it carries out, in id order; absent when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub carries: Vec<DecisionId>,
    /// The merged item whose work it corrects; absent when it cites
    /// none. Unlike `depends_on`, it holds nothing back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reworks: Option<ItemId>,
    /// Who added it, the person or a seat; in `ris show I-n` only, and
    /// absent there where the log does not record it, for an item added
    /// before the log recorded who added one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_by: Option<Actor>,
    /// The items added to correct its merged work, in the order added;
    /// in `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reworked_by: Option<Vec<ItemId>>,
    /// The decisions about it; in `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decisions: Option<Vec<Decision>>,
    /// Each run of one of its checks; in `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_runs: Option<Vec<CheckRun>>,
    /// The messages about it, or about an item it replaced, that the
    /// reader did not send, newest first; in `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<Message>>,
    /// The tokens the runs that worked it used on it, by seat and model,
    /// summed over the runs, as their `run_used` events give them to it;
    /// in `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<ItemTokens>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<metrics::ItemMetrics>,
    /// The checkpoint that stands for it; absent when none does. In
    /// `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Checkpoint>,
    /// Where the work stood when ris passed the item on from a seat
    /// stopped on a usage limit; absent when it was not passed on. In
    /// `ris show I-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed_on: Option<PassedOn>,
    /// The files its goal cites that merged work has changed since it
    /// was added, in path order; empty when none has. In `ris show I-n`
    /// and `ris report` only, and absent there for an item that is
    /// merged, superseded or retired, and where git could not be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cited_changed: Option<Vec<CitedChange>>,
}

/// A file an item's goal cites, changed by merges recorded after the
/// item was added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CitedChange {
    /// The file, relative to the repository root, as the goal cites it.
    pub path: String,
    /// The items whose merged commits changed it, in the order merged.
    pub by: Vec<ItemId>,
}

/// A checkpoint: the work a seat left unfinished on an item when its run
/// ended on its agent tool's usage limit, which ris committed to a branch
/// named for the item. The commit is ris's and no item's: `ris merge`
/// does not take it. The latest for an item stands until the item
/// merges, is retired or is superseded, when the branch is removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Checkpoint {
    pub item: ItemId,
    /// The branch the commit is the tip of.
    pub branch: String,
    /// The seat whose work it is.
    pub seat: AgentName,
    pub commit: CommitHash,
    /// The seat's worktree held an unfinished rebase or unmerged paths,
    /// which stay there: the commit holds what the seat's branch held
    /// and nothing of the worktree. False where it holds the worktree's
    /// changed and new files.
    pub left_unmerged: bool,
    /// The checkpoint of the item made before this one, where the commit
    /// keeps it as its second parent: the commit's own tree holds that
    /// one's work only where the seat had taken it in. Left out where it
    /// keeps none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keeps: Option<CommitHash>,
}

/// An item ris took from a seat whose run ended on its agent tool's
/// usage limit and returned to ready, for another seat to build on its
/// checkpoint (`[runner] pass_on_after`): the latest such, until the
/// item merges, is retired or is superseded. A note of where the work stood, made by rule and by no
/// agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PassedOn {
    /// The seat it was taken from.
    pub from: AgentName,
    /// When, in milliseconds since the Unix epoch.
    pub at: u64,
    /// When the seat's limit resets, in milliseconds since the Unix
    /// epoch; absent where its tool gave no time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// The files its checkpoint changes from where the seat's branch left
    /// the phase's work; absent where they were not recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    /// The last of the seat's own words in the run that stopped; absent
    /// where it said nothing or the words did not pass the text checks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

/// An attempt at a checkpoint of an item that made none, with no later
/// one that made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CheckpointRefused {
    pub item: ItemId,
    /// Why none was made: where its commit failed the scan a commit must
    /// pass, by place and kind, or what git said.
    pub why: String,
}

/// The tokens one seat's runs on one model used on an item.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemTokens {
    pub seat: AgentName,
    /// The model, in the agent tool's own naming; null where the runs'
    /// output gives none.
    pub model: Option<String>,
    /// Exactly the item's. A count is null where a run that gave it
    /// some could not say it (a run with no closing report gives no
    /// output tokens).
    pub exact: ris_core::primitives::ModelTokens,
    /// What was used across this item's work and other work and not
    /// divided, so given to none: one entry for each set of items it
    /// was used across, this item among them, in the order first met
    /// in the log.
    pub shared: Vec<SharedTokens>,
}

/// Tokens used across the work on several items, or on one item and
/// work that was no item's, and given to none of them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SharedTokens {
    pub items: Vec<ItemId>,
    pub tokens: ris_core::primitives::ModelTokens,
}

/// One run of a check against an item.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CheckRun {
    pub check: CheckId,
    pub passed: bool,
    pub evidence: EvidenceId,
}

/// A decision.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Decision {
    pub id: DecisionId,
    pub class: DecisionClass,
    pub by: Actor,
    pub about: Option<ItemId>,
    pub question: String,
    pub options: Vec<String>,
    /// The recommended option's number.
    pub recommended: usize,
    /// `open`, `sent_back` (the person sent it back to its raiser to be
    /// written again, and it is out of their queue), `taken` or
    /// `superseded`.
    pub state: &'static str,
    /// Who sent it back and what they found unclear, while it is sent
    /// back; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_back: Option<SentBack>,
    /// Whether it has a full case (`ris eli5`).
    pub explained: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_by: Option<Actor>,
    /// The option taken; one past the offered options for an answer
    /// outside them, which is then in `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
    /// The sequence number of the event that raised it; in
    /// `ris show D-n` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raised_at_event: Option<u64>,
    /// The items that carry it out, cited when they were added or in
    /// its follow-up, in id order; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub carried_by: Vec<ItemId>,
    /// What follows from it once taken; absent for a decision that is
    /// open, mechanical, or was taken before follow-ups were recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
}

/// A decision sent back to its raiser as unclear.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SentBack {
    pub by: Actor,
    /// What the person found unclear, in their words.
    pub why: String,
}

/// What follows from a taken substantive decision.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FollowUp {
    /// `queued` (nothing follows from it yet), `held` (someone is
    /// following it up) or `done`; `unrecorded` only where a command's
    /// answer cites a decision with nothing recorded.
    pub state: &'static str,
    /// Who holds it, when held; who recorded it, when done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<Actor>,
    /// The items recorded as carrying it out, when done; empty when
    /// none is needed, with `why`.
    pub items: Vec<ItemId>,
    /// Why no item is needed, when done with none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// A person action.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Action {
    pub id: ActionId,
    pub by: Actor,
    pub what: String,
    pub done_when: String,
    pub blocks: Vec<ItemId>,
    pub informs: Vec<ItemId>,
    /// `open` or `done`.
    pub state: &'static str,
    /// The command that closes it when it passes, if it has one.
    pub check: Option<String>,
    /// Present once done; null when it was closed without a note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<EvidenceId>>,
}

/// A message to a seat.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Message {
    pub id: MessageId,
    pub from: Actor,
    pub to: AgentName,
    pub kind: MessageKind,
    pub about: Option<ItemId>,
    pub body: String,
}

/// A decision's full case.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Case {
    pub decision: Decision,
    /// Null when no explanation is recorded.
    pub explanation: Option<Explanation>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Explanation {
    pub by: Actor,
    pub summary: String,
    pub options: Vec<ExplainedOption>,
    /// Why the recommendation is the recommendation.
    pub why: String,
    /// The facts the case rests on, those checked first; empty for a
    /// case that lists none.
    pub facts: Vec<CaseFact>,
    /// Why the case rests on no fact, where it says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_facts: Option<String>,
}

/// A fact a decision's case rests on.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CaseFact {
    pub fact: String,
    /// Whether it was checked.
    pub checked: bool,
    /// How it was checked, as cited (`path:line`, `event <n>`, an id, or
    /// `ran <command>`); for one not checked, why not.
    pub how: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ExplainedOption {
    pub option: usize,
    pub text: String,
    pub pros: Vec<String>,
    pub cons: Vec<String>,
}

/// What waits on what.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// How many nodes have no edge.
    pub unlinked: usize,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct GraphNode {
    /// An item's, decision's or action's id.
    pub id: String,
    pub state: &'static str,
    /// An item's phase.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<PhaseId>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    /// `blocks`, `informs`, `met` or `reworks`.
    pub kind: &'static str,
}

// ---- each command's data ----

/// `ris ready`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Ready {
    pub ready: Vec<Item>,
}

/// `ris inbox`: the person's, or a seat's.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Inbox {
    Person {
        decisions: Vec<Decision>,
        actions: Vec<Action>,
        /// What running the person's action checks did; in the
        /// command's own data, not where an inbox is part of another.
        #[serde(skip_serializing_if = "Option::is_none")]
        checks: Option<Vec<String>>,
    },
    Seat {
        /// The items it has in hand: those it claimed, and those it
        /// finished (done) that have not merged.
        holding: Vec<Item>,
        /// For each item in `holding`, in its order, what it needs next.
        next: Vec<HeldNext>,
        /// The decisions the seat raised that the person sent back to
        /// it as unclear, in the order raised, each to be written again
        /// with `ris decision rewrite`.
        sent_back: Vec<Decision>,
        /// The decisions whose case the seat is to attach again for an
        /// auditor's failed reading, in the order of `messages`: those
        /// in the person's queue whose reading is of the case they have
        /// now. Left out where there is none.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        case_again: Vec<CaseAgain>,
        /// Every message sent to the seat, oldest first.
        messages: Vec<Message>,
        /// The ids of the current messages, newest first: those about
        /// an item that is not merged, retired or superseded, and those
        /// sent since the open phase opened. The text shows only these
        /// unless `--all` is given.
        current: Vec<MessageId>,
        /// How many of `messages` are not current.
        earlier: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        checks: Option<Vec<String>>,
    },
}

/// What an item a seat has in hand needs next.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct HeldNext {
    pub item: ItemId,
    /// In words, ending in the command that carries it on, `ris done`,
    /// after its commit where the seat's branch has none, or its fix
    /// where its hand-over failed; while it is handed over, the end of
    /// the session.
    pub next: String,
}

/// A decision whose case its raiser is to attach again, for the failed
/// reading whose finding is `finding`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CaseAgain {
    pub decision: DecisionId,
    /// The message that carried the reading's finding.
    pub finding: MessageId,
    /// In words, holding the command that attaches the case again,
    /// as the text gives it under the finding.
    pub next: String,
}

/// `ris report`: the phase report, or that there is no phase yet.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Report {
    Phase(Box<PhaseReport>),
    NoPhase {
        /// Null: no phase has been opened.
        phase: (),
    },
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot_check: Option<SpotTotals>,
    pub phase: PhaseHead,
    pub items: Vec<Item>,
    pub tally: crate::render::Tally,
    pub substantive: Vec<Decision>,
    pub mechanical: Vec<Decision>,
    /// How many messages the log holds.
    pub messages: usize,
    pub answered_outside_options: usize,
    pub merged_ahead: Vec<MergedAhead>,
    /// How many items the person has retired, in the whole project.
    pub retired: usize,
    pub log: LogHead,
    pub report: Hash,
    pub previous_report: Hash,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseHead {
    pub id: PhaseId,
    pub goal: String,
    /// `open` or `closed`.
    pub state: &'static str,
    /// The name the phase's branch was given when it opened (`ris
    /// phase open --branch`); null where it took the default,
    /// `phase/P-n`.
    pub branch: Option<String>,
}

/// An item merged before a person action that informs it was done.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MergedAhead {
    pub item: ItemId,
    pub action: ActionId,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LogHead {
    pub len: u64,
    pub head: Hash,
}

/// `ris summary`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Summary {
    pub inbox: Inbox,
    pub graph: Graph,
    pub report: Report,
    pub ready: Ready,
    /// Whether `--all` was given.
    pub all: bool,
    /// The open phase's state in one line and as counts; `null` with
    /// no phase open.
    pub phase_state: Option<PhaseState>,
    /// With no phase open, the phase the next `ris phase open` opens
    /// and the items tagged for it; `null` with a phase open.
    pub next_phase: Option<NextPhase>,
    pub carried_over: CarriedOver,
    /// What running the person's action checks did.
    pub checks: Vec<String>,
    /// Every seat: whether it is running, what it holds, and for one
    /// that is not running why it stopped and what brings it back.
    pub seats: Vec<SummarySeat>,
    /// Whether the supervisor, which starts the seats, is alive.
    pub supervisor: crate::status::Supervisor,
}

/// A seat as `ris summary` shows it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SummarySeat {
    pub seat: String,
    pub role: Role,
    /// Its agent is running now. A run whose process is gone is not
    /// running, whatever the log says.
    pub running: bool,
    /// The item it has in hand: one it claimed, or one it finished
    /// (done) that has not merged; null when it is idle.
    pub claim: Option<String>,
    /// That item's state, `claimed` or `done`; null when it is idle.
    pub claim_state: Option<&'static str>,
    /// For a running seat: what it last did and how long ago.
    pub activity: Option<crate::status::Activity>,
    /// For a seat not running that has run: why it stopped, as
    /// `ris status` gives it. Null while it runs and before its first
    /// run.
    pub stopped: Option<crate::status::Stopped>,
    /// Why it stopped, in words, as `ris summary` says it, which the
    /// Progress view says as well: for a seat that waits, `waiting for`
    /// its role's work and what its items wait for; for any other stop,
    /// `stopped: ` and the stop's words. Null where `stopped` is.
    pub stop_said: Option<String>,
    /// An attended seat: the person runs it, and `ris up` does not
    /// start it.
    pub attended: bool,
    /// The command that brings a seat that is not running back; null
    /// while it runs, and for an attended seat.
    pub next: Option<String>,
    /// What brings the seat back, in words, as `ris summary` says it
    /// after the seat's state, which the Progress view says as well: for
    /// a seat that waits, that it starts again by itself and that `next`
    /// starts it now; for one stopped otherwise, whether anything starts
    /// it again and what to do before `next`; `next` alone for a seat
    /// that has not run. Null where `next` is.
    pub next_said: Option<String>,
    /// Where the seat's merge waits its turn in the line of merges: what
    /// it waits for, as `ris status` gives it for the seat's work. Null
    /// where it has no merge waiting.
    pub merge_line: Option<SeatMergeLine>,
    /// The work of `ris done` or `ris merge` its commands left running
    /// apart from them, as `ris status` gives it; empty where none runs.
    pub work: Vec<SeatWork>,
    /// Every item it has in hand, in id order: those it claimed, and
    /// those it finished that have not merged. `claim` is the first.
    pub in_hand: Vec<ItemId>,
    /// What its items in hand and set aside wait on (`crate::held`), as
    /// `ris status` gives it; empty where nothing waits.
    pub waits: Vec<SeatWait>,
    /// The setup faults it reported (`ris seat fault`) since its latest
    /// run started, oldest first, as `ris status` gives them.
    pub faults: Vec<String>,
    /// Its latest run; null before its first.
    pub run: Option<SeatRun>,
}

/// What an item of a seat's waits on (`crate::held`).
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatWait {
    /// The seat's item, in hand or set aside.
    pub item: ItemId,
    /// What it waits on, by id: an item, a decision or a person action.
    pub on: String,
    /// The state of what it waits on, in words: for an item `done, not
    /// merged`, `claimed by` its seat, or its state as `ris summary`
    /// shows it; for a decision `open`, `taken`, `sent back to` its
    /// raiser `to be written again` or `superseded by` the one that
    /// replaced it; for an action `not done` or `done`.
    pub state: String,
    /// The wait in words, as `ris status`, `ris summary` and the
    /// Progress view say it.
    pub said: String,
}

/// A seat's latest run, as the log and its run file record it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatRun {
    /// When it began, in milliseconds since the Unix epoch, as its
    /// `run_started` records it.
    pub started_at: u64,
    /// When it ended, as its `run_stopped` records it
    /// (`crate::status::stopped_at`); null while it runs, and where its
    /// stop is not recorded yet.
    pub ended_at: Option<u64>,
    /// The seat's closing message: the whole of the last thing it said
    /// in the run, in its own words (`crate::runner::last_said`). Null
    /// while it runs, where it said nothing, and where its run file
    /// cannot be read.
    pub closing: Option<String>,
}

/// Where the open phase stands. Its items that are not superseded are
/// each in one of `merged`, `in_progress`, `set_aside` and
/// `not_started`, which add up to `items`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseState {
    pub phase: PhaseId,
    /// The state in one line, as the text output opens with it.
    pub line: String,
    pub items: usize,
    pub merged: usize,
    /// Claimed, or done and not yet merged, each with the seat on it.
    pub in_progress: Vec<InProgress>,
    /// Blocked: set aside on a decision, an item, an action or a request
    /// to retire it.
    pub set_aside: Vec<ItemId>,
    pub not_started: usize,
    /// The open substantive decisions of the phase, which wait on the
    /// person.
    pub open_decisions: Vec<DecisionId>,
    /// The open requests to retire an item, which wait on the person;
    /// not decisions, and not counted in `open_decisions`.
    pub retire_requests: Vec<OpenRetireRequest>,
    /// How many taken decisions, of any phase, wait for a follow-up:
    /// what `ris decision follow-ups` lists, held by a seat or not.
    pub follow_ups: usize,
    /// Substantive decisions the person sent back to their raisers as
    /// unclear, not yet written again: out of the person's queue, and
    /// not counted in `open_decisions`.
    pub sent_back: Vec<DecisionId>,
    /// Seats with a setup fault reported in their latest run.
    pub faults: Vec<AgentName>,
    /// Seats whose agent is running.
    pub running: Vec<AgentName>,
    /// Every item is merged, and there is at least one.
    pub ready_to_close: bool,
    /// The person's review (`ris phase review`) stands at the tip of
    /// the phase's work now, as `ris phase close` asks: nothing has
    /// reached the phase's branch since, by a merge or otherwise.
    pub reviewed: bool,
    pub spot_check: crate::spot::Standing,
    /// Where each of the three reviews an auditor does over the phase
    /// stands, in the order code, simplify, security.
    pub reviews: Vec<KindReview>,
    /// Where each check that runs after merges stands on the head of the
    /// phase's work; empty with no such check.
    pub after_merge: Vec<AfterMergeCheck>,
}

/// One kind of review over a phase's change set, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct KindReview {
    pub kind: ris_core::primitives::ReviewKind,
    /// The skill a review of this kind follows, as `ris skill` lists it.
    /// The spot check follows no skill: its row holds the words
    /// `spot check`, which `ris skill` does not take.
    pub skill: String,
    /// An auditor recorded one for the phase.
    pub done: bool,
    /// The auditor seat that recorded the latest one; null when none.
    pub seat: Option<String>,
    /// The commit at the head of the phase's work when it was recorded;
    /// null when none, or the project is not in git.
    pub tip: Option<String>,
    /// How many of the phase's items have merged since it was recorded;
    /// null when none was.
    pub merged_since: Option<u32>,
    /// The phase was closed without it: the close skipped this kind.
    pub skipped: bool,
    /// The project's configuration turns this kind off: `reviews` leaves
    /// it out, or for the spot check `[spot_check] scope` is `off`. A
    /// kind turned off is not asked for. Read from where `off_from`
    /// says: the kinds the phase's close recorded, or the configuration
    /// as it is read now.
    pub off: bool,
    /// Where `off` is read from: what the phase's close recorded, or
    /// the configuration as it is read now.
    pub off_from: OffFrom,
}

/// Where a kind of review's `off` is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OffFrom {
    /// The kinds the configuration asked of the phase when it closed,
    /// as its close recorded them.
    Close,
    /// The configuration as it is read now, for a phase still open.
    Configuration,
    /// The configuration as it is read now, for a closed phase whose
    /// close recorded no kinds: one closed by a ris that did not
    /// record them.
    ConfigurationAfterClose,
}

/// An item a review of the phase added for what it found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RaisedByReview {
    pub item: ItemId,
    /// The kinds of review that cited it.
    pub kinds: Vec<ris_core::primitives::ReviewKind>,
    /// Where the item stands, as `ris report` words it.
    pub state: String,
    /// Its phase; null in the backlog.
    pub phase: Option<PhaseId>,
}

/// `ris audit --review`: the review of a kind recorded for the phase.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ReviewRecorded {
    pub phase: PhaseId,
    pub kind: ris_core::primitives::ReviewKind,
    /// The auditor seat that recorded it.
    pub seat: String,
    /// The commit at the head of the phase's work; null when the project
    /// is not in git.
    pub tip: Option<String>,
    /// The items the review added for what it found.
    pub raised: Vec<ItemId>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct InProgress {
    pub item: ItemId,
    pub seat: Option<AgentName>,
}

/// The phase that opens next, and what is tagged for it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct NextPhase {
    pub phase: PhaseId,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CarriedOver {
    pub items: usize,
    /// Open decisions; those sent back are in `sent_back`.
    pub decisions: usize,
    /// Decisions sent back to their raisers to be written again.
    pub sent_back: usize,
}

/// `ris show <id>`: the record of that id.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Show {
    Item(Box<Item>),
    Decision(Box<Decision>),
    Action(Action),
    Phase(Phase),
    Message(Message),
    Evidence(EvidenceContent),
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Phase {
    pub id: PhaseId,
    pub goal: String,
    pub state: &'static str,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct EvidenceContent {
    /// `E-` and the hash, in full.
    pub evidence: String,
    pub content: String,
}

/// `ris audit` with no item.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct AuditQueue {
    /// The open phase, while its spot check is owed: from the time it
    /// is due until `ris audit --review spot-check` records it, whether
    /// or not its pick is drawn. Absent when none is owed, and for the
    /// person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot_check_due: Option<PhaseId>,
    /// Whether the owed spot check's pick is drawn: when `false`, the
    /// next step is `ris audit --spot-check`; when `true`, reading the
    /// pick and recording the review. Present only beside
    /// `spot_check_due`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot_check_drawn: Option<bool>,
    pub queue: Vec<Item>,
    /// The kinds of review over the open phase's whole change set that
    /// are due: those with none recorded, once every item of the phase
    /// has merged. Empty before then, and for the person.
    pub reviews_due: Vec<ris_core::primitives::ReviewKind>,
    /// The checks that run after merges whose latest run on the open
    /// phase's work failed, each that run: for an auditor to take to the
    /// merge at fault. Empty with none, and for the person.
    pub after_merge_failed: Vec<AfterMergeRun>,
    /// Done items in scope that would be in `queue` but have no commit
    /// to read yet: none handed over, or the merge of the one handed
    /// over refused. Each joins `queue` once its seat hands it over
    /// again. Empty with none, and for the person.
    pub awaiting_commit: Vec<AwaitingCommit>,
    /// The queued decisions the seat has to read against the checklist
    /// of the skill on writing a decision: those another seat wrote for
    /// the person that have their case and that no auditor has read as
    /// they stand, oldest first, whatever phase raised them. Empty with
    /// none, and for the person.
    pub decisions_to_read: Vec<UnreadDecision>,
}

/// A done item that waits for its commit, and the seat that holds it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct AwaitingCommit {
    pub item: ItemId,
    /// Its author, the seat that is to hand it over; absent where the
    /// log gives none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat: Option<AgentName>,
}

/// `ris audit I-n`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Audited {
    pub item: ItemId,
    pub by: AgentName,
}

/// `ris audit`: the queue, the review recorded, or the risk judgement
/// recorded.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Audit {
    Pick(SpotPick),
    Finding(SpotFinding),
    Queue(AuditQueue),
    Recorded(Audited),
    Risk(RiskRecorded),
    Review(ReviewRecorded),
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SpotPick {
    pub phase: PhaseId,
    pub pick: Option<u64>,
    pub commit: Option<String>,
    pub places: Vec<crate::spot::Place>,
    pub off: bool,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SpotFinding {
    pub goal: String,
    pub pick: u64,
    pub place: usize,
    pub item: ItemId,
    pub about: Option<ItemId>,
    pub phase: Option<PhaseId>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SpotTotals {
    pub places: usize,
    pub items: usize,
}

/// `ris leap`: a leap drawn, or the person's answer at one of its places.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Leap {
    Drawn(LeapDrawn),
    Answered(LeapAnswered),
    NothingWrong(LeapNothingWrong),
}

/// A leap drawn: the places, at the commit they were read at.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapDrawn {
    pub phase: PhaseId,
    /// The leap's number, the event that recorded it, as an answer
    /// gives it with `--draw`.
    pub draw: u64,
    pub commit: String,
    pub places: Vec<LeapPlace>,
}

/// One place of a leap, with what ris holds about it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapPlace {
    /// Its number in the leap, from 1, as an answer gives it with
    /// `--place`.
    pub place: usize,
    #[serde(flatten)]
    pub at: crate::spot::Place,
    /// The function's lines, `start` to `end`, at the leap's commit,
    /// each ending in a newline.
    pub code: String,
    /// The commit that last changed one of its lines; null where git
    /// gives none.
    pub last_changed: Option<LastChange>,
    /// How closely the file's change should be read, as `ris map` gives
    /// it; null for a file the phase did not change.
    pub risk: Option<crate::map::Risk>,
    /// How many other files on the map have an edge to the file.
    pub dependents: usize,
    /// The spot checks, of any phase, that drew this function, by pick;
    /// empty where none has. What they found is given with the answer.
    pub spot_picks: Vec<u64>,
}

/// The person's latest leap in the open phase, for the window's Leap
/// view to draw: the leap as `ris leap --json` gives it, and for each
/// of its places the lines `ris leap --list` prints about it. Built
/// from the log and, for the code and what git blames, the repository.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapView {
    /// What the view says at its top: the leap shown, or that there is
    /// none, with the command that draws one.
    pub line: String,
    /// The leap shown; null with no phase open, or none drawn in the
    /// open phase.
    pub leap: Option<LeapDrawn>,
    /// What the view writes for each place of `leap`, in its order;
    /// empty where `leap` is null.
    pub shown: Vec<LeapShown>,
    /// The colours of the places' code, by path, as the map document
    /// carries a file's (`colours`): the lines of each place under
    /// `new`, by line number, and nothing under `old`. A file with
    /// nothing coloured is left out.
    pub colours: std::collections::BTreeMap<String, crate::colour::LineColours>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale, as the progress document's. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the rest of the document is the last one
    /// built. Null while looks succeed.
    pub look_error: Option<String>,
}

/// What the Leap view writes for one place of a leap, in the words
/// `ris leap --list` prints for it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapShown {
    /// Where the place is: its file, lines and function, and whether
    /// the phase changed it.
    pub heading: String,
    /// What ris holds about the place, a line each: what last changed
    /// it, its file's risk and dependents, and whether a spot check
    /// drew it.
    pub orientation: Vec<String>,
    /// The command that records what is wrong at the place.
    pub answer: String,
    /// The command that records that nothing is wrong at the place.
    pub nothing_wrong: String,
    /// What the person has answered at the place, a line for each
    /// answer in the order given, and then what each spot check that
    /// drew the place found there, which is given only after an answer.
    /// Empty until the place is answered.
    pub answered: Vec<String>,
}

/// The commit that last changed a place, and the item whose work it is.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LastChange {
    pub commit: String,
    /// The merged item whose work the commit is; null where it is no
    /// item's.
    pub item: Option<ItemId>,
    /// That item's goal; null where `item` is.
    pub goal: Option<String>,
    /// That item's phase; null where `item` is or it has none.
    pub phase: Option<PhaseId>,
}

/// The person's answer at a place of a leap: the item it added, and
/// what spot checks found at the same place, given only now so that
/// the two readings can be compared.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapAnswered {
    pub goal: String,
    pub draw: u64,
    pub place: usize,
    pub item: ItemId,
    pub about: Option<ItemId>,
    /// The open phase where the item went into it; null for the backlog.
    pub phase: Option<PhaseId>,
    pub spot: Vec<SpotReading>,
}

/// The person's answer at a place of a leap that nothing is wrong
/// there: no item is added, and what spot checks found at the same
/// place is given as with an answer that adds one.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LeapNothingWrong {
    pub draw: u64,
    pub place: usize,
    pub spot: Vec<SpotReading>,
}

/// A spot check that drew a place, and what its findings there added.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SpotReading {
    pub pick: u64,
    /// The auditor seat that drew it.
    pub seat: AgentName,
    /// Whether the spot check has finished reading: a spot-check review
    /// is recorded for the pick's phase after the pick. Where it has
    /// not, `found` is what it has found so far.
    pub finished: bool,
    /// Empty where it found nothing there.
    pub found: Vec<FoundItem>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FoundItem {
    pub item: ItemId,
    pub goal: String,
}

/// The person's leaps in a phase.
#[derive(Clone, Debug, Serialize, JsonSchema, PartialEq, Eq)]
pub struct LeapTotals {
    pub draws: usize,
    pub places: usize,
    /// The items the person's answers added.
    pub items: usize,
    /// The places drawn that the person answered, with what is wrong
    /// there or that nothing is; a place answered twice is counted once.
    pub answered: usize,
}

/// `ris claim`: the brief.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Brief {
    pub rules: BriefRules,
    pub project: BriefProject,
    pub item: ItemId,
    pub goal: String,
    pub checks: Vec<CheckId>,
    pub depends_on: Vec<BriefDependency>,
    pub actions: Vec<BriefAction>,
    pub decisions: Vec<BriefDecision>,
    /// Older decisions the brief had no room for.
    pub decisions_left_out: usize,
    /// The messages about the item, or about an item it replaced, that
    /// the claiming seat did not send, newest first, at most 8.
    pub messages: Vec<BriefMessage>,
    /// Older messages about the item the brief left out; `ris show I-n`
    /// lists them all.
    pub messages_left_out: usize,
    /// The checkpoint that stands for the item, to build on; null when
    /// none does.
    pub checkpoint: Option<Checkpoint>,
    /// Where the work stood when ris passed the item on from a seat
    /// stopped on a usage limit; null when it was not passed on.
    pub passed_on: Option<PassedOn>,
    /// The files the item's goal cites that merged work has changed
    /// since it was added, to read before building; empty when none
    /// has, and absent where git could not be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cited_changed: Option<Vec<CitedChange>>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefMessage {
    pub id: MessageId,
    pub kind: MessageKind,
    pub from: Actor,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefRules {
    /// Relative to the project root; null when the built-in rules are
    /// meant.
    pub path: Option<String>,
    pub hash: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefProject {
    pub phase: PhaseId,
    pub goal: String,
    pub role: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefDependency {
    pub item: ItemId,
    pub state: &'static str,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefAction {
    pub id: ActionId,
    /// `blocks` or `informs`.
    pub kind: &'static str,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BriefDecision {
    pub id: DecisionId,
    pub state: &'static str,
}

/// A command that cites one item.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemRef {
    pub item: ItemId,
}

/// `ris checkpoint take`: what the run put in the seat's worktree of the
/// checkpoint that stands for `item`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CheckpointTaken {
    pub item: ItemId,
    /// Whether a checkpoint stands for the item. With none, nothing was
    /// taken in.
    pub stands: bool,
    /// The checkpoints whose work this run put in the worktree, as
    /// commits, in order: each is recorded as taken in
    /// (`checkpoint_taken`). Empty where the log says the worktree held
    /// the standing checkpoint's work already.
    pub taken: Vec<String>,
    /// The files the last of `taken` left holding git's conflict
    /// markers, for the seat to put right: its work and the worktree's
    /// changed the same lines. The index holds them as it holds the
    /// rest, so `git status` does not show them as unmerged.
    pub conflicts: Vec<String>,
    /// The checkpoints still to take in, as commits, which the command
    /// takes when it is run again: those after one that left conflicts.
    pub left: Vec<String>,
}

/// `ris item add`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemAdded {
    pub item: ItemId,
    /// The phase it is tagged for; null when it has none.
    pub phase: Option<PhaseId>,
}

/// `ris item changed`: what last changed one line of a file.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct LineChanged {
    /// The file, as the command gave it.
    pub path: String,
    pub line: u32,
    /// The commit that last changed the line; null where the change is
    /// not committed yet.
    pub commit: Option<String>,
    /// The item whose work that commit is: the item the log records as
    /// merged at it, or else the item its `Item:` trailer cites; null
    /// where it is no item's.
    pub item: Option<ItemId>,
}

/// `ris item phase`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemTagged {
    pub item: ItemId,
    /// The phase it is now tagged for; null when it has none.
    pub phase: Option<PhaseId>,
    /// The files its goal cites that merged work has changed since it
    /// was added; absent where git could not be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cited_changed: Option<Vec<CitedChange>>,
}

/// `ris item depend`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ItemDepends {
    pub item: ItemId,
    /// The dependencies this command recorded: the items given that it
    /// did not depend on already, each once, in the order given.
    pub added: Vec<ItemId>,
    /// Every item it depends on now, merged or not: those it had, then
    /// `added`.
    pub depends_on: Vec<ItemId>,
    /// Those of `depends_on` that have not merged, a replaced one given
    /// by its replacement. While there is one, `ris ready` leaves the
    /// item out and a claim of it is refused.
    pub waiting_on: Vec<ItemId>,
    /// The seat that has the item claimed, which is to release it; null
    /// where no seat has.
    pub holder: Option<AgentName>,
}

/// `ris item supersede`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Superseded {
    pub item: ItemId,
    pub superseded_by: ItemId,
}

/// `ris item retire`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Retired {
    /// The items retired, each once, in the order given.
    pub items: Vec<ItemId>,
}

/// `ris item retire-request`: a seat's request recorded, or with
/// `--refuse`, the person's refusal of it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RetireRequestAnswered {
    pub item: ItemId,
    /// Whether this refused the open request, rather than made one.
    pub refused: bool,
    /// The seat that asked.
    pub seat: AgentName,
    /// The item's state after: `blocked` while the request stands, or
    /// after a refusal where something else still holds it, and
    /// `ready` once nothing does.
    pub state: String,
}

/// An open request to retire an item, for the person to answer: with
/// `ris item retire`, which closes it, or `ris item retire-request
/// --refuse`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct OpenRetireRequest {
    pub item: ItemId,
    /// The seat that asked.
    pub seat: AgentName,
    /// Why the seat found nothing left to build, as it gave it.
    pub reason: String,
    /// The request on one line, as the text shows it.
    pub said: String,
}

/// `ris item bring-in`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BroughtIn {
    pub item: ItemId,
    /// The open phase it is now in.
    pub phase: PhaseId,
    /// The files its goal cites that merged work has changed since it
    /// was added; absent where git could not be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cited_changed: Option<Vec<CitedChange>>,
}

/// `ris done`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Done {
    pub item: ItemId,
    pub evidence: Vec<EvidenceId>,
}

/// `ris merge`, for an item whose merge has landed.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Merged {
    pub item: ItemId,
    pub commit: String,
}

/// `ris done` as a seat runs it: the item handed over at `commit`, its
/// checks and then its merge to run with no agent running. `started` is
/// false where its work was running already.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct HandedOver {
    pub item: ItemId,
    pub commit: String,
    pub started: bool,
}

/// `ris merge`, for an item whose merge is now in the line. `started`
/// is false where it was running already.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MergeRequested {
    pub item: ItemId,
    pub started: bool,
}

/// `ris merge`: the merge of an item that has landed, or the merge of
/// one now in the line.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum MergeAsked {
    Landed(Merged),
    Requested(MergeRequested),
}

/// `ris check`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Checks {
    pub checks: Vec<CheckResult>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CheckResult {
    pub check: String,
    pub passed: bool,
}

/// `ris after-merge`: the runs it recorded, of each check that
/// runs after merges, on `commit`, the head of the open phase's work.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct AfterMergeRan {
    /// The commit they ran on; null when none ran, there being no phase
    /// open, no check that runs after merges, or another run going.
    pub commit: Option<CommitHash>,
    pub runs: Vec<AfterMergeRun>,
    /// Why none ran, in words; null when they ran.
    pub none_because: Option<String>,
    /// Whether the worktree they run in was removed and made again
    /// before they ran, for want of the mark ris writes there each time
    /// it checks a commit out in it; false when none ran.
    pub remade: bool,
}

/// One run of a check that runs after merges, as the log records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AfterMergeRun {
    pub check: String,
    pub commit: CommitHash,
    pub passed: bool,
    pub evidence: EvidenceId,
    /// The phase's merges since the check's last run that passed, up to
    /// the one that made `commit`.
    pub since: Vec<ItemId>,
}

/// Where a check that runs after merges stands on the head of the open
/// phase's work, as `ris phase close` reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AfterMergeCheck {
    pub check: String,
    pub on_tip: OnTip,
    /// The head of the phase's work; null when it cannot be read, as in
    /// a project that is not in git.
    pub tip: Option<CommitHash>,
    /// Its latest run in the phase; null when it has not run.
    pub last_run: Option<AfterMergeRun>,
    /// The commit its latest passing run in the phase was on; null when
    /// none passed.
    pub last_passed: Option<CommitHash>,
}

/// How a check that runs after merges stands on the head of the phase's
/// work: `passed` or `failed`, as its latest run there came out, or
/// `waiting`, where it has not run there yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OnTip {
    Passed,
    Failed,
    Waiting,
}

/// `ris decision raise` and `ris decision explain`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct DecisionRef {
    pub decision: DecisionId,
}

/// `ris decision read`: an auditor's reading of a queued decision,
/// recorded.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct DecisionRead {
    pub decision: DecisionId,
    /// The auditor that read it.
    pub by: AgentName,
    /// The points it fails, of those only a reader checks; empty where
    /// it passed.
    pub failed: Vec<ris_core::standard::ReaderPoint>,
    /// The finding sent to its raiser; absent where it passed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finding: Option<MessageId>,
}

/// A queued decision whose reading by an auditor, as it stands, failed.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FailedReading {
    pub decision: DecisionId,
    /// The seat that raised it.
    pub raised_by: AgentName,
    /// The auditor that read it.
    pub read_by: AgentName,
    pub failed: Vec<ris_core::standard::ReaderPoint>,
}

/// A queued decision an auditor has to read, or has not read as it
/// stands.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct UnreadDecision {
    pub decision: DecisionId,
    /// The seat that raised it.
    pub raised_by: AgentName,
    /// Whether it has a case to read; one with none is read once its
    /// raiser attaches it.
    pub explained: bool,
}

/// `ris decision follow-ups`: the taken substantive decisions with no
/// follow-up recorded, oldest taken first, held or not.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FollowUps {
    pub follow_ups: Vec<Decision>,
}

/// `ris decision follow`, `unfollow` and `followed`: the decision and
/// its follow-up after the command.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FollowUpRef {
    pub decision: DecisionId,
    pub follow_up: FollowUp,
}

/// `ris decide`: a cited decision taken, the walk's outcome, or with
/// `--json` and no decision the queue.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Decide {
    Taken {
        decision: DecisionId,
        /// Items the decision alone had set aside, ready again.
        unblocked: Vec<ItemId>,
        /// The items recorded as carrying it out as it was taken: the
        /// item it is about, when that is still in the work and an
        /// offered option was chosen. Empty otherwise.
        carried_by: Vec<ItemId>,
        /// Whether it waits in the follow-up queue (`ris decision
        /// follow-ups`) for a seat to add what follows from it.
        queued: bool,
    },
    Walk {
        taken: Vec<DecisionId>,
        open: Vec<DecisionId>,
    },
    Queue {
        queue: Vec<Case>,
    },
}

/// `ris action raise`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ActionRaised {
    pub action: ActionId,
    pub blocked: Vec<String>,
}

/// `ris action done`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ActionDone {
    pub action: ActionId,
    pub ready: Vec<ItemId>,
}

/// `ris action check`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ActionChecked {
    pub action: ActionId,
    pub checks: Vec<String>,
}

/// `ris send`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Sent {
    pub message: MessageId,
}

/// `ris init`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Init {
    pub root: String,
    pub local: bool,
    /// The starter check written to the checks file, or `null` where
    /// none was: `project_files` then says why.
    pub check: Option<InitCheck>,
    /// The project files found in `root` that a starter check is chosen
    /// from. One gives `check`; none, or more than one, gives no check.
    pub project_files: Vec<String>,
}

/// The starter check `ris init` wrote.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct InitCheck {
    /// The name it is declared under in the checks file.
    pub name: String,
    pub command: String,
    /// The project file it was chosen from.
    pub from: String,
}

/// `ris rules`: the rules, or with `--render` what was rendered.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Rules {
    Starter {
        source: String,
        created: bool,
    },
    Text {
        rules: String,
    },
    Rendered {
        /// The project's own part, as the command gave it.
        source: String,
        /// The rules file rendered.
        rendered: String,
        /// Whether the file changed.
        changed: bool,
    },
    /// With `--check`: nothing was written. A file that is not current
    /// is the error `check_failed`, so `current` is true here.
    Checked {
        /// The project's own part, as the command gave it.
        source: String,
        /// The rules file checked.
        checked: String,
        current: bool,
    },
}

/// `ris skill`: the skills osiris ships, or with a name that skill's
/// text.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Skills {
    List {
        skills: Vec<SkillEntry>,
    },
    Text {
        name: String,
        description: String,
        /// The skill's `SKILL.md` as shipped, front matter and all.
        text: String,
    },
    /// `--install`, or with `--check` what it would write.
    Tools {
        /// Whether this was `--check`, which writes nothing.
        check: bool,
        tools: Vec<SkillTool>,
    },
}

/// One agent tool's user skills folder, as `ris skill --install` and
/// `ris up` find it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SkillTool {
    /// The adapter's name, as a seat's `runner` gives it.
    pub tool: String,
    /// The program looked for on PATH.
    pub program: String,
    pub found: bool,
    /// The tool's user skills folder, relative to the home directory.
    pub folder: String,
    /// The shipped skills with no folder there, before anything was
    /// written; empty for a tool not found.
    pub missing: Vec<String>,
    /// The shipped skills whose folder there was not as shipped.
    pub differs: Vec<String>,
    /// The shipped skills whose name there is held by something that is
    /// not a folder, which an install leaves alone; empty for a tool not
    /// found.
    pub blocked: Vec<String>,
    /// The skills written: with `--install`, those missing and those
    /// that differed; always empty with `--check` and from `ris up`.
    pub wrote: Vec<String>,
}

impl SkillTool {
    /// A tool as the check found it, with the skills written.
    pub fn of(t: &crate::skills::ToolSkills, wrote: &[&str]) -> Self {
        let owned = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect();
        SkillTool {
            tool: t.tool.to_owned(),
            program: t.program.clone(),
            found: t.found,
            folder: t.folder.to_owned(),
            missing: owned(&t.missing),
            differs: owned(&t.differs),
            blocked: owned(&t.blocked),
            wrote: owned(wrote),
        }
    }
}

/// A skill osiris ships, as `ris skill` lists it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SkillEntry {
    pub name: String,
    /// What it is for, from its front matter.
    pub description: String,
}

/// `ris tool`: the project's tools, or with a name what that tool
/// printed. A tool that exits other than zero is an error, whose
/// message holds what it printed.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Tools {
    List {
        tools: Vec<ToolEntry>,
    },
    Ran {
        tool: String,
        /// What it printed: its standard output, then its standard
        /// error.
        output: String,
    },
}

/// A tool `.osiris/tools.toml` declares, as `ris tool` lists it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ToolEntry {
    pub name: String,
    /// What it is for, in one line.
    pub about: String,
    pub command: String,
    /// Whether it only reads, so that an auditor and an advisor may run
    /// it.
    pub reads_only: bool,
}

/// `ris worktree`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Worktree {
    pub seat: String,
    pub path: String,
}

/// A command that cites one seat.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatRef {
    pub seat: String,
}

/// `ris seat add`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatAdded {
    pub seat: String,
    pub role: Role,
    /// The runner adapter written for it, by name: the one given, or
    /// `claude` where none was.
    pub runner: String,
    /// The model written for it, in the agent tool's own naming; null
    /// where none was given and it runs on the tool's default.
    pub model: Option<String>,
    /// The reasoning level its runs are given: the one written for it,
    /// or `medium` where none was given.
    pub reasoning: String,
    /// Whether its runs load the person's own setup for its agent tool.
    pub person_setup: bool,
}

/// `ris seat set`: the seat's binding as it now stands.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatBound {
    pub seat: String,
    /// The runner adapter it gives, by name.
    pub runner: String,
    /// The model it gives; null where it gives none and runs on the
    /// tool's default.
    pub model: Option<String>,
    /// The reasoning level its runs are given: the one it gives, or
    /// `medium` where it gives none.
    pub reasoning: String,
    /// Whether its runs load the person's own setup for its agent tool.
    pub person_setup: bool,
    /// What it alone may use to read, beside the project-wide and its
    /// role's lists.
    pub allow_read: Vec<String>,
    /// What it alone may use to write.
    pub allow_write: Vec<String>,
    /// The usage windows at which it holds back, each by its agent
    /// tool's name with the share as a percentage (`"90%"`); empty where
    /// nothing holds it back (`crate::hold_back`).
    pub hold_back: std::collections::BTreeMap<String, crate::hold_back::Percent>,
}

/// `ris seat allow`: the project-wide allow lists as they now stand.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Allowed {
    /// What every seat may use to read (`[runner.allow] read`).
    pub read: Vec<String>,
    /// What every writing seat may use to write (`[runner.allow]
    /// write`).
    pub write: Vec<String>,
}

/// `ris seat name-runners`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RunnersNamed {
    /// The seats whose bindings gave no runner and now give `runner`,
    /// in name order; empty when every binding gave one.
    pub seats: Vec<String>,
    /// The runner written for them, which is how a binding giving none
    /// is read.
    pub runner: String,
}

/// `ris supervise`: why the supervisor ended, where it ends without an
/// error.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Supervised {
    pub ended: String,
}

/// `ris seat start`: the run it waited for, once it has stopped.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatStopped {
    pub seat: String,
    /// The agent's exit status; null when a signal ended it.
    pub status: Option<i32>,
    pub log: String,
}

/// `ris seat hook`: the verdict on one tool call. An agent tool runs
/// the command without `--json` and reads the answer in its own shape.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatHook {
    pub allowed: bool,
    /// Why the call is refused; null when it is allowed.
    pub reason: Option<String>,
}

/// `ris seat pause` and `ris seat resume`: one of `paused` and
/// `resumed`, the seats given.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatsSet {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumed: Option<Vec<String>>,
    /// What each paused seat holding an item finishes first.
    pub finishing: Vec<String>,
}

/// `ris up`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Up {
    pub changed: Vec<String>,
    pub not_in_file: Vec<String>,
    pub attended: Vec<String>,
    /// The agent tools found on PATH whose user skills folder lacks a
    /// skill osiris ships or holds one not as shipped; nothing is
    /// written, and `ris skill --install` puts them right.
    pub skills_behind: Vec<SkillTool>,
}

/// `ris down`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Down {
    pub changed: Vec<String>,
    pub attended: Vec<String>,
}

/// `ris install`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Installed {
    pub item: ItemId,
    pub commit: String,
    pub to: String,
}

/// `ris logs`: one seat's lines, every seat's, or when followed one
/// line per envelope.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Logs {
    Seat { seat: String, lines: Vec<String> },
    All { lines: Vec<SeatLine> },
    Line(SeatLine),
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SeatLine {
    pub seat: String,
    pub line: String,
}

/// `ris phase open`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseOpened {
    pub phase: PhaseId,
    /// The phase's branch; null when phase branches are off.
    pub branch: Option<String>,
    /// The item added to bring the docs up to date, if one was.
    pub docs_item: Option<ItemId>,
    /// What the writing seats would lack to run the checks.
    pub preflight: Vec<crate::preflight::Missing>,
    /// The items that were tagged for the phase, which it opened with.
    pub brought_in: Vec<ItemId>,
    /// The items that were tagged for the phase and whose tags were
    /// moved on to the phase after it instead.
    pub moved_on: Vec<ItemId>,
    /// The pushes of closed phases recorded as the phase opened, with
    /// `[push] record = "reflog"`; empty with it off.
    pub pushes: Vec<PushRecorded>,
    /// Why the remote-tracking branch could not be read for pushes;
    /// null where it was read, or `[push]` is off.
    pub push_not_read: Option<String>,
}

/// A closed phase's push, recorded: by `ris phase open` from the
/// remote-tracking branch's reflog, or by `ris phase pushed`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PushRecorded {
    pub phase: PhaseId,
    /// The remote-tracking branch it reached, as a full ref; null for a
    /// push recorded by hand.
    pub branch: Option<String>,
    /// When, in milliseconds since the Unix epoch.
    pub pushed_at_ms: u64,
    pub source: ris_core::primitives::PushSource,
    /// From the phase's close to the push, in milliseconds; null where
    /// the push is recorded as earlier than the close.
    pub after_close_ms: Option<u64>,
}

/// `ris phase review`: the review recorded, and what it covered.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseReviewed {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spot_checks: Vec<SpotPick>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spot_findings: Vec<SpotFinding>,
    pub phase: PhaseId,
    /// The commit at the head of the phase's work that was reviewed;
    /// null when the project is not in git.
    pub tip: Option<String>,
    /// Decisions taken during the review's walk of the queue.
    pub taken: Vec<DecisionId>,
    /// Substantive decisions still open after it.
    pub open: Vec<DecisionId>,
    /// The change set, as `ris map --json` gives it; null when it
    /// cannot be read (the project is not in git).
    pub map: Option<Box<Map>>,
    pub spot_check: crate::spot::Standing,
    /// Where each of the three reviews an auditor does over the phase
    /// stands, in the order code, simplify, security.
    pub reviews: Vec<KindReview>,
    /// The items those reviews raised, in id order, and where each
    /// stands.
    pub raised: Vec<RaisedByReview>,
    /// Where each check that runs after merges stands on the head of the
    /// phase's work; empty with no such check.
    pub after_merge: Vec<AfterMergeCheck>,
    /// How the substantive decisions seats raised while the phase was
    /// open were written, every seat's together; `ris metrics` gives
    /// them by seat.
    pub decisions_written: metrics::DecisionsWritten,
    /// The decisions that were in the queue as the review began that no
    /// auditor had read as they stood, oldest first.
    pub decisions_unread: Vec<UnreadDecision>,
    /// Those in the queue as the review began whose reading had failed,
    /// oldest first.
    pub decisions_failed: Vec<FailedReading>,
}

/// `ris phase close`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseClosed {
    /// The report's hash.
    pub report: Hash,
    pub phase: Report,
    /// What the closing merge did, in words.
    pub closing_merge: String,
    /// The kinds of review the phase was closed without, as the close's
    /// flags skipped them; empty when each was done.
    pub skipped_reviews: Vec<ris_core::primitives::ReviewKind>,
}

/// `ris status`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Status {
    pub seats: Vec<crate::status::Seat>,
    /// How many taken decisions wait for a follow-up: what `ris
    /// decision follow-ups` lists, held by a seat or not.
    pub follow_ups: usize,
    /// The open requests to retire an item, for the person to answer,
    /// in item id order; not decisions, and counted apart from them.
    pub retire_requests: Vec<OpenRetireRequest>,
    pub spot_check: Option<crate::spot::Standing>,
    /// Where each of the three reviews an auditor does over the open
    /// phase stands; empty with no phase open.
    pub reviews: Vec<KindReview>,
    /// Whether the supervisor, which starts the seats, is alive.
    pub supervisor: crate::status::Supervisor,
    /// Where each check that runs after merges stands on the head of the
    /// open phase's work; empty with no phase open or no such check.
    pub after_merge: Vec<AfterMergeCheck>,
}

/// A piece of work running apart from the command that started it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SeatWork {
    pub item: ItemId,
    /// The command whose work it is: `done` or `merge`.
    pub command: String,
    /// Whether a command waits for it. False once every command that
    /// waited was cut off: the work runs on to its end all the same,
    /// and the command run again joins it.
    pub waited: bool,
    /// For a merge, where it stands with the merge lock: null for the
    /// work of `ris done` while its checks run, and where no merge
    /// records holding the lock.
    pub merge_lock: Option<SeatMergeLock>,
    /// Where the item it works stands: `checks`, its checks running (the
    /// work of `ris done` on an item not yet done); `merge_line`, its
    /// merge waiting its turn or the merge lock; `merging`, its merge
    /// holding the lock.
    pub stage: WorkStage,
    /// Where the item stands, in words, as `ris status` says it after
    /// `I-n handed over: `, which the Progress view says as well: from
    /// `stage`, with what `merge_line` or `merge_lock` gives it to wait
    /// for.
    pub said: String,
    /// For a merge that waits its turn in the line of merges, which are
    /// made in the order they were asked for: what it waits for. Null
    /// for the work of `ris done` while its checks run, for a merge whose
    /// turn it is, and for one that has not asked yet.
    pub merge_line: Option<SeatMergeLine>,
    /// The check it is running now, as one of the checks of `ris done`
    /// or of the merge; null between checks and where it runs none.
    pub check: Option<RunningCheck>,
}

/// A check that the work of a seat's `ris done` or `ris merge` is
/// running now (`crate::check_clock`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RunningCheck {
    pub check: String,
    /// Whether it runs as one of the item's checks for `ris done`
    /// (`done`) or as one of every check its merge runs (`merge`).
    pub stage: ris_core::primitives::CheckStage,
    /// For how many seconds it has run.
    pub seconds: u64,
    /// How long it usually takes, in seconds: the median of its passing
    /// runs of the same stage in the open phase; null where it has none.
    pub usual_seconds: Option<u64>,
    /// How many runs `usual_seconds` is taken from; 0 where it is null.
    pub usual_runs: usize,
    /// The other seats whose work runs the same check now, which slows
    /// each of them; empty where none does.
    pub alongside: Vec<String>,
    /// It has run longer than `[runner] check_stuck_multiple` times its
    /// usual time; false where it has no usual time.
    pub stuck: bool,
}

/// What a merge that waits its turn in the line of merges waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SeatMergeLine {
    /// How many merges are ahead of this one, the one being merged
    /// among them.
    pub ahead: usize,
    /// The item being merged now.
    pub merging: ItemId,
    /// The seat that item's merge is for.
    pub merging_seat: String,
    /// For how many seconds that merge has had its turn.
    pub merging_seconds: u64,
}

/// Where a piece of work running apart from its command stands
/// ([`SeatWork`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkStage {
    Checks,
    MergeLine,
    Merging,
}

/// Where a merge running apart from its command stands with the merge
/// lock, as the merge that holds it records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SeatMergeLock {
    /// Whether this merge holds the lock; false while it waits for the
    /// one that does.
    pub holds: bool,
    /// What the merge holding the lock merges: an item's id, or a
    /// phase's for its closing merge.
    pub holder: String,
    /// The seat that merge is for.
    pub holder_seat: String,
}

/// `ris scan`, clean. A hit is the `leak` error instead.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Scanned {
    pub files: usize,
    /// Always empty.
    pub hits: Vec<Hit>,
}

/// `ris verify`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Verified {
    pub len: u64,
    pub head: Hash,
    /// The sequence numbers of events whose text has been removed.
    pub missing_text: Vec<u64>,
}

/// `ris import`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Imported {
    pub items: usize,
    pub decisions: usize,
    /// How many of `decisions` are open.
    pub open: usize,
    /// False for a dry run.
    pub written: bool,
}

/// `ris export`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Exported {
    pub phases: Vec<String>,
    pub new: usize,
}

/// `ris audit --file`: the risk judgement recorded.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RiskRecorded {
    pub phase: PhaseId,
    /// The file judged, relative to the repository root.
    pub path: String,
    pub level: ris_core::primitives::RiskLevel,
    /// The auditor seat that recorded it.
    pub seat: String,
}

/// `ris map`: the graph document (`docs/json.md`).
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Map {
    pub phase: Option<PhaseId>,
    pub base: Option<String>,
    pub tip: String,
    pub tip_ref: String,
    pub totals: MapTotals,
    pub nodes: Vec<crate::map::Node>,
    /// The changed nodes' paths in the order to read them: the highest
    /// risk level that stands first, then the heaviest, then by path.
    /// The order `ris map --list` prints and the page lists.
    pub ranked: Vec<String>,
    pub edges: Vec<crate::map::Edge>,
    /// Each changed node's unified diff between `base` and `tip`, by
    /// path, as `git diff` writes it; empty when `base` is null.
    pub diffs: std::collections::BTreeMap<String, String>,
    /// The calls around the phase's changed functions, for the page's
    /// view of one function; empty when no file is read inside.
    pub call_graph: crate::map::CallGraph,
    /// The colours of the code the page draws, by path: the coloured
    /// spans of each line of a file's diff and of each function
    /// `call_graph` gives in full. A file whose language is not known,
    /// or with nothing coloured, is left out; empty when `base` is null.
    pub colours: std::collections::BTreeMap<String, crate::colour::LineColours>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MapTotals {
    pub files: usize,
    pub changed: usize,
    pub added: u64,
    pub removed: u64,
    pub outside: usize,
    /// The test files left off the map.
    pub tests: MapTests,
}

/// The test files `[map] tests` gives, which are not nodes: how many
/// there are, how many the phase changed, and the lines it added and
/// removed in them.
#[derive(Clone, Debug, Default, Serialize, JsonSchema)]
pub struct MapTests {
    pub files: usize,
    pub changed: usize,
    pub added: u64,
    pub removed: u64,
}

/// The open phase's map kept current, for a page to draw
/// (`crate::map_live`): every key `ris map` gives, and beside them what
/// the document was computed from. With no phase open there is no map,
/// and none of `ris map`'s keys.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MapLive {
    /// Whether a phase is open. With none, `ris map`'s keys are absent.
    pub open: bool,
    #[serde(flatten)]
    pub map: Option<Map>,
    /// The item whose merge put the phase's branch at `tip`; null when
    /// no merge recorded in the log did (the branch has no item merged
    /// yet, or was moved by hand), and with no phase open.
    pub tip_item: Option<ItemId>,
    /// When that merge was recorded, in milliseconds since the Unix
    /// epoch, as the log's times are; null where `tip_item` is.
    pub tip_merged_at: Option<u64>,
    /// When the latest risk judgement the map carries was recorded, in
    /// milliseconds since the Unix epoch; null with none.
    pub judged_at: Option<u64>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch. It is built again only when the phase's branch moves, a
    /// risk judgement is recorded, or a phase opens or closes, so its
    /// age says nothing of whether it is current: `looked_at` does.
    pub built_at: u64,
    /// When what follows the work last looked at it and found this
    /// document still the map, in milliseconds since the Unix epoch:
    /// `built_at` when it was built, and later at most every half of
    /// `stale_after_seconds` while looks succeed.
    pub looked_at: u64,
    /// How long ago `looked_at` may be, by the reader's clock, before
    /// the page says the document is not current: longer than that, and
    /// what follows the work has stopped looking. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the latest look at the work failed, or the latest build of
    /// the map, while none since has succeeded: the rest of the
    /// document is the last one built. Null while they succeed.
    pub look_error: Option<String>,
}

// ---- the error ----

/// A failure: `error` in the envelope.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    /// The suggested next step.
    pub next: Option<String>,
    /// `refused`: the core's reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
    /// `leak`: what was scanned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned: Option<String>,
    /// `leak`: where, and never the matched text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hits: Option<Vec<Hit>>,
    /// `checks_failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<FailedCheck>>,
    /// `role_forbids`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

pub use ris_core::primitives::ErrorKind;

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Hit {
    pub file: String,
    /// Null when the hit is not on a line of the file (its name, say).
    pub line: Option<usize>,
    /// What kind of thing the scan found, in words.
    pub category: String,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FailedCheck {
    pub check: String,
    pub evidence: String,
}

// ---- what a page draws ----

/// The progress of the work, for the progress page to draw: built from
/// the log and from what the seats' runs say, with the same types `ris
/// summary --json` uses for the parts it also carries.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Progress {
    /// The open phase; null with none open.
    pub phase: Option<PhaseHead>,
    /// The open phase's state in one line and as counts, as `ris
    /// summary` gives it; null with no phase open.
    pub phase_state: Option<PhaseState>,
    /// With no phase open, the phase the next `ris phase open` opens
    /// and the items tagged for it; null with a phase open.
    pub next_phase: Option<NextPhase>,
    /// The open phase's items that are neither superseded nor retired,
    /// in id order; empty with no phase open.
    pub items: Vec<ProgressItem>,
    /// What waits on what in the open phase: the tree `ris summary`
    /// draws, with the open decisions and person actions attached.
    pub graph: Graph,
    /// Every seat, as `ris summary` gives it.
    pub seats: Vec<SummarySeat>,
    /// Where the supervisor, which starts the seats, stands, as the
    /// window's bar marks it.
    pub supervisor: SupervisorMark,
    /// The open substantive decisions of every phase, which wait on the
    /// person: what `ris decide` walks.
    pub decisions: Vec<Decision>,
    /// Every failed run of a check on the open phase's items, newest
    /// first.
    pub failed_checks: Vec<FailedRun>,
    /// The latest claims, merges, findings, decisions and seats
    /// starting or stopping, in the whole log, newest first; at most
    /// 30.
    pub events: Vec<ProgressEvent>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale: twice the longest a window that follows the
    /// work leaves one unbuilt, so an older one says the window has
    /// stopped following. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the rest of the document is the last one
    /// built. Null while looks succeed.
    pub look_error: Option<String>,
    /// The configuration or the checks file changed while the window
    /// was open and can no longer be read as text or no longer parses:
    /// the seats are as the last one that parsed gives them. False
    /// outside a window that follows the work.
    pub config_unreadable: bool,
}

/// The supervisor as a page marks it: worked out from what `ris status`
/// gives as `supervisor` (`crate::status::supervisor_mark`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SupervisorMark {
    /// `up` while it is alive; `down` where it is not and nothing waits
    /// for it; `fault` where it is not and a seat is due or has
    /// something in its queue, or it ended with no record or with an
    /// error.
    pub state: crate::status::SupervisorState,
    /// What `ris status` prints of the supervisor, with the next step
    /// where it is down; more than one line where there is more to say.
    pub line: String,
}

/// An item as the progress page lists it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ProgressItem {
    pub id: ItemId,
    /// The start of its goal: its first sentence, cut at 120
    /// characters and ending in `…` when cut.
    pub goal_start: String,
    /// Its state as `ris summary` shows it: `ready`, `waiting` (ready,
    /// with a dependency not yet merged), `claimed`, `blocked`, `done`
    /// or `merged`.
    pub state: &'static str,
    /// The seat holding it while claimed, and the seat that did it once
    /// done or merged; null otherwise.
    pub seat: Option<AgentName>,
    /// What it waits on, by id: for a blocked item, the decisions,
    /// items and person actions it is set aside on; for a waiting one,
    /// its dependencies not yet merged. Empty otherwise.
    pub waits_on: Vec<String>,
    /// The seats that have reviewed it, in order; empty while no
    /// auditor has.
    pub audited_by: Vec<AgentName>,
    /// The decisions about it, as `ris show` lists them, each with its
    /// answer and rationale once taken.
    pub decisions: Vec<Decision>,
    /// The messages about it, newest first, each in full, as `ris show`
    /// lists them for the person: those the person did not send.
    pub messages: Vec<Message>,
}

/// The items outside the open phase, for the window's Backlog view to
/// draw: every item that has no phase or is tagged for a phase not yet
/// open, and is not merged, retired or superseded. Built from the log
/// alone.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Backlog {
    /// The open phase, which an item is brought into; null with none
    /// open.
    pub open: Option<PhaseId>,
    /// What the view says at its top: how many items there are, how many
    /// of them are tagged for a phase not yet open and how many for
    /// none.
    pub line: String,
    /// Each item once, in id order.
    pub items: Vec<BacklogItem>,
    /// The items by the phase they wait for: each phase not yet open
    /// that has items tagged for it, in phase order, then the items with
    /// no phase. A group with no items is left out.
    pub groups: Vec<BacklogGroup>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale, as the progress document's. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the rest of the document is the last one
    /// built. Null while looks succeed.
    pub look_error: Option<String>,
}

/// The items tagged for one phase, or for none, as the tree `ris
/// summary` draws of them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BacklogGroup {
    /// The phase they are tagged for; null for the items with no phase.
    pub phase: Option<PhaseId>,
    /// The tree's lines, in the order `ris summary` draws them: an item
    /// that waits on another of the group's is drawn beneath it.
    pub lines: Vec<TreeLine>,
}

/// A line of a tree as `ris summary` draws it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TreeLine {
    /// The node it draws, by id.
    pub id: String,
    /// What is drawn before the node: the branches of the lines above it
    /// that run past it, then its own (`├── ` or `└── `, and `├╌╌ ` or
    /// `└╌╌ ` where its parent informs it). Empty for a root.
    pub branch: String,
    /// The node is drawn in full on a line above, under another parent:
    /// this line gives its name only.
    pub above: bool,
}

/// An item as the Backlog view lists it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct BacklogItem {
    pub id: ItemId,
    /// The phase it is tagged for; null for none.
    pub phase: Option<PhaseId>,
    /// The start of its goal, as the progress page's items carry it.
    pub goal_start: String,
    /// Its goal, whole.
    pub goal: String,
    /// Its state as `ris summary` shows it: `ready`, `waiting` (ready,
    /// with a dependency not yet merged) or `blocked`.
    pub state: &'static str,
    /// What it waits on, by id, as the progress page's items carry it.
    pub waits_on: Vec<String>,
    /// The items it depends on, merged or not, a replaced one given by
    /// what replaced it, in the order it was added with.
    pub depends_on: Vec<ItemId>,
    /// The command that brings it into the open phase; null with no
    /// phase open.
    pub bring_in: Option<String>,
}

/// The decisions, for the window's Decisions view to draw: those
/// waiting to be taken and every decision taken, in every phase. Built
/// from the log alone.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Decisions {
    /// What the view says at its top: how many decisions wait to be
    /// taken, how many have been taken, and how many of those were
    /// substantive and how many mechanical; and where any do, how many
    /// taken decisions wait for a follow-up.
    pub line: String,
    /// The decisions waiting to be taken, which are the person's queue:
    /// the open substantive decisions of every phase, in the order
    /// raised.
    pub waiting: Vec<WaitingDecision>,
    /// How many taken decisions, of any phase, wait for a follow-up:
    /// what `ris decision follow-ups` lists, held by a seat or not.
    pub follow_ups: usize,
    /// Every decision taken, the newest first.
    pub decisions: Vec<TakenDecision>,
    /// The decisions the person sent back to their raisers as unclear
    /// and not yet written again, in the order raised: each is shown as
    /// sent back, with what the person found unclear, and not as
    /// waiting on the person.
    pub sent_back: Vec<Case>,
    /// The open requests to retire an item, which wait on the person
    /// apart from the decisions, in item id order; not counted in
    /// `line`'s decisions.
    pub retire_requests: Vec<OpenRetireRequest>,
    /// How many requests to retire an item wait, in words, for the view
    /// to head them with; empty where none is open.
    pub retire_line: String,
    /// The commands that answer a request to retire an item, for the
    /// view to show beside them.
    pub retire_answers: String,
    /// Every phase the log has, the newest first, for the view to
    /// narrow its list to one and to head each phase's decisions with.
    pub phases: Vec<PhaseHead>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale, as the progress document's. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the rest of the document is the last one
    /// built. Null while looks succeed.
    pub look_error: Option<String>,
}

/// What the window's page follows of the records it shows beside a view
/// when an id is clicked: when the window last read them, from the log
/// and the evidence the views name, and whether its latest look failed.
/// The page asks for each record by its id ([`RecordAnswer`]), and asks
/// again for the one it shows when this changes.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Records {
    /// When the records were read, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale, as the progress document's. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the records the window answers with are the
    /// last ones read. Null while looks succeed.
    pub look_error: Option<String>,
}

/// The window's answer when the page asks for the record a word cites.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct RecordAnswer {
    /// The word asked for, as the page asked for it.
    pub asked: String,
    /// The record it cites, as `ris show` gives one by it; null where it
    /// cites none the window holds.
    pub record: Option<Record>,
}

/// One record as `ris show <id>` gives it to the person who opened the
/// window.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Record {
    /// The record's id: as it was asked for, and for evidence its whole
    /// id, of which the word asked for may be the start.
    pub id: String,
    /// What `ris show <id>` prints, with no colour.
    pub text: String,
    /// What `ris show <id> --json` carries as its data.
    #[schemars(with = "Show")]
    pub data: Value,
}

/// What the work cost and how it went, for the window's Metrics view to
/// draw: every phase, each with what `ris metrics P-n --json` gives and
/// what `ris metrics I-n --json` gives for each of its items, built by
/// the same functions. Built from the log alone.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct MetricsView {
    /// What the view says at its top.
    pub line: String,
    /// The phase the view opens on: the open phase, or the last closed
    /// where none is open, as `ris metrics` with no id chooses; null
    /// when no phase has opened.
    pub opens_on: Option<PhaseId>,
    /// Every phase the log has, the newest first, with its measurements.
    pub phases: Vec<PhaseMeasures>,
    /// When the document was built, in milliseconds since the Unix
    /// epoch, as the log's times are.
    pub built_at: u64,
    /// How old the document may be, by the reader's clock, before the
    /// page marks it stale, as the progress document's. In seconds; 60.
    pub stale_after_seconds: u64,
    /// Why the window's latest look at the work failed, while no look
    /// since has succeeded: the rest of the document is the last one
    /// built. Null while looks succeed.
    pub look_error: Option<String>,
}

/// One phase's measurements, for the Metrics view.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PhaseMeasures {
    /// The phase, as `ris report --json` gives it.
    pub phase: PhaseHead,
    /// What `ris metrics P-n --json` gives for it.
    pub metrics: metrics::PhaseMetrics,
    /// What `ris metrics I-n --json` gives for each item tagged for it,
    /// in id order.
    pub items: Vec<metrics::ItemMetrics>,
}

/// A decision taken, with its case: what `ris eli5 --json` gives for it,
/// and when it was taken.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct TakenDecision {
    /// When it was taken, in milliseconds since the Unix epoch; 0 when
    /// unknown.
    pub taken_at: u64,
    /// The phase that was open when it was taken; null when none was.
    pub phase: Option<PhaseId>,
    pub decision: Decision,
    /// Null when no explanation is recorded.
    pub explanation: Option<Explanation>,
}

/// A decision waiting to be taken, with its case: what `ris eli5 --json`
/// gives for it, when it was raised and the commands that answer it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct WaitingDecision {
    /// When it was raised, in milliseconds since the Unix epoch; 0 when
    /// unknown.
    pub raised_at: u64,
    /// The phase that was open when it was raised; null when none was.
    pub phase: Option<PhaseId>,
    pub decision: Decision,
    /// Null when no explanation is recorded.
    pub explanation: Option<Explanation>,
    /// The commands that answer it, as `ris eli5` prints them: the one
    /// that takes one of its options, then the one that gives an answer
    /// outside them.
    pub answers: Vec<String>,
}

/// A run of one of an item's checks that failed.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct FailedRun {
    pub item: ItemId,
    pub check: CheckId,
    pub evidence: EvidenceId,
    /// When it ran, in milliseconds since the Unix epoch; 0 when
    /// unknown.
    pub at: u64,
    /// A later run of the same check on the same item passed.
    pub passed_since: bool,
}

/// One event of the log, as the progress page lists it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ProgressEvent {
    /// Its position in the log.
    pub seq: u64,
    /// When it was written, in milliseconds since the Unix epoch; 0
    /// when unknown.
    pub at: u64,
    /// `claim`, `merge`, `finding`, `decision_raised`,
    /// `decision_taken`, `seat_started` or `seat_stopped`.
    pub kind: &'static str,
    /// Who did it: the seat that claimed, merged, sent, started or
    /// stopped, or who raised or took the decision. Null for a merge of
    /// an item no seat claimed.
    pub by: Option<Actor>,
    /// The item it is about, where there is one.
    pub item: Option<ItemId>,
    /// The decision it is about, for a decision raised or taken.
    pub decision: Option<DecisionId>,
    /// The event in words, on one line.
    pub line: String,
}

// ---- the document ----

/// Every command, as its subcommand path, with the schema of its
/// `data`. A stream's entry is the data of one line. A command not
/// listed here has no schema, which a test refuses.
// Mutable by interface: `schemars::SchemaGenerator::subschema_for` takes
// the generator through `&mut self`, as it gathers the definitions.
pub fn commands(g: &mut SchemaGenerator) -> Vec<(&'static str, Schema)> {
    vec![
        ("init", g.subschema_for::<Init>()),
        ("worktree", g.subschema_for::<Worktree>()),
        ("up", g.subschema_for::<Up>()),
        ("down", g.subschema_for::<Down>()),
        ("supervise", g.subschema_for::<Supervised>()),
        ("after-merge", g.subschema_for::<AfterMergeRan>()),
        ("logs", g.subschema_for::<Logs>()),
        ("rules", g.subschema_for::<Rules>()),
        ("skill", g.subschema_for::<Skills>()),
        ("seat add", g.subschema_for::<SeatAdded>()),
        ("seat set", g.subschema_for::<SeatBound>()),
        ("seat name-runners", g.subschema_for::<RunnersNamed>()),
        ("seat allow", g.subschema_for::<Allowed>()),
        ("seat start", g.subschema_for::<SeatStopped>()),
        ("seat stopped", g.subschema_for::<SeatRef>()),
        ("seat pause", g.subschema_for::<SeatsSet>()),
        ("seat resume", g.subschema_for::<SeatsSet>()),
        ("seat fault", g.subschema_for::<SeatRef>()),
        ("seat hook", g.subschema_for::<SeatHook>()),
        ("phase open", g.subschema_for::<PhaseOpened>()),
        ("phase review", g.subschema_for::<PhaseReviewed>()),
        ("phase close", g.subschema_for::<PhaseClosed>()),
        ("phase pushed", g.subschema_for::<PushRecorded>()),
        ("item add", g.subschema_for::<ItemAdded>()),
        ("item phase", g.subschema_for::<ItemTagged>()),
        ("item depend", g.subschema_for::<ItemDepends>()),
        ("item supersede", g.subschema_for::<Superseded>()),
        ("item retire", g.subschema_for::<Retired>()),
        (
            "item retire-request",
            g.subschema_for::<RetireRequestAnswered>(),
        ),
        ("item bring-in", g.subschema_for::<BroughtIn>()),
        ("item changed", g.subschema_for::<LineChanged>()),
        ("ready", g.subschema_for::<Ready>()),
        ("claim", g.subschema_for::<Brief>()),
        ("release", g.subschema_for::<ItemRef>()),
        ("checkpoint take", g.subschema_for::<CheckpointTaken>()),
        ("audit", g.subschema_for::<Audit>()),
        ("leap", g.subschema_for::<Leap>()),
        ("action raise", g.subschema_for::<ActionRaised>()),
        ("action check", g.subschema_for::<ActionChecked>()),
        ("action done", g.subschema_for::<ActionDone>()),
        ("decision raise", g.subschema_for::<DecisionRef>()),
        ("decision explain", g.subschema_for::<DecisionRef>()),
        ("decision send-back", g.subschema_for::<DecisionRef>()),
        ("decision rewrite", g.subschema_for::<DecisionRef>()),
        ("decision read", g.subschema_for::<DecisionRead>()),
        ("decision follow-ups", g.subschema_for::<FollowUps>()),
        ("decision follow", g.subschema_for::<FollowUpRef>()),
        ("decision unfollow", g.subschema_for::<FollowUpRef>()),
        ("decision followed", g.subschema_for::<FollowUpRef>()),
        ("eli5", g.subschema_for::<Case>()),
        ("decide", g.subschema_for::<Decide>()),
        ("check", g.subschema_for::<Checks>()),
        ("tool", g.subschema_for::<Tools>()),
        ("done", g.subschema_for::<HandedOver>()),
        ("merge", g.subschema_for::<MergeAsked>()),
        ("inbox", g.subschema_for::<Inbox>()),
        ("send", g.subschema_for::<Sent>()),
        ("show", g.subschema_for::<Show>()),
        ("metrics", g.subschema_for::<metrics::Metrics>()),
        ("summary", g.subschema_for::<Summary>()),
        ("report", g.subschema_for::<Report>()),
        ("map", g.subschema_for::<Map>()),
        ("status", g.subschema_for::<Status>()),
        ("scan", g.subschema_for::<Scanned>()),
        ("verify", g.subschema_for::<Verified>()),
        (
            "schema",
            json_schema!({
                "type": "object",
                "description": "This document: the JSON Schema of format 1."
            }),
        ),
        ("install", g.subschema_for::<Installed>()),
        ("import", g.subschema_for::<Imported>()),
        ("export", g.subschema_for::<Exported>()),
        ("log", g.subschema_for::<Event>()),
        ("watch", g.subschema_for::<Event>()),
    ]
}

/// The name under `$defs` of a command's data: `data.` and the command
/// with `_` for each space.
pub fn data_name(command: &str) -> String {
    format!("data.{}", command.replace(' ', "_"))
}

/// Every document a page of `ris` draws, by the page's name (what the
/// window's page follows of the records it shows beside every view,
/// and its answer for one record, by the paths it asks at), with its
/// schema. Each is under `$defs` as `page.<name>`. A page's document is
/// not an envelope: it is built for the page, not printed by a
/// command.
// Mutable by interface: `schemars::SchemaGenerator::subschema_for` takes
// the generator through `&mut self`, as it gathers the definitions.
pub fn pages(g: &mut SchemaGenerator) -> Vec<(&'static str, Schema)> {
    use crate::ui::View;
    vec![
        (View::Progress.as_str(), g.subschema_for::<Progress>()),
        (View::Map.as_str(), g.subschema_for::<MapLive>()),
        (View::Leap.as_str(), g.subschema_for::<LeapView>()),
        (View::Backlog.as_str(), g.subschema_for::<Backlog>()),
        (View::Decisions.as_str(), g.subschema_for::<Decisions>()),
        (View::Metrics.as_str(), g.subschema_for::<MetricsView>()),
        (crate::records::ASKS, g.subschema_for::<Records>()),
        (crate::records::ONE, g.subschema_for::<RecordAnswer>()),
    ]
}

/// The JSON Schema of the `--json` contract, format 1.
pub fn document() -> Value {
    // Mutable by interface: `schemars::SchemaGenerator::subschema_for`
    // and `take_definitions` take the generator through `&mut self`.
    let mut g = SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    let commands = commands(&mut g);
    let pages = pages(&mut g);
    let error = g.subschema_for::<Error>();
    let gathered = g.take_definitions(true);
    let data: Vec<(String, Value)> = commands
        .into_iter()
        .map(|(command, schema)| (data_name(command), schema.to_value()))
        .collect();
    let any: Vec<Value> = data
        .iter()
        .map(|(name, _)| json!({ "$ref": format!("#/$defs/{name}") }))
        .collect();
    let drawn = pages
        .into_iter()
        .map(|(page, schema)| (format!("page.{page}"), schema.to_value()));
    let success = json!({
        "description": "A successful outcome. `data` is the command's own: `#/$defs/data.<command>`.",
        "type": "object",
        "properties": {
            "format": { "const": JSON_FORMAT },
            "ok": { "const": true },
            "data": { "anyOf": any },
        },
        "required": ["format", "ok", "data"],
    });
    let failure = json!({
        "description": "A failure. The exit status is not zero.",
        "type": "object",
        "properties": {
            "format": { "const": JSON_FORMAT },
            "ok": { "const": false },
            "error": error,
        },
        "required": ["format", "ok", "error"],
    });
    let envelopes = [
        ("envelope.success".to_owned(), success),
        ("envelope.failure".to_owned(), failure),
    ];
    let defs: serde_json::Map<String, Value> = gathered
        .into_iter()
        .chain(data)
        .chain(drawn)
        .chain(envelopes)
        .collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": format!("ris --json, format {JSON_FORMAT}"),
        "description": "Every outcome of every ris command run with --json is one envelope \
                        on stdout; a stream prints one envelope per line. The data of each \
                        command is under $defs as data.<command>, with _ for a space in the \
                        command. The document a page of ris draws is under $defs as \
                        page.<page>. Objects are open: within a format keys are added, never \
                        removed, renamed or reshaped.",
        "oneOf": [
            { "$ref": "#/$defs/envelope.success" },
            { "$ref": "#/$defs/envelope.failure" },
        ],
        "$defs": defs,
    })
}

/// The document as it is committed and printed: indented, with a final
/// newline.
pub fn text() -> String {
    let s = serde_json::to_string_pretty(&document()).expect("a JSON value");
    format!("{s}\n")
}

#[cfg(test)]
#[path = "tests/schema.rs"]
mod tests;
