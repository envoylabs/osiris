//! The primitives: the harness's concepts as types.
//!
//! Each primitive's lifecycle is an enum, and the commands that may move
//! it from one state to another are listed in [`crate::transitions`].
//! Illegal moves are refused by the core, and the table is the
//! specification the core is tested against.
//!
//! These records hold no free text. Where a primitive has text (a goal,
//! a question, a rationale, a body) the record carries the sequence
//! number of the event whose text part holds it, as `at`. The fold
//! therefore reads only structure, and the shell joins text back in for
//! display. The exceptions are [`Check`] and [`Evidence`], which come
//! from configuration and disk, not from the log.

use serde::{Deserialize, Serialize};

use crate::ids::{
    ActionId, Actor, AgentName, CheckId, ClaimId, CommitHash, DecisionId, EvidenceId, Hash, ItemId,
    MessageId, PhaseId,
};
use crate::text::Text;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Refused,
    Leak,
    RoleForbids,
    CheckFailed,
    ChecksFailed,
    NotAProject,
    AlreadyAProject,
    Config,
    UnknownAgent,
    NoActor,
    Contended,
    Store,
    Io,
    Other,
}

/// Why a supervisor process ended.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupervisorEnd {
    NothingLeft,
    AnotherAlive,
    HandedOver,
    Error(ErrorKind),
}

/// A phase: a set of items with an exit review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phase {
    pub id: PhaseId,
    /// The event that opened it; its text part holds `goal`, and
    /// `branch` where the phase's branch was given a name.
    pub at: u64,
    pub state: PhaseState,
}

/// Where a phase is in its life.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhaseState {
    /// Items are being worked. Only one phase is open at a time.
    Open,
    /// The person has reviewed; the report's hash is taken over the
    /// log's head at close.
    Closed { report: Hash },
}

/// An item: one unit of work, and one commit when it merges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// Its phase tag: the phase it is in, or is planned for when that
    /// phase is not open yet, or none, which is the backlog. An item
    /// left unsettled by a log written before a close cleared tags
    /// keeps a closed phase here, and is in the backlog as well.
    pub phase: Option<PhaseId>,
    /// The phase that was open when it was added, none when no phase
    /// was; it never changes. A phase's tally counts its planned and
    /// carried-over items by this.
    pub added_in: Option<PhaseId>,
    /// The event that added it; its text part holds `goal`.
    pub at: u64,
    /// The checks that must pass for the item to be done, by name.
    pub checks: Vec<CheckId>,
    /// Items this one cannot start before they have merged.
    pub depends_on: Vec<ItemId>,
    /// Every check run against it, in order.
    pub check_runs: Vec<CheckRun>,
    /// The agent that last claimed it: its author once done.
    pub author: Option<AgentName>,
    /// Agents that have reviewed it, in order.
    pub audited_by: Vec<AgentName>,
    pub state: ItemState,
    /// The decisions it carries out, in id order: cited when it was
    /// added, or recorded as a decision's follow-up.
    #[serde(default)]
    pub carries: Vec<DecisionId>,
    /// The merged item whose work this one corrects, cited when it was
    /// added. Unlike `depends_on`, it holds nothing back.
    #[serde(default)]
    pub reworks: Option<ItemId>,
    /// Who added it, the person or a seat; none where the event that
    /// added it was written before it recorded that.
    #[serde(default)]
    pub added_by: Option<Actor>,
    /// The findings it is for, as the event that added it records them,
    /// in the order its goal cites them.
    #[serde(default)]
    pub findings: Vec<MessageId>,
    /// The open request to retire it, while one stands: made by a seat
    /// that found nothing left to build, and closed when the person
    /// retires the item or refuses the request.
    #[serde(default)]
    pub retire_request: Option<RetireRequest>,
}

/// A seat's request that the person retire an item, since it found
/// nothing left to build. It sets the item aside
/// ([`Blocker::RetireRequest`]) while it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireRequest {
    /// The seat that asked.
    pub by: AgentName,
    /// The event that recorded it; its text part holds `reason`.
    pub at: u64,
    /// Why the seat says the item leaves the work, where it gave a kind.
    #[serde(default)]
    pub kind: Option<RetireKind>,
}

/// Why an item leaves the work unbuilt: the kind a retire, or a request
/// for one, is recorded with beside the words of its reason, so that
/// retirements are counted by it and nothing is read out of the words.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetireKind {
    /// Merged work already does what the item asks.
    Built,
    /// Another item asks for the same work.
    Duplicate,
    /// The work is no longer wanted.
    Unwanted,
}

impl Item {
    /// Whether the item is in `seat`'s review queue: done or merged,
    /// not its own work, and not reviewed by it yet.
    pub fn awaits_review_by(&self, seat: &AgentName) -> bool {
        matches!(
            self.state,
            ItemState::Done { .. } | ItemState::Merged { .. }
        ) && self.author.as_ref() != Some(seat)
            && !self.audited_by.contains(seat)
    }
}

/// One run of one check against an item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRun {
    pub check: CheckId,
    pub passed: bool,
    pub evidence: EvidenceId,
    pub at: u64,
}

/// Where an item is in its life.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemState {
    /// Unclaimed and unblocked.
    Ready,
    /// One agent holds it. Leases come with the daemon.
    Claimed { agent: AgentName },
    /// Set aside until the blockers clear: a substantive decision, or an
    /// item it depends on.
    Blocked { on: Vec<Blocker> },
    /// Its checks passed; the evidence is attached.
    Done { evidence: Vec<EvidenceId> },
    /// Its commit is on the phase's branch. Changed only by a further
    /// item.
    Merged {
        evidence: Vec<EvidenceId>,
        commit: CommitHash,
    },
    /// Replaced by another item before work on it began; final, as a
    /// superseded decision is. A dependency on it is a dependency on
    /// its replacement.
    Superseded { by: ItemId },
    /// Taken out of the work by the person, with nothing to replace it;
    /// final. `at` is the event that retired it, whose text part holds
    /// the reason.
    Retired { at: u64 },
}

impl ItemState {
    /// The state's name as refusals and views spell it. It is not the
    /// stored form: the log stores the variant by its serde name
    /// (`Ready`, `Claimed`, ...).
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Claimed { .. } => "claimed",
            Self::Blocked { .. } => "blocked",
            Self::Done { .. } => "done",
            Self::Merged { .. } => "merged",
            Self::Superseded { .. } => "superseded",
            Self::Retired { .. } => "retired",
        }
    }

    /// The seat that holds the item, where it is claimed.
    pub fn claimant(&self) -> Option<&AgentName> {
        match self {
            Self::Claimed { agent } => Some(agent),
            _ => None,
        }
    }

    /// Whether the item was taken out of the work without landing:
    /// superseded or retired.
    pub fn is_withdrawn(&self) -> bool {
        matches!(self, Self::Superseded { .. } | Self::Retired { .. })
    }

    /// Whether the item is settled, with nothing left to do on it:
    /// merged, or withdrawn.
    pub fn is_settled(&self) -> bool {
        matches!(self, Self::Merged { .. }) || self.is_withdrawn()
    }
}

/// What an item can be blocked on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Blocker {
    Decision(DecisionId),
    Item(ItemId),
    Action(ActionId),
    /// A seat's open request that the person retire the item, kept on
    /// the item; it has no id of its own, since an item has one open
    /// request at most.
    RetireRequest,
}

/// Something only the person can do: run a trial, provide a
/// prerequisite, do a chore. Raised and done only by the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: ActionId,
    pub by: Actor,
    /// The event that raised it; its text part holds `what` and
    /// `done_when`.
    pub at: u64,
    /// Items that wait for it.
    pub blocks: Vec<ItemId>,
    /// Items that proceed without it and are shaped by it.
    pub informs: Vec<ItemId>,
    /// The event that gave it a check, whose text part holds `check`.
    pub check: Option<u64>,
    pub state: ActionState,
}

/// Where an action is in its life.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionState {
    Open,
    /// The event that recorded it holds `note`, if one was given.
    Done {
        at: u64,
        evidence: Vec<EvidenceId>,
    },
}

impl ActionState {
    /// Whether the action still needs the person's attention.
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }
}

/// A decision: a question with options and a recommendation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: DecisionId,
    pub class: DecisionClass,
    /// Who raised it.
    pub by: Actor,
    /// The event that raised it.
    pub at: u64,
    /// The event whose text part holds its wording, `question` and
    /// `option.0` to `option.{options - 1}`: the one that raised it, or
    /// the latest that wrote it again after the person sent it back.
    /// The earlier wordings stay in the log.
    pub worded: u64,
    pub options: usize,
    /// Index into the options.
    pub recommended: usize,
    /// The item that raised it, if one did.
    pub about: Option<ItemId>,
    pub state: DecisionState,
    /// The latest explanation: its event, and how many pros and cons
    /// it gives each option.
    pub explained: Option<Explanation>,
    /// What follows from it once taken.
    #[serde(default)]
    pub follow_up: FollowUp,
    /// The latest reading of it by an auditor, of whichever case it then
    /// had; [`Decision::reading`] gives it where it is of the case the
    /// decision has now.
    #[serde(default)]
    pub read: Option<Reading>,
}

impl Decision {
    /// The auditor's reading of the decision as it stands: the latest,
    /// where it was made after the case the decision has now was
    /// attached. `None` where no auditor has read it as it stands,
    /// which is so of one with no case.
    pub fn reading(&self) -> Option<&Reading> {
        let case = self.explained.as_ref()?;
        self.read.as_ref().filter(|read| read.at > case.at)
    }

    /// Whether the raiser is still to attach the case again for the
    /// failed reading whose finding is `message`: the decision is in the
    /// person's queue, and that reading is of the case it has now.
    pub fn awaits_case_for(&self, message: MessageId) -> bool {
        self.is_queued() && self.reading().is_some_and(|r| r.finding == Some(message))
    }

    /// Whether the decision is in the person's queue: open and
    /// substantive, whatever phase raised it.
    pub fn is_queued(&self) -> bool {
        self.class == DecisionClass::Substantive && self.state == DecisionState::Open
    }

    /// Whether `chosen`, the answer the decision was taken with, is the
    /// person's own: a number past the offered options.
    pub fn is_own_answer(&self, chosen: usize) -> bool {
        Self::is_own_answer_among(self.options, chosen)
    }

    /// The number recorded for the person's own answer, one past the last offered index.
    pub fn own_answer_number(options: usize) -> usize {
        options
    }

    /// Whether `chosen` is the person's own answer given the option count
    /// at the time of the take. A later rewording may change that count.
    pub fn is_own_answer_among(options: usize, chosen: usize) -> bool {
        chosen >= Self::own_answer_number(options)
    }
}

/// An auditor's reading of a decision against the points of the
/// standard that only a reader checks: the event that recorded it, who
/// read, the points the decision failed, none where it passed, and the
/// message that carried a failed one's finding to the raiser, where the
/// event records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub at: u64,
    pub by: AgentName,
    pub failed: Vec<crate::standard::ReaderPoint>,
    #[serde(default)]
    pub finding: Option<MessageId>,
}

/// What follows from a taken substantive decision: the items that carry
/// it out, or that nothing is to be queued. A decision taken about an
/// item still in the work, by one of its offered options, is carried by
/// that item from the moment it is taken; any other is queued until a
/// seat or the person records its follow-up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FollowUp {
    /// Nothing is recorded: the decision is open, mechanical, or was
    /// taken before follow-ups were recorded, and counts as followed up.
    #[default]
    Unrecorded,
    /// Taken, with nothing yet following from it.
    Queued,
    /// A seat or the person is following it up, since event `at`.
    Held { by: Actor, at: u64 },
    /// Followed up at event `at`: by `items`, or, when none is given,
    /// by nothing, with the event's text part holding `why`.
    Done {
        by: Actor,
        items: Vec<ItemId>,
        at: u64,
    },
}

/// Where a decision's explanation is: the event whose text part holds
/// it, and the shape of that text part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    pub at: u64,
    pub by: Actor,
    pub pros: Vec<usize>,
    pub cons: Vec<usize>,
    /// Whether each fact the case lists was checked.
    pub facts: Vec<crate::fact::Checked>,
    /// The case lists no fact, and its text part says why.
    pub no_facts: bool,
}

/// How closely a file's change should be read: where to look first.
/// Ordered, so the higher of two levels is the greater.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

/// How far a seat the person pauses goes before it stops (`ris down`).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopAt {
    /// It finishes and hands over what it holds, which ris checks and
    /// merges, and stops at its next claim: the pause there was before
    /// the others.
    #[default]
    Claim,
    /// It finishes and hands over what it holds; ris checks it, its
    /// merge waits for `ris up`, and the seat stops there.
    Commit,
    /// Its agent, and any checks or merge of its, are ended at once.
    Now,
}

impl StopAt {
    /// Whether this is the pause there was before the others, which a
    /// `seat_paused` event leaves unsaid.
    pub fn is_claim(&self) -> bool {
        *self == Self::Claim
    }
}

/// What a check runs as: one of the item's own checks, which `ris done`
/// runs on the commit handed over, or one of every check a merge runs
/// on the tree that would land. The work of `ris done` runs both, one
/// after the other.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStage {
    Done,
    Merge,
}

/// The command whose work runs apart from it, in a worker: `ris done`
/// runs an item's checks and then its merge, `ris merge` its merge.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    Done,
    Merge,
}

impl WorkKind {
    /// The command's name, as `ris` is given it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Merge => "merge",
        }
    }

    /// The kind `word` names, if it names one.
    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Done, Self::Merge]
            .into_iter()
            .find(|kind| kind.word() == word)
    }
}

/// A process as it stated itself when it began: its process id and the
/// process group it was in. The log holds one for each process `ris`
/// may later stop (a seat's run, a worker), and `ris` stops no process
/// it reads of anywhere else.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pub id: u32,
    pub group: u32,
}

/// A kind of review an auditor does once in a phase, over the phase's
/// whole change set: for defects, for code that could be simpler, and
/// for what the change exposes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewKind {
    Code,
    Simplify,
    Security,
    SpotCheck,
}

impl ReviewKind {
    /// Every kind, in the order they are listed.
    pub const ALL: [ReviewKind; 3] = [Self::Code, Self::Simplify, Self::Security];

    /// The kind's word, as a command takes it and the log stores it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Simplify => "simplify",
            Self::Security => "security",
            Self::SpotCheck => "spot-check",
        }
    }
}

/// The decision rule: the test is the cost of reversing.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionClass {
    /// The agent goes ahead and logs it.
    Mechanical,
    /// Expensive to reverse: queued for the person.
    Substantive,
}

/// Where a decision is in its life.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecisionState {
    Open,
    Taken {
        by: Actor,
        /// Index into the decision's options.
        chosen: usize,
        /// The event that took it; its text part holds `rationale`.
        at: u64,
    },
    /// The person sent it back to its raiser as unclear, to be written
    /// again: it is out of the person's queue until it is, and the item
    /// it set aside stays set aside.
    SentBack {
        by: Actor,
        /// The event that sent it back; its text part holds `why`, what
        /// the person found unclear.
        at: u64,
    },
    /// Replaced by a later decision; never edited in place.
    Superseded(DecisionId),
}

impl DecisionState {
    /// The state's name, as refusals, the JSON and the graph give it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::SentBack { .. } => "sent_back",
            Self::Taken { .. } => "taken",
            Self::Superseded(_) => "superseded",
        }
    }

    /// Whether it waits on someone: on the person, open, or on its
    /// raiser, sent back to be written again.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Open | Self::SentBack { .. })
    }
}

/// A check: a command and its pass condition, declared per project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: CheckId,
    pub command: Text,
    pub pass: PassCondition,
}

/// What counts as a check passing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassCondition {
    /// The command exits with status zero.
    ExitZero,
}

/// Evidence: an artefact attached to an item or decision, held on disk
/// by content hash. The store holds only this record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: EvidenceId,
    /// What produced it: a check's run, or a file the actor attached.
    pub source: EvidenceSource,
    pub bytes: u64,
}

/// Where a piece of evidence came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceSource {
    CheckRun { check: CheckId, passed: bool },
    Attached { label: Text },
}

/// A claim: a statement the harness holds as true, with provenance, a
/// falsifier, and a state that says how far it is trusted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub id: ClaimId,
    /// The event that asserted it; its text part holds `statement`.
    pub at: u64,
    pub source: Provenance,
    /// The check that would show it false.
    pub falsifier: CheckId,
    pub state: ClaimState,
}

/// Where a claim came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    pub item: Option<ItemId>,
    pub decision: Option<DecisionId>,
    pub commit: Option<CommitHash>,
}

/// How far a claim is trusted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimState {
    /// Trusted in the moment.
    Asserted,
    /// Settled at review, evidence attached, falsifier passing.
    Final {
        evidence: Vec<EvidenceId>,
        at: CommitHash,
    },
    /// Its falsifier failed; reopened as an item.
    Falsified { by: EvidenceId },
    /// Replaced by an explicit decision.
    Superseded(DecisionId),
}

/// A message: a typed, targeted note between agents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub from: Actor,
    pub to: AgentName,
    pub kind: MessageKind,
    pub about: Option<ItemId>,
    /// The event that sent it; its text part holds `body`.
    pub at: u64,
}

/// What a message is for. No broadcasts and no free chat.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// Work passed from one agent to another.
    Handoff,
    /// Something a dependent item relies on changed.
    InterfaceChanged,
    /// A question to an item's owner.
    Question,
    /// An auditor's finding on an item.
    Finding,
}

/// A command of the person's that changes the harness's configuration
/// and leaves no other event, as `ConfigChanged` records it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigCommand {
    /// `ris seat add`.
    SeatAdd,
    /// `ris seat set`: a seat's binding or its own allow lists.
    SeatSet,
    /// `ris seat allow`: the project-wide allow lists.
    SeatAllow,
    /// `ris seat name-runners`.
    SeatNameRunners,
}

/// The lines a merged commit adds and removes, against its parent, as
/// git counts them (`git diff --numstat`); a binary file counts none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergedLines {
    pub added: u64,
    pub removed: u64,
}

/// The stage that kept a merge from landing. Contains no command output.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeReason {
    Conflict,
    Check,
    CommitForm,
    Scan,
    State,
    Setup,
}

/// How a phase's push was learned. From the reflog of the main line's
/// remote-tracking branch: `pushed`, where a push from this checkout
/// moved it; `fetched`, where a fetch moved it, and the time is when
/// this checkout first saw the work there. `by_hand`: the person or the
/// advisor recorded it. `first_seen` is in logs written before ris
/// stopped recording a push the reflog no longer showed: the time is
/// when ris first saw the work there, not when it arrived; no ris
/// records it now.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushSource {
    Pushed,
    Fetched,
    FirstSeen,
    ByHand,
}

/// What one run of a seat's agent used and how large it was, as its
/// agent tool reported it in the run's output. Recorded once, when the
/// run stops, in a `run_used` event; a run whose output reports no use
/// at all has none. A number the output does not give is `None`, never
/// zero.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunUsage {
    /// The run ended without the tool's closing report of its use, so
    /// these numbers are summed from its messages, and its output tokens
    /// and spend are not known.
    pub partial: bool,
    /// The tokens by model, one entry a model, in the order the adapter
    /// reads them. The event's text part carries each model's name as
    /// `model.{n}`, where the output gives it.
    pub models: Vec<ModelTokens>,
    /// The turns the tool reports for the run; `None` for a tool that
    /// reports none, or a run with no closing report.
    pub turns: Option<u64>,
    /// The model's messages in the output, each counted once.
    pub messages: u64,
    /// The tool calls in the output.
    pub tool_calls: u64,
    /// The largest prompt of the run: for one message, its input, cache
    /// read and cache write tokens together. `None` for a tool that does
    /// not report a message's use.
    pub largest_prompt: Option<u64>,
    /// The run's tokens given to the items it worked, exactly where its
    /// output allows: each share has an entry for each of `models`, in
    /// their order. The shares are summed from the output's messages and
    /// the totals taken from its closing report, so the shares of a kind
    /// need not add up to the run's: use no message shows is in no
    /// share. Empty where the run's output allowed no split. Left out of
    /// the stored form when empty, so that an event written before it
    /// existed keeps its hash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shares: Vec<Share>,
}

/// Part of a run's tokens and who it is given to.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub to: ShareTo,
    /// The tokens by model, in the order of the run's `models`.
    pub models: Vec<ModelTokens>,
}

/// Who a share of a run's tokens is given to.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareTo {
    /// Exactly this item's.
    Item(ItemId),
    /// Used across these items' work, or across one item's and work
    /// that was no item's, and not divided: given to none of them.
    Shared(Vec<ItemId>),
    /// Used outside any item's work: reading the inbox and the queue,
    /// finding something to claim.
    Overhead,
}

impl ModelTokens {
    /// These and `other` summed, a count of each kind, as a new value.
    /// A count that is not known on either side is not known in the sum,
    /// never taken as zero.
    pub fn plus(&self, other: &Self) -> Self {
        let known = |a: Option<u64>, b: Option<u64>| Some(a? + b?);
        Self {
            input: self.input + other.input,
            output: known(self.output, other.output),
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
            reasoning_output: known(self.reasoning_output, other.reasoning_output),
            spend_nano_usd: known(self.spend_nano_usd, other.spend_nano_usd),
        }
    }
}

impl ShareTo {
    /// Who the tokens of work on `items` go to: none of them is
    /// overhead, one is that item's, more are shared between them.
    pub fn of(items: &std::collections::BTreeSet<ItemId>) -> Self {
        match (items.first(), items.len()) {
            (None, _) => Self::Overhead,
            (Some(item), 1) => Self::Item(*item),
            _ => Self::Shared(items.iter().copied().collect()),
        }
    }
}

/// The tokens one model used in a run, by kind, as the tool calls
/// them. What each kind includes is the tool's, and each adapter's notes
/// say what is known of it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelTokens {
    pub input: u64,
    /// `None` where it is not known: a run with no closing report.
    pub output: Option<u64>,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Reasoning output tokens, for a tool that reports them apart from
    /// its output tokens; `None` for one that does not.
    pub reasoning_output: Option<u64>,
    /// The spend the tool reported, in billionths of a US dollar; `None`
    /// where it reports none. ris holds no prices and works none out.
    pub spend_nano_usd: Option<u64>,
}

#[cfg(test)]
#[path = "tests/primitives.rs"]
mod tests;
