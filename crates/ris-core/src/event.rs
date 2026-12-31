//! The event: one entry in the log, in two parts, hash-chained.
//!
//! The structural part (ids, states, which option was chosen) enters the
//! chain hash directly. The free text (a goal, a rationale, a message
//! body) enters it by salted hash, so that toxic text can be removed
//! later without breaking the chain. The fold reads only the structural
//! part, so state never depends on text that might be gone.
//!
//! ```text
//! text_hash(n) = H("ris-text-v1"  || salt(n) || text(n))
//! hash(n)      = H("ris-event-v3" || hash(n-1) || at(n) || structure(n) || text_hash(n))
//! ```
//!
//! The core has no randomness and no clock: the shell supplies the salt
//! and the time (`at`, milliseconds since the Unix epoch; 0 means
//! unknown, as on events upgraded from format version 1). Hashing is
//! SHA-256 over length-prefixed parts, and the canonical form of a part
//! is its compact JSON, so a chain can be checked outside the harness
//! with standard tools.
//!
//! The stored form is the shown form: event names and enum values in
//! snake_case, ids as `I-1`, hashes and salts as hex, actors as
//! `{"kind": "agent", "seat": "heron"}`.
//!
//! Format history: version 1 had no `at`; version 2 added it; version 3
//! changed the JSON form to the one above. [`upgrade`] verifies a
//! version-1 or version-2 log from its stored bytes and rechains it
//! under version 3, recomputing phase report hashes over the new heads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ids::{
    ActionId, Actor, AgentName, CheckId, CommitHash, DecisionId, EvidenceId, Hash, ItemId,
    MessageId, PhaseId,
};
use crate::primitives::{
    Blocker, ConfigCommand, DecisionClass, MessageKind, Process, RetireKind, ReviewKind, RiskLevel,
    RunUsage, StopAt, WorkKind,
};
use crate::standard::{Point, ReaderPoint};
use crate::text::Text;

/// The event format version. Events are versioned from the first
/// release, with an upgrade step for old versions.
pub const FORMAT_VERSION: u16 = 3;

/// Random bytes the shell supplies for each event's text hash. Deleted
/// with the text, so a short text cannot be recovered by guessing. Its
/// schema is the stored string's, as for the ids (`crate::ids`).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schema",
    schemars(
        with = "String",
        description = "An event's salt: 32 lowercase hex characters.",
        extend("pattern" = "^[0-9a-f]{32}$")
    )
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Salt(pub [u8; 16]);

impl Serialize for Salt {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::ids::encode_hex(&self.0))
    }
}

impl<'de> Deserialize<'de> for Salt {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        crate::ids::decode_hex(&s)
            .and_then(|b| b.try_into().ok())
            .map(Salt)
            .ok_or_else(|| serde::de::Error::custom("expected 32 hex characters"))
    }
}

/// The structural part of an event: everything the fold reads. No free
/// text lives here, by construction: none of these fields is a `Text`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Structure {
    PhaseOpened {
        phase: PhaseId,
    },
    PhaseClosed {
        phase: PhaseId,
        /// Taken over the log's head at close, not over the rendering.
        report: Hash,
    },
    /// The phase's work is on the main line, put there by a merge made
    /// elsewhere (a git server's, whatever kind it makes): `first` and
    /// `last` are the commits on the main line where the work starts
    /// and ends, the same commit when one carries all of it. Written
    /// with the close of a phase whose closing merge is left to the
    /// server, after the phase's own events. A phase closed by the
    /// closing merge made here has none: that merge is found by its
    /// title.
    PhaseMerged {
        phase: PhaseId,
        first: CommitHash,
        last: CommitHash,
    },
    /// The closing commit of `phase`, a closed phase, reached the main
    /// line's remote-tracking branch at `pushed_at`, in milliseconds
    /// since the Unix epoch, learned as `source` says. Written once for
    /// a phase, at most.
    PhasePushed {
        phase: PhaseId,
        pushed_at: u64,
        source: crate::primitives::PushSource,
    },
    /// The person reviewed the open phase: read its state, walked the
    /// open decisions and read its change set, at `tip`, the commit at
    /// the head of the phase's work, or null when the project is not in
    /// git. A merge of one of the phase's items after it means the
    /// review no longer covers the phase.
    PhaseReviewed {
        phase: PhaseId,
        tip: Option<CommitHash>,
    },
    /// `phase` is the phase open when the item was added, or null when
    /// none was: the item then has no phase, which is the backlog.
    /// `reworks` is the merged item whose work this one corrects, where
    /// it cites one; it holds nothing back, as `depends_on` does. `by`
    /// is who added it: the person or a seat, and for an item the
    /// harness adds in the course of a command (the docs item of a phase
    /// opening, an item an import or a finding adds), whoever ran that
    /// command. `findings` are the findings the item is for: the
    /// messages its goal cites that were sent as findings, none where it
    /// cites them only as what it was read against or as an example.
    /// `further` says it was added as a further item for a finding that
    /// another item was already for. Each is left out of the stored form
    /// when absent, empty or false, so that an event written before it
    /// existed keeps its hash; `by` is absent only on such events, which
    /// do not record who added the item, and an item added by such an
    /// event is for no finding.
    ItemAdded {
        item: ItemId,
        phase: Option<PhaseId>,
        checks: Vec<CheckId>,
        depends_on: Vec<ItemId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reworks: Option<ItemId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Actor>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        findings: Vec<MessageId>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        further: bool,
    },
    /// An item's phase tag changed: to the open phase, to a later phase
    /// by number (one not opened yet, which has the item when it
    /// opens), or to none, which is the backlog. Written when an item
    /// is tagged, when a phase opens with its tagged items moved on by
    /// one, and when a phase closes, for each of its items left
    /// unsettled. An item's current phase is the last of its
    /// `ItemAdded` and its `ItemScoped` events; the phase it was added
    /// in does not change. `by` is who tagged it, for a tag or a
    /// bring-in someone asked for; absent for one the harness wrote
    /// (an item added with a tag, a phase opening or closing), and on
    /// events written before it existed, which keep their hash.
    ItemScoped {
        item: ItemId,
        phase: Option<PhaseId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Actor>,
    },
    /// An item nobody has finished was found to wait on the items
    /// `depends_on`, beside those it waited on before: it is not offered
    /// for a claim until each has merged. `by` is who recorded it.
    ItemDependencyAdded {
        item: ItemId,
        depends_on: Vec<ItemId>,
        by: Actor,
    },
    ItemClaimed {
        item: ItemId,
        agent: AgentName,
    },
    /// The brief `to` was given at its claim of `item` said that merged
    /// work had changed code the item cites since the item was written.
    /// A record that nothing signals by and that changes no state: it is
    /// there so that such claims can be counted.
    CitedChangeShown {
        item: ItemId,
        to: AgentName,
    },
    /// A substantive decision was raised about a claimed item, which is
    /// set aside until it is taken.
    ItemBlocked {
        item: ItemId,
        on: Vec<Blocker>,
    },
    /// An item's blockers all cleared, or its holder or the person
    /// released it. `by` is who released it; absent where its blockers
    /// cleared, and on events written before it existed, which keep
    /// their hash.
    ItemReady {
        item: ItemId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Actor>,
    },
    ItemDone {
        item: ItemId,
        evidence: Vec<EvidenceId>,
    },
    MergeRefused {
        item: ItemId,
        reason: crate::primitives::MergeReason,
    },
    /// A merge vetted `commit` (its trailers and the exit scan) and
    /// passed every project check on it, and is about to put it on the
    /// branch merges land on. Written before the branch moves, so a
    /// merge that moved the branch and could not record itself is told
    /// from a commit no merge passed.
    MergeChecked {
        item: ItemId,
        commit: CommitHash,
    },
    /// A merge is about to rebase the seat's `commit` onto `onto`, the
    /// tip of the branch merges land on, in the seat's worktree. Written
    /// before the rebase starts, so a rebase left unfinished by a merge
    /// that was cut is told from one the seat started itself.
    MergeRebasing {
        item: ItemId,
        commit: CommitHash,
        onto: CommitHash,
    },
    /// `item`'s merge put `commit` on the branch merges land on.
    /// `lines_added` and `lines_removed` are the lines the commit adds
    /// and removes against its parent, as the merge counted them; both
    /// are written or neither, and both are absent where the merge could
    /// not count them, and on events written before they existed, which
    /// keep their hash.
    ItemMerged {
        item: ItemId,
        commit: CommitHash,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines_added: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines_removed: Option<u64>,
    },
    /// The merge of a done item was asked for by `seat`, which holds
    /// it. Merges are made one at a time in the order of these records;
    /// an item's stands until its merge is made (`ItemMerged`), refused
    /// (`MergeRefused`) or leaves the line (`MergeLeft`).
    MergeAsked {
        item: ItemId,
        seat: AgentName,
    },
    /// A supervisor acquired the lock for its first round.
    SupervisorStarted,
    /// A supervisor ended for the recorded reason.
    SupervisorEnded {
        /// Sequence of this supervisor's start, when recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started: Option<u64>,
        reason: crate::primitives::SupervisorEnd,
    },
    /// A merge that was asked for left the line of merges with the
    /// merge neither made nor refused for a recorded reason: its process
    /// is gone, or it could not be set up.
    MergeLeft {
        item: ItemId,
    },
    /// The seat that holds an item handed it over at `commit` (`ris
    /// done`): ris runs its checks on that commit and then its merge,
    /// with no agent running, and the seat's session ends. The item's
    /// state does not change; its checks and its merge record their own.
    ItemHandedOver {
        item: ItemId,
        by: AgentName,
        commit: CommitHash,
    },
    /// A worker began: the process that does the work of `by`'s `ris
    /// done` or `ris merge` of `item` apart from the command, as it
    /// stated itself, a record that nothing signals by; the latest for an
    /// item and a kind is the one that stands.
    WorkBegun {
        item: ItemId,
        kind: WorkKind,
        by: Actor,
        process: Process,
    },
    /// The person replaced a ready or blocked item with another.
    ItemSuperseded {
        item: ItemId,
        by: ItemId,
    },
    /// The person took items that will not be built out of the work,
    /// for good, with nothing to replace them. The text part carries
    /// `reason`, one for every item given. `kind` is why they leave the
    /// work, as the person gave it, or as the seat that asked for the
    /// retirement gave it where the person gave none; absent where neither
    /// did, and on events written before it existed, which keep their
    /// hash.
    ItemsRetired {
        items: Vec<ItemId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<RetireKind>,
    },
    /// `by`, a seat that found nothing left to build in `item`, asked the
    /// person to retire it. The text part carries `reason`, which says
    /// what merged work leaves nothing to build. The item is set aside on
    /// the request by the `ItemBlocked` emitted with it; the person
    /// answers by retiring the item (`ItemsRetired`) or by refusing the
    /// request (`RetireRefused`). `kind` is why the seat says the item
    /// leaves the work; absent where it gave none, and on events written
    /// before it existed, which keep their hash.
    RetireRequested {
        item: ItemId,
        by: AgentName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<RetireKind>,
    },
    /// The person refused the open request to retire `item`: it is no
    /// longer set aside on the request, and returns to ready by the
    /// `ItemReady` emitted with it where nothing else holds it. The
    /// person's reason is the body of `message`, the handoff about the
    /// item sent with it to the seat that asked; this event has no text
    /// part.
    RetireRefused {
        item: ItemId,
        message: MessageId,
    },
    /// A person action. The text part carries `what` and `done_when`.
    /// Items it blocks are set aside by `ItemBlocked` events emitted
    /// with it.
    ActionRaised {
        action: ActionId,
        by: Actor,
        blocks: Vec<ItemId>,
        informs: Vec<ItemId>,
    },
    /// The person gave the action a check: a shell command that passes
    /// once the action is done. The text part carries `check`.
    ActionCheckSet {
        action: ActionId,
    },
    /// The person did it. The text part carries `note`, if given.
    ActionDone {
        action: ActionId,
        evidence: Vec<EvidenceId>,
    },
    /// The runner started a seat's agent. The text part carries
    /// `runner` and, when configured, `model`: the binding behind the
    /// seat's name for this run. `by` is who started it; absent on
    /// events written before it existed, which keep their hash.
    /// `holding` is the items the seat held as the run started
    /// (`State::held_by`), which the run's token split counts as worked
    /// from its first message; left out where it held none, and read as
    /// none on events written before it existed, which keep their hash.
    /// `process` is the process that runs the agent and waits for it,
    /// as it stated itself, a record that nothing signals by; absent on
    /// events written before it existed, which keep their hash.
    /// `at_reset` is true for a run the supervisor started because the
    /// time the seat's previous stop recorded for its usage limit to
    /// reset (`resets_at`, or `held_back_until`) had come; absent where
    /// false, and on events written before it existed, which keep their
    /// hash.
    RunStarted {
        seat: AgentName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Actor>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holding: Vec<ItemId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        process: Option<Process>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        at_reset: bool,
    },
    /// The seat's agent stopped, with its exit status when it had one.
    /// `resets_at` is when the agent tool's usage limit resets, in
    /// milliseconds since the Unix epoch, for a run that stopped on that
    /// limit where the tool gave a time that means one instant; absent
    /// otherwise, and on events written before it existed, which keep
    /// their hash. `ended_at` is when the run ended, in milliseconds
    /// since the Unix epoch, for a stop recorded after the run's process
    /// was gone, where the event's own time is when it was recorded;
    /// absent for a stop recorded as the run ended, whose event's time is
    /// its end, and on events written before it existed, which keep their
    /// hash. `held_back_until` is, for a run that stopped while its
    /// seat held back near its usage limit (a share of a usage window at
    /// the threshold the person set for the seat), when the last window
    /// that held it resets, in the same unit; absent otherwise, and on
    /// events written before it existed, which keep their hash.
    /// `unreachable` says that the run ended because its agent tool
    /// could not reach its service, as the tool's adapter read the run's
    /// result; left out where it did not, and read as not so on events
    /// written before it existed, which keep their hash.
    /// `usage_limit` says whether the run ended on its agent tool's usage
    /// limit, as the tool's adapter read the run's result: true where it
    /// did, with or without a time in `resets_at`, and false where the
    /// result was read and says otherwise; absent where how the run ended
    /// was not read, and on events written before it existed, which keep
    /// their hash.
    RunStopped {
        seat: AgentName,
        status: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ended_at: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        held_back_until: Option<u64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unreachable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage_limit: Option<bool>,
    },
    /// `seat` began to hold back near its usage limit: a run of it
    /// started or stopped holding back where the log had it holding back
    /// no longer, or never. `until` is when the last window that held it
    /// resets, as that start or stop gave it, in milliseconds since the
    /// Unix epoch. Written once for each hold, with the `RunStarted` or
    /// `RunStopped` that found it, and not again while the hold lasts.
    HoldBegan {
        seat: AgentName,
        until: u64,
    },
    /// `seat`, which the log had holding back (`HoldBegan`), no longer
    /// holds back: a run of it started, or stopped, with no window
    /// holding it. Written once, with that `RunStarted` or `RunStopped`.
    HoldEnded {
        seat: AgentName,
    },
    /// What a seat's run used, as its agent tool reported it, written
    /// with the `RunStopped` of a run whose output reports any use.
    /// `run` is the `RunStarted` event of the run, whose sequence number
    /// its run file carries. The text part carries `model.{n}` for each
    /// of `usage.models` whose model the output gives. `left_out` lists,
    /// in order, the positions in `usage.models` of each model the
    /// output gave whose name the text checks refused (the
    /// confidentiality scan, a length limit), so it is not in the text
    /// part; it is left out when empty, as an event written before it
    /// existed has none.
    RunUsed {
        seat: AgentName,
        run: u64,
        usage: RunUsage,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left_out: Vec<u32>,
    },
    /// A seat reported a fault in its setup: something its sandbox or
    /// permissions do not let it do, for the person to fix in the
    /// configuration. The text part carries `what`. The seat's next run
    /// start clears it. `about` is the item the seat held and was working
    /// when it met the fault; a fault whose item merges after it is over
    /// (`ris`'s supervisor starts the seat again). It is left out where
    /// the seat gave none, as an event written before the key existed
    /// has none.
    SetupFault {
        seat: AgentName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<ItemId>,
    },
    /// ris kept the work `seat` left unfinished when its run ended on its
    /// agent tool's usage limit while it held `item`: `commit`, which ris
    /// made and which is no item's commit, at the tip of the branch
    /// named for the item. It holds what the seat had committed and the
    /// changed and new files of its worktree; with `left_unmerged`, the
    /// worktree held an unfinished rebase or unmerged paths, which stay
    /// there, and the commit holds only what the seat's branch held. The
    /// latest for an item stands, until the item merges, is retired or is
    /// superseded. `keeps` is the checkpoint of the item made before it,
    /// where `commit` has that one as its second parent: the commit's own
    /// tree holds that one's work only where `seat` had taken it in. It
    /// is left out where the commit keeps none, as an event written
    /// before the key existed has none.
    CheckpointMade {
        item: ItemId,
        seat: AgentName,
        commit: CommitHash,
        left_unmerged: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeps: Option<CommitHash>,
    },
    /// ris made no checkpoint of the work `seat` left unfinished on
    /// `item` when its run ended on a usage limit: the text part carries
    /// `why`. A checkpoint made before it still stands.
    CheckpointRefused {
        item: ItemId,
        seat: AgentName,
    },
    /// `seat`, holding `item`, put the work of the item's checkpoint
    /// `commit` in its worktree, uncommitted, with that of the checkpoint
    /// `commit` keeps where it keeps one. A checkpoint made of that
    /// worktree afterwards holds that work in its own tree, and keeps
    /// nothing of `commit`.
    CheckpointTaken {
        item: ItemId,
        seat: AgentName,
        commit: CommitHash,
    },
    /// ris took `item` from `seat`, which had it claimed, for another
    /// seat to take: the seat's run ended on its agent tool's usage
    /// limit, which resets further off than the project waits for, or at
    /// a time not known (`resets_at`, milliseconds since the Unix epoch,
    /// left out where not known). The text part carries `files`, the
    /// files the item's checkpoint changes, a line each, and `words`, the
    /// last of the seat's own words in that run, each where recorded. An
    /// `item_ready` follows it, which returns the item to ready.
    ItemPassedOn {
        item: ItemId,
        seat: AgentName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_at: Option<u64>,
    },
    /// The person changed the harness's configuration with one of its
    /// commands: a seat's binding or an allow list. It gives the
    /// command and nothing it wrote: no value from the configuration.
    ConfigChanged {
        command: ConfigCommand,
    },
    /// The person paused a seat: its next claim or audit is refused
    /// until it is resumed. How far it goes before it stops is `at`, left
    /// out for a pause at its next claim, where what it holds now it
    /// finishes and merges.
    SeatPaused {
        seat: AgentName,
        #[serde(default, skip_serializing_if = "StopAt::is_claim")]
        at: StopAt,
    },
    SeatResumed {
        seat: AgentName,
    },
    /// The person brought a seat up (`ris up`): the supervisor starts it
    /// until its next run starts, or a setup fault is recorded for it,
    /// whichever comes first. With `finish` (left out when false), the
    /// seat is brought up to finish what it holds and take nothing new:
    /// it is not paused while its run goes, its claims are refused, and
    /// the run's stop pauses it.
    SeatUp {
        seat: AgentName,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        finish: bool,
    },
    /// An auditor reviewed a done or merged item. Findings travel as
    /// messages; this records only that the review happened.
    ItemAudited {
        item: ItemId,
        by: AgentName,
    },
    /// An auditor judged how closely one file's change in the phase
    /// should be read. The text part carries `path`, the file, relative
    /// to the repository root, and `why`, one line. The latest one for
    /// a path in a phase is the one shown.
    RiskJudged {
        phase: PhaseId,
        seat: AgentName,
        level: RiskLevel,
    },
    /// Function locations are in the scanned text field `places`.
    SpotPicked {
        phase: PhaseId,
        by: AgentName,
        tip: CommitHash,
        count: usize,
    },
    SpotFinding {
        phase: PhaseId,
        pick: u64,
        place: usize,
        item: ItemId,
        about: Option<ItemId>,
    },
    /// The person leapt into the code of `phase`'s tree at `tip`: the
    /// `count` places drawn are in the scanned text field `places`, as
    /// a spot check's are.
    LeapDrawn {
        phase: PhaseId,
        tip: CommitHash,
        count: usize,
    },
    /// The person said what is wrong at numbered `place` of the leap
    /// `draw`, and `item` was added for it; `about` is the phase item
    /// it bears on, or none for a finding that went to the backlog.
    LeapFinding {
        phase: PhaseId,
        draw: u64,
        place: usize,
        item: ItemId,
        about: Option<ItemId>,
    },
    /// The person read numbered `place` of the leap `draw` and said
    /// nothing is wrong there. No item is added.
    LeapNothingWrong {
        phase: PhaseId,
        draw: u64,
        place: usize,
    },
    /// An auditor did a review of one kind over the phase's whole
    /// change set as it stood at `tip`, the commit at the head of the
    /// phase's work, or null when the project is not in git. What it
    /// found travels as items and messages; this records only that the
    /// review was done. An item merged after it does not undo it, and a
    /// kind recorded again stands beside the earlier record. `raised`
    /// is the items the review added for what it found, as the seat
    /// listed them.
    KindReviewed {
        phase: PhaseId,
        kind: ReviewKind,
        seat: AgentName,
        tip: Option<CommitHash>,
        raised: Vec<ItemId>,
    },
    /// The person closed the phase without a review of this kind.
    /// Written with the close, before it.
    ReviewSkipped {
        phase: PhaseId,
        kind: ReviewKind,
    },
    /// The kinds of review the project's configuration asked of the
    /// phase when the person closed it, the spot check among them where
    /// its scope was not off. A kind left out was turned off then.
    /// Written with the close, before it, so that a closed phase's
    /// reviews are read from what its close was held to and not from
    /// the configuration as it reads later.
    ReviewsAsked {
        phase: PhaseId,
        kinds: Vec<ReviewKind>,
    },
    DecisionRaised {
        decision: DecisionId,
        class: DecisionClass,
        by: Actor,
        about: Option<ItemId>,
        /// How many options the text part carries, as `option.0` and so
        /// on.
        options: usize,
        recommended: usize,
    },
    DecisionTaken {
        decision: DecisionId,
        by: Actor,
        chosen: usize,
    },
    /// The person sent an open decision back to its raiser as unclear.
    /// The text part carries `why`, what they found unclear.
    DecisionSentBack {
        decision: DecisionId,
        by: Actor,
    },
    /// The raiser wrote a decision sent back to it again: the text part
    /// carries `question` and `option.0` and on, for the count given
    /// here, as `DecisionRaised`'s does. Written with the
    /// `DecisionExplained` that gives it its case again. The wording it
    /// replaces stays on the events that carried it.
    DecisionRewritten {
        decision: DecisionId,
        by: Actor,
        options: usize,
        recommended: usize,
    },
    /// An item carries out decisions, cited when it was added. Written
    /// with its `ItemAdded`.
    ItemCarries {
        item: ItemId,
        decisions: Vec<DecisionId>,
    },
    /// A substantive decision was taken with no item in the work to
    /// carry it, or answered outside its options: it waits for a
    /// follow-up. Written with its `DecisionTaken`. A decision taken
    /// before this event kind existed has none, and counts as followed
    /// up.
    FollowUpQueued {
        decision: DecisionId,
    },
    /// A seat, or the person, took a queued decision's follow-up: no
    /// one else takes it while they hold it.
    FollowUpTaken {
        decision: DecisionId,
        by: Actor,
    },
    /// The holder gave a follow-up back to the queue.
    FollowUpReturned {
        decision: DecisionId,
        by: Actor,
    },
    /// What follows from a taken decision: the items that carry it out,
    /// or, with none, that nothing is to be queued, the text part then
    /// carrying `why`. Written with the `DecisionTaken` of a decision
    /// about an item still in the work, answered by an offered option,
    /// citing that item.
    FollowedUp {
        decision: DecisionId,
        by: Actor,
        items: Vec<ItemId>,
    },
    /// The full case for an open decision. The text part carries
    /// `summary`, `why`, and `option.{n}.pro.{k}` and `option.{n}.con.{k}`
    /// for the counts given here, one entry per option. It carries
    /// `fact.{k}` and `fact.{k}.how` for each of `facts`, which says
    /// whether the fact was checked (`how` then cites the check) or not
    /// (`how` then says why); and with `no_facts`, `no_facts`, why the
    /// case lists none. Both are left out when empty, as on events
    /// written before they existed, which keep their hash.
    DecisionExplained {
        decision: DecisionId,
        by: Actor,
        pros: Vec<usize>,
        cons: Vec<usize>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        facts: Vec<crate::fact::Checked>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_facts: bool,
    },
    /// An auditor read an open decision, as worded and with the case it
    /// then had, against the points of the standard that only a reader
    /// checks. `failed` is the points it fails; with none, it passed.
    /// The finding for a failed one is the `MessageSent` written with
    /// this, whose id is `finding`: absent on a passed reading, and on
    /// events written before it existed, which keep their hash. A case
    /// attached after it is not read by it.
    DecisionRead {
        decision: DecisionId,
        by: AgentName,
        failed: Vec<ReaderPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finding: Option<MessageId>,
    },
    /// `ris` refused a substantive decision as `by` raised it, for the
    /// points of the standard a program checks that it failed. Nothing
    /// was raised: this records only that the refusal happened and the
    /// `points` it was for, each once, so that it can be counted.
    DecisionRefused {
        by: Actor,
        points: Vec<Point>,
    },
    /// A check began to run against an item, as one of the checks of
    /// `ris done` or of a merge (`stage`). Its `check_ran` follows when
    /// it ends; one with none after it is running, or was cut off.
    CheckStarted {
        item: ItemId,
        check: CheckId,
        stage: crate::primitives::CheckStage,
    },
    CheckRan {
        item: ItemId,
        check: CheckId,
        passed: bool,
        evidence: EvidenceId,
    },
    /// A check that runs after merges (`when = "after-merge"`) ran on
    /// `commit`, the head of the phase's work, with no agent. `since` is
    /// the phase's merges that landed after the check's last run that
    /// passed, up to the one that made `commit`: on a failure, the
    /// merges one of which is at fault.
    PhaseCheckRan {
        phase: PhaseId,
        check: CheckId,
        commit: CommitHash,
        passed: bool,
        evidence: EvidenceId,
        since: Vec<ItemId>,
    },
    MessageSent {
        message: MessageId,
        from: Actor,
        to: AgentName,
        kind: MessageKind,
        about: Option<ItemId>,
    },
}

/// The free-text part of an event, by field name. Which names an event
/// kind carries is documented on [`Structure`]'s variants; the fold
/// never reads this. The names that carry a number are given by [`key`].
pub type TextPart = BTreeMap<String, Text>;

pub mod key;

/// One entry in the log.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Position in the log, from 1.
    pub seq: u64,
    pub version: u16,
    /// The previous event's `hash`; all zeros for the first.
    pub prev: Hash,
    /// When the shell appended it, in milliseconds since the Unix epoch;
    /// 0 when unknown (an event upgraded from format version 1).
    pub at: u64,
    pub structure: Structure,
    /// `H(salt, text)`, kept after the text is removed.
    pub text_hash: Hash,
    /// `None` once the text has been removed.
    pub salt: Option<Salt>,
    /// `None` once the text has been removed.
    pub text: Option<TextPart>,
    /// The chain hash of this event.
    pub hash: Hash,
}

impl Event {
    /// Build the event that follows `prev` (the head's hash, or
    /// [`Hash::ZERO`] for an empty log).
    pub fn new(
        seq: u64,
        prev: Hash,
        at: u64,
        structure: Structure,
        text: TextPart,
        salt: Salt,
    ) -> Self {
        let text_hash = hash_text(&salt, &text);
        let hash = hash_event(&prev, at, &structure, &text_hash);
        Self {
            seq,
            version: FORMAT_VERSION,
            prev,
            at,
            structure,
            text_hash,
            salt: Some(salt),
            text: Some(text),
            hash,
        }
    }

    /// Remove the text and its salt. The chain hash is unchanged.
    pub fn redacted(self) -> Self {
        Self {
            salt: None,
            text: None,
            ..self
        }
    }

    /// One text field, if the event still has its text.
    pub fn text_field(&self, name: &str) -> Option<&Text> {
        self.text.as_ref()?.get(name)
    }

    /// For a `run_stopped`, its seat and when the run ended, in
    /// milliseconds since the Unix epoch: the event's `ended_at` for a
    /// stop recorded after the run's process was gone, and otherwise the
    /// event's own time, which for a stop recorded as the run ended is
    /// that end. `None` for any other event.
    pub fn run_ended(&self) -> Option<(&AgentName, u64)> {
        match &self.structure {
            Structure::RunStopped { seat, ended_at, .. } => {
                Some((seat, ended_at.unwrap_or(self.at)))
            }
            _ => None,
        }
    }

    /// For a `run_stopped`, its seat and whether the run ended on its
    /// agent tool's usage limit: as the stop's `usage_limit` records it,
    /// or true for a stop that records when its limit resets
    /// (`resets_at`), as one written before stops recorded the first
    /// does; not known where it records neither. `None` for any other
    /// event. Stated here once, for every count of the runs that ended on
    /// a limit and of the starts that followed one.
    pub fn run_ended_on_limit(&self) -> Option<(&AgentName, Option<bool>)> {
        match &self.structure {
            Structure::RunStopped {
                seat,
                usage_limit,
                resets_at,
                ..
            } => Some((seat, usage_limit.or(resets_at.map(|_| true)))),
            _ => None,
        }
    }
}

/// How a record moves the line of merges: a merge joins it by the
/// record that it was asked for, and leaves it by the record of how it
/// ended, made, refused, or gone with neither. Stated here once, for
/// the state's set of items in the line and for the line's order
/// (`ris::merge_line`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMove<'a> {
    Join { item: ItemId, seat: &'a AgentName },
    Leave(ItemId),
}

impl Structure {
    /// How this record moves the line of merges, where it does.
    pub fn line_move(&self) -> Option<LineMove<'_>> {
        match self {
            Self::MergeAsked { item, seat } => Some(LineMove::Join { item: *item, seat }),
            Self::ItemMerged { item, .. }
            | Self::MergeRefused { item, .. }
            | Self::MergeLeft { item } => Some(LineMove::Leave(*item)),
            _ => None,
        }
    }

    /// The record of a merge made, `ItemMerged`, with the lines its
    /// commit changed where it records them: `Some(None)` for a merge
    /// that records no count, `None` for a record that is no merge.
    pub fn merged_lines(&self) -> Option<Option<crate::primitives::MergedLines>> {
        match self {
            Self::ItemMerged {
                lines_added,
                lines_removed,
                ..
            } => Some(
                lines_added
                    .zip(*lines_removed)
                    .map(|(added, removed)| crate::primitives::MergedLines { added, removed }),
            ),
            _ => None,
        }
    }
}

impl Hash {
    /// The `prev` of the first event.
    pub const ZERO: Hash = Hash([0; 32]);
}

fn canonical<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).expect("event parts serialize")
}

fn digest(domain: &str, parts: &[&[u8]]) -> Hash {
    let h = parts
        .iter()
        .fold(Sha256::new_with_prefix(domain.as_bytes()), |h, part| {
            h.chain_update((part.len() as u64).to_be_bytes())
                .chain_update(part)
        });
    Hash(h.finalize().into())
}

/// `H("ris-text-v1" || salt || canonical(text))`.
pub fn hash_text(salt: &Salt, text: &TextPart) -> Hash {
    digest("ris-text-v1", &[&salt.0, &canonical(text)])
}

/// `H("ris-event-v3" || prev || at || canonical(structure) || text_hash)`.
pub fn hash_event(prev: &Hash, at: u64, structure: &Structure, text_hash: &Hash) -> Hash {
    digest(
        "ris-event-v3",
        &[
            &prev.0,
            &at.to_be_bytes(),
            &canonical(structure),
            &text_hash.0,
        ],
    )
}

/// An event as stored by an older format: the structural part as the
/// exact JSON text its hash was computed over, so the old chain can be
/// checked without the old types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub seq: u64,
    pub version: u16,
    pub prev: Hash,
    pub at: u64,
    pub structure: String,
    pub text_hash: Hash,
    pub salt: Option<Salt>,
    pub text: Option<TextPart>,
    pub hash: Hash,
}

/// The chain hash of an older format, over the structure's stored text.
fn hash_raw(e: &RawEvent) -> Option<Hash> {
    let s = e.structure.as_bytes();
    match e.version {
        1 => Some(digest("ris-event-v1", &[&e.prev.0, s, &e.text_hash.0])),
        2 => Some(digest(
            "ris-event-v2",
            &[&e.prev.0, &e.at.to_be_bytes(), s, &e.text_hash.0],
        )),
        _ => None,
    }
}

/// `PhaseOpened` to `phase_opened`.
fn snake(s: &str) -> String {
    s.chars()
        .enumerate()
        .flat_map(|(i, c)| {
            let gap = (i > 0 && c.is_ascii_uppercase()).then_some('_');
            gap.into_iter()
                .chain(std::iter::once(c.to_ascii_lowercase()))
        })
        .collect()
}

/// A version-1 or version-2 structure, as stored, in version 3's form.
/// Field by field, by name; the result must then deserialize as a
/// [`Structure`], which refuses unknown fields.
fn structure_from_old(json: &str) -> Option<Structure> {
    use serde_json::{Value, json};
    let id = |prefix: &str, v: &Value| v.as_u64().map(|n| json!(format!("{prefix}-{n}")));
    let hex = |v: &Value| -> Option<String> {
        let bytes: Option<Vec<u8>> = v
            .as_array()?
            .iter()
            .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
            .collect();
        Some(Hash(bytes?.try_into().ok()?).to_hex())
    };
    let actor = |v: &Value| -> Option<Value> {
        match v {
            Value::String(s) if s == "Person" => Some(json!({ "kind": "person" })),
            Value::Object(o) => Some(json!({ "kind": "agent", "seat": o.get("Agent")?.as_str()? })),
            _ => None,
        }
    };
    let v: Value = serde_json::from_str(json).ok()?;
    let o = v.as_object()?;
    let event = o.get("event")?.as_str()?;
    let new = |k: &str, val: &Value| -> Option<Value> {
        Some(match k {
            "event" => json!(snake(val.as_str()?)),
            "phase" => id("P", val)?,
            "item" => id("I", val)?,
            "decision" => id("D", val)?,
            "message" => id("M", val)?,
            "about" if val.is_null() => Value::Null,
            "about" => id("I", val)?,
            "depends_on" => Value::Array(
                val.as_array()?
                    .iter()
                    .map(|d| id("I", d))
                    .collect::<Option<_>>()?,
            ),
            "report" => json!(hex(val)?),
            "evidence" if event == "CheckRan" => json!(format!("E-{}", hex(val)?)),
            "evidence" => Value::Array(
                val.as_array()?
                    .iter()
                    .map(|e| hex(e).map(|h| json!(format!("E-{h}"))))
                    .collect::<Option<_>>()?,
            ),
            // ItemAudited's `by` is a seat name, already a string.
            "by" if event == "ItemAudited" => val.clone(),
            "by" | "from" => actor(val)?,
            "class" | "kind" => json!(snake(val.as_str()?)),
            "on" => Value::Array(
                val.as_array()?
                    .iter()
                    .map(|b| {
                        let (kind, n) = b.as_object()?.iter().next()?;
                        let prefix = if kind == "Decision" { "D" } else { "I" };
                        Some(json!({ "kind": snake(kind), "id": id(prefix, n)? }))
                    })
                    .collect::<Option<_>>()?,
            ),
            _ => val.clone(),
        })
    };
    let upgraded = o
        .iter()
        .map(|(k, val)| Some((k.clone(), new(k, val)?)))
        .collect::<Option<serde_json::Map<_, _>>>()?;
    serde_json::from_value(Value::Object(upgraded)).ok()
}

/// Rechain a version-1 or version-2 log under the current format. The
/// old chain is verified first, from the stored bytes, so a broken log
/// is not laundered into a valid one. Timestamps are kept (version 1
/// has none: 0). Each phase report, which is a hash over the previous
/// report and the head before the close, is checked against the old
/// chain and recomputed over the new one. Every hash changes: this is
/// the one-off cost of changing the format.
pub fn upgrade(old: &[RawEvent]) -> Result<Vec<Event>, ChainError> {
    // Each step is made from the one before it: the chains so far, and
    // the event the step rechained. The first step has none.
    let first: Result<(Rechain, Option<Event>), ChainError> = Ok((Rechain::default(), None));
    std::iter::successors(Some(first), |step| {
        let (chains, _) = step.as_ref().ok()?;
        let e = old.get(chains.done)?;
        Some(rechain(chains, e).map(|(chains, event)| (chains, Some(event))))
    })
    .filter_map(|step| step.map(|(_, event)| event).transpose())
    .collect()
}

/// Where an upgrade stands after the events it has rechained: how many,
/// and the hash of the last and of the last phase report, in the old
/// chain and in the new.
#[derive(Clone, Copy, Default)]
struct Rechain {
    done: usize,
    prev_old: Hash,
    prev_new: Hash,
    report_old: Hash,
    report_new: Hash,
}

/// Verify old event `e` against the old chain as `chains` leaves it, and
/// give it in the current format on the new chain, with the chains after
/// it.
fn rechain(chains: &Rechain, e: &RawEvent) -> Result<(Rechain, Event), ChainError> {
    use crate::command::report_hash;
    let expected = chains.done as u64 + 1;
    check_sequence(chains.done, expected, e.seq)?;
    let Some(hash) = hash_raw(e) else {
        return Err(ChainError::Version {
            seq: e.seq,
            version: e.version,
        });
    };
    if e.prev != chains.prev_old {
        return Err(ChainError::Link { seq: e.seq });
    }
    if hash != e.hash {
        return Err(ChainError::Hash { seq: e.seq });
    }
    verify_text(e.seq, e.salt.as_ref(), e.text.as_ref(), e.text_hash)?;
    let old_structure =
        structure_from_old(&e.structure).ok_or(ChainError::Unreadable { seq: e.seq })?;
    let (structure, report_old, report_new) = match old_structure {
        Structure::PhaseClosed { report, .. }
            if report != report_hash(&chains.report_old, &e.prev) =>
        {
            return Err(ChainError::Report { seq: e.seq });
        }
        Structure::PhaseClosed { report, phase } => {
            let report_new = report_hash(&chains.report_new, &chains.prev_new);
            (
                Structure::PhaseClosed {
                    phase,
                    report: report_new,
                },
                report,
                report_new,
            )
        }
        other => (other, chains.report_old, chains.report_new),
    };
    let hash = hash_event(&chains.prev_new, e.at, &structure, &e.text_hash);
    let event = Event {
        seq: e.seq,
        version: FORMAT_VERSION,
        prev: chains.prev_new,
        at: e.at,
        structure,
        text_hash: e.text_hash,
        salt: e.salt,
        text: e.text.clone(),
        hash,
    };
    let after = Rechain {
        done: chains.done + 1,
        prev_old: e.hash,
        prev_new: hash,
        report_old,
        report_new,
    };
    Ok((after, event))
}

/// What verification found in a log that holds together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    /// The last event's hash; [`Hash::ZERO`] for an empty log.
    pub head: Hash,
    pub len: u64,
    /// Events whose text has been removed. The chain still verifies.
    pub missing_text: Vec<u64>,
}

/// Why a log does not hold together.
#[derive(Clone, Debug, PartialEq, Eq, derive_more::Display)]
pub enum ChainError {
    /// Sequence numbers must run 1, 2, 3 with no gaps.
    #[display("event at index {at} has seq {found}, expected {expected}")]
    Sequence {
        at: usize,
        expected: u64,
        found: u64,
    },
    /// An event's `prev` is not the hash of the one before.
    #[display("event {seq} does not link to the one before")]
    Link { seq: u64 },
    /// An event's structural part or text hash does not give its hash.
    #[display("event {seq} does not match its hash")]
    Hash { seq: u64 },
    /// An event's text does not give its text hash.
    #[display("event {seq}'s text does not match its text hash")]
    TextHash { seq: u64 },
    /// Text present without a salt, or a salt without text.
    #[display("event {seq} has text without salt or salt without text")]
    HalfRedacted { seq: u64 },
    /// An event format this version cannot read.
    #[display("event {seq} has format version {version}, which this build cannot read")]
    Version { seq: u64, version: u16 },
    /// An old event's structure could not be put in the current form.
    #[display("event {seq}'s structure cannot be read in the current form")]
    Unreadable { seq: u64 },
    /// A phase report does not match the log it was taken over.
    #[display("event {seq}'s report hash does not match the log before it")]
    Report { seq: u64 },
}

impl std::error::Error for ChainError {}

/// Check a log from its first event. Every link and every hash is
/// recomputed; removed text is reported, not failed.
pub fn verify(events: &[Event]) -> Result<Verified, ChainError> {
    verify_after(0, Hash::ZERO, events)
}

/// Verify `events` as the continuation of a verified log of `len`
/// events ending in `head`: what a follower checks as the log grows,
/// without re-reading what it has already verified. The result's `len`
/// and `head` are the whole log's.
pub fn verify_after(len: u64, head: Hash, events: &[Event]) -> Result<Verified, ChainError> {
    let prevs = std::iter::once(head).chain(events.iter().map(|e| e.hash));
    let missing_text = events
        .iter()
        .zip(prevs)
        .enumerate()
        .map(|(at, (e, prev))| verify_one(len + at as u64 + 1, at, prev, e))
        .filter_map(Result::transpose)
        .collect::<Result<Vec<u64>, ChainError>>()?;
    Ok(Verified {
        head: events.last().map_or(head, |e| e.hash),
        len: len + events.len() as u64,
        missing_text,
    })
}

/// Check event `e`, at index `at` of what is verified, as event
/// `expected` of the log, following `prev`. Its `seq` when its text has
/// been removed.
fn verify_one(expected: u64, at: usize, prev: Hash, e: &Event) -> Result<Option<u64>, ChainError> {
    check_sequence(at, expected, e.seq)?;
    if e.version != FORMAT_VERSION {
        return Err(ChainError::Version {
            seq: e.seq,
            version: e.version,
        });
    }
    if e.prev != prev {
        return Err(ChainError::Link { seq: e.seq });
    }
    if hash_event(&e.prev, e.at, &e.structure, &e.text_hash) != e.hash {
        return Err(ChainError::Hash { seq: e.seq });
    }
    verify_text(e.seq, e.salt.as_ref(), e.text.as_ref(), e.text_hash)
}

fn check_sequence(at: usize, expected: u64, found: u64) -> Result<(), ChainError> {
    if found == expected {
        Ok(())
    } else {
        Err(ChainError::Sequence {
            at,
            expected,
            found,
        })
    }
}

/// Verify the text commitment and return the sequence number when text was removed.
fn verify_text(
    seq: u64,
    salt: Option<&Salt>,
    text: Option<&TextPart>,
    expected: Hash,
) -> Result<Option<u64>, ChainError> {
    match (salt, text) {
        (Some(salt), Some(text)) if hash_text(salt, text) != expected => {
            Err(ChainError::TextHash { seq })
        }
        (Some(_), Some(_)) => Ok(None),
        (None, None) => Ok(Some(seq)),
        _ => Err(ChainError::HalfRedacted { seq }),
    }
}

#[cfg(test)]
#[path = "tests/event.rs"]
mod tests;
