//! Commands: what an actor asks the harness to do, and `apply`, which
//! turns a command and the current state into events or a refusal.
//!
//! `apply` is pure. It yields *effects*, each a structural part and a
//! text part; the shell seals them into events with the salts it
//! supplies ([`seal`]), appends them, and folds them into its state.

use itertools::Itertools;

use crate::event::key::{self, Side};
use crate::event::{Event, Salt, Structure, TextPart};
use crate::fact::{self, Fact, Facts};
use crate::ids::{
    ActionId, Actor, AgentName, CheckId, CommitHash, DecisionId, EvidenceId, Hash, ItemId,
    MessageId, PhaseId, named_in,
};
use crate::primitives::{ActionState, Decision, SupervisorEnd};
use crate::primitives::{
    Blocker, ConfigCommand, DecisionClass, DecisionState, FollowUp, ItemState, MessageKind,
    ModelTokens, PhaseState, Process, PushSource, RetireKind, ReviewKind, RiskLevel, RunUsage,
    StopAt, WorkKind,
};
use crate::refusal::Refusal;
use crate::standard::{self, Fault, Point, ReaderPoint};
use crate::state::State;
use crate::text::Text;
use crate::transitions::{
    self, ActionStateKind, CommandKind, DecisionStateKind, FollowUpStateKind, ItemStateKind, Move,
};

/// What a run used, as a run's stop records it: the numbers, and what
/// is known of the name of each of `usage.models`, in its order. Built
/// only by [`RunUsed::new`], from one list of each model's name with its
/// tokens, so it holds exactly one name for each model, and the event
/// recorded from it gives no position past the models the run used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunUsed {
    usage: RunUsage,
    models: Vec<ModelName>,
}

impl RunUsed {
    /// The use `usage` of the run's `models`, each its name with its
    /// tokens, in order; the use's own `models` are replaced by those
    /// tokens, so each name is beside its own.
    pub fn new(
        usage: RunUsage,
        models: impl IntoIterator<Item = (ModelName, ModelTokens)>,
    ) -> RunUsed {
        let (names, tokens) = models.into_iter().unzip();
        RunUsed {
            usage: RunUsage {
                models: tokens,
                ..usage
            },
            models: names,
        }
    }
}

/// The name of one model a run used, as the run's output gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelName {
    /// The output gives it, and the name passes the text checks.
    Named(Text),
    /// The output does not give it.
    NotGiven,
    /// The output gives it, and the text checks (the confidentiality
    /// scan, a length limit) refuse the name, so it is not recorded.
    LeftOut,
}

/// What became of the work a seat left unfinished when its run ended on
/// a usage limit, as [`Command::Checkpoint`] records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checkpointed {
    /// ris made `commit` of it; `left_unmerged` where the worktree held
    /// an unfinished rebase or unmerged paths, which the commit leaves
    /// there; `keeps` is the checkpoint of the item made before it,
    /// where the commit has that one as its second parent.
    Made {
        commit: CommitHash,
        left_unmerged: bool,
        keeps: Option<CommitHash>,
    },
    /// ris made none, and `why`.
    Refused { why: Text },
}

/// What a new item says of the merged work it corrects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rework {
    /// Nothing: refused where its goal cites a finding about an item
    /// that has merged.
    Unstated,
    /// It corrects this item's merged work; the item must have merged.
    Of(ItemId),
    /// It cites a finding about merged work and corrects none of it.
    Disclaimed,
}

impl Rework {
    /// The item whose merged work it corrects, where it cites one.
    pub fn item(self) -> Option<ItemId> {
        match self {
            Self::Of(item) => Some(item),
            Self::Unstated | Self::Disclaimed => None,
        }
    }
}

/// What an actor asks for. Every free-text field is a [`Text`], so it
/// has already passed the confidentiality scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Opens the next phase. The items tagged for it are in it from
    /// then on; with `move_on` their tags move to the phase after it
    /// instead, and it opens with none.
    PhaseOpen {
        goal: Text,
        move_on: bool,
        /// The name the phase's branch takes, where the shell was given
        /// one in place of its default. Kept as the `branch` text of
        /// the opening event, beside `goal`.
        branch: Option<Text>,
    },
    /// Closes the open phase. The report hash is taken over the log's
    /// head and the previous report, never over a rendering. Its items
    /// that have not merged lose their tag.
    PhaseClose,
    /// Closes the open phase as `PhaseClose` does, and records where
    /// its work is on the main line: the commits there where it starts
    /// and ends. For a phase whose closing merge was made elsewhere,
    /// which the shell has found on the main line.
    PhaseCloseMerged {
        first: CommitHash,
        last: CommitHash,
    },
    /// Records that the person reviewed the open phase at `tip`, the
    /// commit at the head of its work (none outside git). The person's
    /// only.
    PhaseReview {
        by: Actor,
        tip: Option<CommitHash>,
    },
    /// Adds an item. With no phase open and no tag given it has no
    /// phase, which is the backlog; it is never refused for lack of an
    /// open phase.
    ItemAdd {
        goal: Text,
        checks: Vec<CheckId>,
        depends_on: Vec<ItemId>,
        tag: Tag,
        /// The decisions the item carries out; each must exist.
        carries: Vec<DecisionId>,
        /// What the item says of the merged work it corrects.
        reworks: Rework,
        /// It is meant as a further item for a finding its goal cites
        /// that another item is already for; without it such an add is
        /// refused.
        further: bool,
        /// Who adds it: the person or a seat, or whoever ran the command
        /// that adds it in its course.
        by: Actor,
    },
    /// Take a queued decision's follow-up, so no one else queues work
    /// for it while it is held. A paused seat is refused.
    FollowUpTake {
        decision: DecisionId,
        by: Actor,
    },
    /// Give a held follow-up back to the queue: its holder, or the
    /// person.
    FollowUpReturn {
        decision: DecisionId,
        by: Actor,
    },
    /// Record what follows from a taken substantive decision: the items
    /// that carry it out, or, with none given, that nothing is to be
    /// queued and `why`. Refused to anyone but the holder, or the
    /// person, while it is held.
    FollowUpRecord {
        decision: DecisionId,
        by: Actor,
        items: Vec<ItemId>,
        why: Option<Text>,
    },
    Claim {
        item: ItemId,
        agent: AgentName,
    },
    /// Record that the brief `to` was given at its claim of `item` said
    /// that merged work had changed code the item cites. The shell gives
    /// this after the claim, since what merged work changed is git's to
    /// say. An item the log holds, which no other seat holds.
    CitedChangeShow {
        item: ItemId,
        to: AgentName,
    },
    /// Raise a decision. A mechanical one is taken at once by the
    /// raiser, with its recommendation, and logged; a substantive one is
    /// queued for the person and sets the item it is about aside.
    DecisionRaise {
        by: Actor,
        about: Option<ItemId>,
        class: DecisionClass,
        question: Text,
        options: Vec<Text>,
        recommended: usize,
        /// For a mechanical decision, why the recommendation holds.
        rationale: Text,
    },
    Decide {
        decision: DecisionId,
        by: Actor,
        chosen: Choice,
        rationale: Text,
    },
    /// The full case for an open decision, for the person to read
    /// before deciding: what it is about, pros and cons per option as
    /// `(option, text)`, why the recommendation holds, and the facts it
    /// rests on.
    Explain {
        decision: DecisionId,
        by: Actor,
        summary: Text,
        pros: Vec<(usize, Text)>,
        cons: Vec<(usize, Text)>,
        why: Text,
        facts: Facts,
    },
    /// The person sending an open decision back to its raiser as
    /// unclear, with `why`, what they found unclear.
    SendBack {
        decision: DecisionId,
        by: Actor,
        why: Text,
    },
    /// The raiser writing a decision sent back to it again: its
    /// question, its options and recommendation, and its case, which
    /// takes the same fields as [`Command::Explain`]'s.
    Rewrite {
        decision: DecisionId,
        by: Actor,
        question: Text,
        options: Vec<Text>,
        recommended: usize,
        summary: Text,
        pros: Vec<(usize, Text)>,
        cons: Vec<(usize, Text)>,
        why: Text,
        facts: Facts,
    },
    /// An auditor's reading of an open decision another seat wrote for
    /// the person, with its case, against the points of the standard
    /// that only a reader checks. A failed reading is sent to the
    /// decision's raiser as a finding, about the item the decision is
    /// about.
    ReadDecision {
        decision: DecisionId,
        by: AgentName,
        verdict: Verdict,
    },
    /// Record that a substantive decision `by` raised was refused for
    /// the `points` of the standard a program checks. The shell gives
    /// this after the refusal of a [`Command::DecisionRaise`], with the
    /// points of that refusal.
    RaiseRefused {
        by: Actor,
        points: Vec<Point>,
    },
    MergeRefused {
        item: ItemId,
        reason: crate::primitives::MergeReason,
    },
    /// Record that a merge vetted `commit` and passed every check on
    /// it, before the commit is put on the branch merges land on. A
    /// done item only.
    MergeChecked {
        item: ItemId,
        commit: CommitHash,
    },
    /// Record that a merge is about to rebase `commit` onto `onto` in
    /// the seat's worktree. A done item only.
    MergeRebasing {
        item: ItemId,
        commit: CommitHash,
        onto: CommitHash,
    },
    /// Record that the merge of a done item was asked for by `seat`,
    /// which holds it: the item's place in the line of merges, which
    /// are made one at a time in the order they were asked for. A done
    /// item only.
    MergeAsked {
        item: ItemId,
        seat: AgentName,
    },
    /// Record that a merge that was asked for left the line of merges
    /// with the merge neither made nor refused for a reason that is
    /// recorded: its process is gone, or it could not be set up.
    MergeLeft {
        item: ItemId,
    },
    /// Record that a supervisor acquired the lock for its first round.
    SupervisorStarted,
    /// Record an exit, linked to the lock owner's start when known.
    SupervisorEnded {
        started: Option<u64>,
        reason: SupervisorEnd,
    },
    /// Record that a worker began the work of `by`'s `ris done` or `ris
    /// merge` of `item`, as the process it identified itself as. An
    /// item the log holds, in any state: the command the worker runs
    /// refuses what it refuses.
    WorkBegin {
        item: ItemId,
        kind: WorkKind,
        by: Actor,
        process: Process,
    },
    /// Record when a closed phase's closing commit reached the main
    /// line's remote-tracking branch. Once for a phase.
    PhasePushed {
        phase: PhaseId,
        pushed_at: u64,
        source: PushSource,
    },
    /// Record that a check began to run against an item, for `ris done`
    /// or for a merge. Claimed or done, as `CheckRan`.
    CheckStarted {
        item: ItemId,
        check: CheckId,
        stage: crate::primitives::CheckStage,
    },
    /// Record a check's run against an item. Any state but Merged.
    CheckRan {
        item: ItemId,
        check: CheckId,
        passed: bool,
        evidence: EvidenceId,
    },
    /// Record the run of a check that runs after merges, on `commit`, the
    /// head of the open phase's work, with the merges `since` its last
    /// run that passed. Who may record it is the shell's to check.
    PhaseCheckRan {
        check: CheckId,
        commit: CommitHash,
        passed: bool,
        evidence: EvidenceId,
        since: Vec<ItemId>,
    },
    Done {
        item: ItemId,
        by: AgentName,
        evidence: Vec<EvidenceId>,
    },
    /// `item`'s merge put `commit` on the branch merges land on. `lines`
    /// are the lines the commit changed, where the merge counted them.
    Merge {
        item: ItemId,
        commit: CommitHash,
        lines: Option<crate::primitives::MergedLines>,
    },
    /// The seat that holds an item hands it over at `commit` (`ris
    /// done`), for ris to run its checks and then its merge with no
    /// agent running.
    HandOver {
        item: ItemId,
        by: AgentName,
        commit: CommitHash,
    },
    /// Record that an auditor has reviewed a done or merged item.
    Audit {
        item: ItemId,
        by: AgentName,
    },
    /// Return a claimed item to ready. The holder may; so may the
    /// person, for a claim whose agent has gone.
    Release {
        item: ItemId,
        by: Actor,
    },
    MessageSend {
        from: Actor,
        to: AgentName,
        kind: MessageKind,
        about: Option<ItemId>,
        body: Text,
    },
    /// Raise a person action: what to do and how to tell it is done,
    /// the items that wait for it (`blocks`) and those it shapes
    /// without holding them up (`informs`). The person's only: an
    /// action is their own to-do. An agent that is blocked raises an
    /// item or a decision instead.
    RaiseAction {
        by: Actor,
        what: Text,
        done_when: Text,
        blocks: Vec<ItemId>,
        informs: Vec<ItemId>,
    },
    /// Give an open action a check: a shell command that passes once it
    /// is done. The person's only, since the person's own commands run
    /// it, outside any agent's sandbox.
    SetActionCheck {
        action: ActionId,
        by: Actor,
        check: Text,
    },
    /// Record a person action done, with evidence or a note. The
    /// person's only.
    ActionDone {
        action: ActionId,
        by: Actor,
        evidence: Vec<EvidenceId>,
        note: Option<Text>,
    },
    /// The runner started a seat's agent, on the person's command. A
    /// paused seat, or one already running, is refused. The event's
    /// text records the runner, and the model and the reasoning level
    /// the run was given where it was given them.
    /// `process` is the process that runs the agent, as it identified
    /// itself. `at_reset` is true where the supervisor starts the seat
    /// because the time its previous stop recorded for its usage limit
    /// to reset has come. `held_back_until` is when the windows its seat
    /// holds back for reset, in milliseconds since the Unix epoch, where
    /// the seat holds back as the run starts, as on `RunStop`: the start
    /// records the hold's beginning or end where it changes it
    /// (`HoldBegan`, `HoldEnded`).
    RunStart {
        seat: AgentName,
        actor: Actor,
        runner: Text,
        model: Option<Text>,
        reasoning: Option<Text>,
        process: Option<Process>,
        at_reset: bool,
        held_back_until: Option<u64>,
    },
    /// The seat's agent stopped. `usage` is what the run used, where its
    /// output reports any; `resets_at` when its tool's usage limit
    /// resets, in milliseconds since the Unix epoch, where the run
    /// stopped on that limit and the tool gave the time. `ended_at` is
    /// when the run ended, in milliseconds since the Unix epoch, for a
    /// stop recorded after the run's process was gone, so later than its
    /// end; `None` for a stop recorded as the run ended, whose event's
    /// time is its end. `held_back_until` is when the windows its seat
    /// held back for reset, in the same unit, where the seat held back as
    /// the run stopped; the stop records the hold's beginning or end
    /// where it changes it (`HoldBegan`, `HoldEnded`). `unreachable` says
    /// that the run ended because its agent tool could not reach its
    /// service. `usage_limit` says whether the run ended on its tool's
    /// usage limit: `None` where how it ended was not read.
    RunStop {
        seat: AgentName,
        actor: Actor,
        status: Option<i32>,
        usage: Option<RunUsed>,
        resets_at: Option<u64>,
        ended_at: Option<u64>,
        held_back_until: Option<u64>,
        unreachable: bool,
        usage_limit: Option<bool>,
    },
    /// A seat reports a fault in its setup (a path it cannot write, a
    /// host it cannot reach, a command it may not run). Not a decision:
    /// nothing is chosen; the person fixes the configuration. Any
    /// seat's, about itself only. `about` is the item the seat holds and
    /// was working when it met the fault, where it holds one.
    SetupFault {
        seat: AgentName,
        what: Text,
        about: Option<ItemId>,
    },
    /// Recording what became of the work `seat` left unfinished on
    /// `item` when its run ended on a usage limit: the checkpoint ris
    /// made of it, or why it made none. Whoever starts the seats records
    /// it.
    Checkpoint {
        item: ItemId,
        seat: AgentName,
        actor: Actor,
        outcome: Checkpointed,
    },
    /// Recording that `seat`, which has `item` claimed, put the work of
    /// the item's checkpoint `commit` in its worktree. A squash leaves no
    /// trace in git, so this is how a checkpoint made of that worktree
    /// afterwards is known to hold that work. The holder's only.
    CheckpointTake {
        item: ItemId,
        seat: AgentName,
        commit: CommitHash,
    },
    /// Returning `item`, which `seat` has claimed, to ready, so that
    /// another seat can take it: the seat's run ended on its agent
    /// tool's usage limit, and the limit resets further off than the
    /// project waits for, or at a time not known (`resets_at`, in
    /// milliseconds since the Unix epoch, where known). `files` are the
    /// files the item's checkpoint changes, a line each, and `words` the
    /// last of the seat's own words in that run, each where it is
    /// recorded. Whoever starts the seats records it.
    PassOn {
        item: ItemId,
        seat: AgentName,
        actor: Actor,
        resets_at: Option<u64>,
        files: Option<Text>,
        words: Option<Text>,
    },
    /// A command of the person's changed the harness's configuration (a
    /// seat's binding, an allow list). Recorded by its name alone, so the
    /// person's steps can be counted. The person's only.
    ConfigChange {
        command: ConfigCommand,
        actor: Actor,
    },
    /// An auditor's spot check of `phase`: the `count` functions drawn
    /// for reading, at the commit `tip`, with their locations in
    /// `places`. `previous` is the phase's latest pick as the shell saw
    /// it when it drew, or none: the pick is refused where another has
    /// been recorded since, so no two picks draw the same functions,
    /// and where `phase` is no longer the open phase. That the seat is
    /// an auditor, and which functions the tree holds, are the shell's
    /// to check: the core knows neither roles nor files.
    SpotPick {
        by: AgentName,
        phase: PhaseId,
        previous: Option<u64>,
        tip: CommitHash,
        places: Text,
        count: usize,
    },
    /// An auditor's finding at one place of a spot check: an item with
    /// `goal` is added, and the finding records which `pick` and which
    /// numbered `place` of it the item came from. A finding `about` an
    /// item of the open phase goes into that phase, and reworks the
    /// item where it is merged; one about no item goes to the backlog.
    /// Refused where `pick` is not a pick of `phase`, where `phase` is
    /// no longer the open phase, and where `about` is not an item of
    /// it. That the place is one of the pick's is the shell's to check.
    SpotFinding {
        by: AgentName,
        phase: PhaseId,
        pick: u64,
        place: usize,
        about: Option<ItemId>,
        goal: Text,
        checks: Vec<CheckId>,
    },
    /// The person's leap into the code of `phase`: the `count` places
    /// drawn for them to read, at the commit `tip`, with their
    /// locations in `places`. Refused to anyone but the person, and
    /// where `phase` is not the open phase. Which functions the tree
    /// holds is the shell's to draw: the core knows no files.
    LeapDraw {
        by: Actor,
        phase: PhaseId,
        tip: CommitHash,
        places: Text,
        count: usize,
    },
    /// The person's answer at one place of a leap: what is wrong there,
    /// as an item with `goal`, placed and linked as a spot check's
    /// finding is (`SpotFinding`), and recorded as the leap's finding.
    /// Refused to anyone but the person, where `draw` is not a leap of
    /// `phase`, where `phase` is not the open phase, and where `about`
    /// is not an item of it. That the place is one of the draw's is the
    /// shell's to check.
    LeapAnswer {
        by: Actor,
        phase: PhaseId,
        draw: u64,
        place: usize,
        about: Option<ItemId>,
        goal: Text,
        checks: Vec<CheckId>,
    },
    /// The person's answer at one place of a leap that nothing is wrong
    /// there: recorded, and no item added. Refused as `LeapAnswer` is,
    /// and as there, that the place is one of the draw's is the shell's
    /// to check.
    LeapNothingWrong {
        by: Actor,
        phase: PhaseId,
        draw: u64,
        place: usize,
    },
    /// An auditor's judgement of how closely one file's change in the
    /// open phase should be read, with one line of why. Recorded again
    /// for the same path, the later one stands. That the seat is an
    /// auditor and the path a changed file is the shell's to check: the
    /// core knows neither roles nor files.
    JudgeRisk {
        by: AgentName,
        level: RiskLevel,
        path: Text,
        why: Text,
    },
    /// An auditor's review of one kind over the open phase's whole
    /// change set, done at `tip`. A kind may be recorded again: the
    /// later record stands beside the earlier. That the seat is an
    /// auditor is the shell's to check: the core knows no roles.
    RecordReview {
        by: AgentName,
        kind: ReviewKind,
        tip: Option<CommitHash>,
        /// The items the review added for what it found.
        raised: Vec<ItemId>,
    },
    /// The open phase is about to close without a review of each of
    /// `kinds`. The shell runs it only inside the person's close, just
    /// before the close itself.
    SkipReviews {
        kinds: Vec<ReviewKind>,
    },
    /// The open phase is about to close, and the configuration asks of
    /// it a review of each of `kinds`. The shell runs it only inside the
    /// person's close, just before the close itself.
    AskReviews {
        kinds: Vec<ReviewKind>,
    },
    /// Pause seats: each goes as far as `at` says, and its next claim or
    /// audit is refused until it is resumed. The person's only.
    Pause {
        seats: Vec<AgentName>,
        at: StopAt,
        actor: Actor,
    },
    Resume {
        seats: Vec<AgentName>,
        actor: Actor,
    },
    /// Bring seats up, for the supervisor to start each; with `finish`,
    /// to finish what each holds and take nothing new. The person's only.
    Up {
        seats: Vec<AgentName>,
        finish: bool,
        actor: Actor,
    },
    /// Replace an item that has not been started with another, which
    /// must exist and stand for itself. The person's only.
    Supersede {
        item: ItemId,
        by: ItemId,
        actor: Actor,
    },
    /// Take items that will not be built out of the work for good, with
    /// one reason for them all and nothing to replace them. Each must be
    /// unmerged and held by no seat, and none may be waited on by an
    /// item left unretired. The person's only. `kind` is why they leave
    /// the work; where none is given, the kind the seats that asked for
    /// the retirement gave is recorded, where each item has an open
    /// request and they agree.
    Retire {
        items: Vec<ItemId>,
        reason: Text,
        kind: Option<RetireKind>,
        actor: Actor,
    },
    /// Ask the person to retire an item in which there is nothing left
    /// to build, for `reason`, which says what merged work leaves
    /// nothing; the item is set aside while the request stands. A seat's
    /// only, of an item nobody else holds and that is not finished;
    /// which seats may ask is the shell's to check. `kind` is why the
    /// seat says the item leaves the work, where it gives one.
    RetireRequest {
        item: ItemId,
        reason: Text,
        kind: Option<RetireKind>,
        actor: Actor,
    },
    /// Refuse the open request to retire an item, for `reason`, which is
    /// sent to the seat that asked; the item returns to ready when
    /// nothing else holds it. The person's only.
    RetireRefuse {
        item: ItemId,
        reason: Text,
        actor: Actor,
    },
    /// Bring an unstarted item from the backlog into the open phase.
    /// The person's only.
    BringIn {
        item: ItemId,
        actor: Actor,
    },
    /// Tag an unstarted item for the open phase, a later phase by
    /// number, or none. A move into or out of the open phase is the
    /// person's only. Which seats may tag at all is the shell's to
    /// check: the core does not know roles.
    Tag {
        item: ItemId,
        phase: Option<PhaseId>,
        actor: Actor,
    },
    /// Record that an item nobody has finished waits on the items `on`,
    /// beside those it already waits on: it is not offered for a claim
    /// until each has merged. Refused where the item would then wait on
    /// itself.
    Depend {
        item: ItemId,
        on: Vec<ItemId>,
        by: Actor,
    },
}

/// Where a new item is tagged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tag {
    /// The open phase; none when no phase is open.
    #[default]
    Open,
    /// A given phase: the open one, or a later one by number.
    Phase(PhaseId),
    /// No phase: the backlog.
    None,
}

impl Command {
    /// The kind the transition table speaks of.
    pub fn kind(&self) -> CommandKind {
        match self {
            Self::PhaseOpen { .. } => CommandKind::PhaseOpen,
            Self::PhaseClose | Self::PhaseCloseMerged { .. } => CommandKind::PhaseClose,
            Self::PhaseReview { .. } => CommandKind::PhaseReview,
            Self::ItemAdd { .. } => CommandKind::ItemAdd,
            Self::Claim { .. } => CommandKind::Claim,
            Self::CitedChangeShow { .. } => CommandKind::CitedChangeShow,
            Self::DecisionRaise {
                class: DecisionClass::Mechanical,
                ..
            } => CommandKind::RaiseMechanical,
            Self::DecisionRaise {
                class: DecisionClass::Substantive,
                ..
            } => CommandKind::RaiseSubstantive,
            Self::Decide { .. } => CommandKind::Decide,
            Self::Explain { .. } => CommandKind::Explain,
            Self::SendBack { .. } => CommandKind::SendBack,
            Self::ReadDecision { .. } => CommandKind::ReadDecision,
            Self::RaiseRefused { .. } => CommandKind::RaiseRefused,
            Self::Rewrite { .. } => CommandKind::Rewrite,
            Self::CheckStarted { .. } => CommandKind::CheckStarted,
            Self::CheckRan { .. } => CommandKind::CheckRan,
            Self::PhaseCheckRan { .. } => CommandKind::PhaseCheckRan,
            Self::MergeRefused { .. } => CommandKind::MergeRefused,
            Self::MergeChecked { .. } => CommandKind::MergeChecked,
            Self::MergeRebasing { .. } => CommandKind::MergeRebasing,
            Self::MergeAsked { .. } => CommandKind::MergeAsked,
            Self::MergeLeft { .. } => CommandKind::MergeLeft,
            Self::SupervisorStarted => CommandKind::SupervisorStarted,
            Self::SupervisorEnded { .. } => CommandKind::SupervisorEnded,
            Self::WorkBegin { .. } => CommandKind::WorkBegin,
            Self::PhasePushed { .. } => CommandKind::PhasePushed,
            Self::Done { .. } => CommandKind::Done,
            Self::Merge { .. } => CommandKind::Merge,
            Self::HandOver { .. } => CommandKind::HandOver,
            Self::MessageSend { .. } => CommandKind::MessageSend,
            Self::Release { .. } => CommandKind::Release,
            Self::Audit { .. } => CommandKind::Audit,
            Self::Supersede { .. } => CommandKind::Supersede,
            Self::Retire { .. } => CommandKind::Retire,
            Self::RetireRequest { .. } => CommandKind::RetireRequest,
            Self::RetireRefuse { .. } => CommandKind::RetireRefuse,
            Self::BringIn { .. } => CommandKind::BringIn,
            Self::Tag { .. } => CommandKind::Tag,
            Self::Depend { .. } => CommandKind::Depend,
            Self::RunStart { .. } => CommandKind::RunStart,
            Self::RunStop { .. } => CommandKind::RunStop,
            Self::SetupFault { .. } => CommandKind::SetupFault,
            Self::Checkpoint { .. } => CommandKind::Checkpoint,
            Self::CheckpointTake { .. } => CommandKind::CheckpointTake,
            Self::PassOn { .. } => CommandKind::PassOn,
            Self::ConfigChange { .. } => CommandKind::ConfigChange,
            Self::JudgeRisk { .. } => CommandKind::JudgeRisk,
            Self::SpotPick { .. } => CommandKind::SpotPick,
            Self::SpotFinding { .. } => CommandKind::SpotFinding,
            Self::LeapDraw { .. } => CommandKind::LeapDraw,
            Self::LeapAnswer { .. } => CommandKind::LeapAnswer,
            Self::LeapNothingWrong { .. } => CommandKind::LeapNothingWrong,
            Self::RecordReview { .. } => CommandKind::RecordReview,
            Self::SkipReviews { .. } => CommandKind::SkipReviews,
            Self::AskReviews { .. } => CommandKind::AskReviews,
            Self::RaiseAction { .. } => CommandKind::RaiseAction,
            Self::ActionDone { .. } => CommandKind::ActionDone,
            Self::SetActionCheck { .. } => CommandKind::SetActionCheck,
            Self::Pause { .. } => CommandKind::Pause,
            Self::Resume { .. } => CommandKind::Resume,
            Self::Up { .. } => CommandKind::Up,
            Self::FollowUpTake { .. } => CommandKind::FollowUpTake,
            Self::FollowUpReturn { .. } => CommandKind::FollowUpReturn,
            Self::FollowUpRecord { .. } => CommandKind::FollowUpRecord,
        }
    }
}

/// What a decider picks: one of the offered options, or an answer of
/// their own. An answer outside the options is recorded as one more
/// option on the decision (index `options`), so the record is complete
/// and the report can mark it. How often that happens per phase says
/// how well the agents are framing options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Option(usize),
    Other(Text),
}

/// What an auditor's reading of a decision found: that it passes every
/// point only a reader checks, or the points it fails, with the finding
/// that goes to its raiser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed {
        points: Vec<ReaderPoint>,
        finding: Text,
    },
}

/// One event's worth of outcome, before it is sealed into the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub structure: Structure,
    pub text: TextPart,
}

impl Effect {
    fn new(structure: Structure) -> Self {
        Self {
            structure,
            text: TextPart::new(),
        }
    }

    /// This effect with `text` in `field`, in place of any text there.
    fn with(self, field: &str, text: &Text) -> Self {
        // A key collected twice keeps its later value
        // (`BTreeMap`'s `FromIterator`).
        let text = self
            .text
            .into_iter()
            .chain(std::iter::once((field.to_owned(), text.clone())))
            .collect();
        Self { text, ..self }
    }

    /// This effect with `text` in `field` where there is one, and as it
    /// is where there is none.
    fn with_some(self, field: &str, text: Option<&Text>) -> Self {
        match text {
            Some(text) => self.with(field, text),
            None => self,
        }
    }
}

fn item_state_kind(s: &ItemState) -> ItemStateKind {
    match s {
        ItemState::Ready => ItemStateKind::Ready,
        ItemState::Claimed { .. } => ItemStateKind::Claimed,
        ItemState::Blocked { .. } => ItemStateKind::Blocked,
        ItemState::Done { .. } => ItemStateKind::Done,
        ItemState::Merged { .. } => ItemStateKind::Merged,
        ItemState::Superseded { .. } => ItemStateKind::Superseded,
        ItemState::Retired { .. } => ItemStateKind::Retired,
    }
}

fn decision_state_kind(s: &DecisionState) -> DecisionStateKind {
    match s {
        DecisionState::Open => DecisionStateKind::Open,
        DecisionState::SentBack { .. } => DecisionStateKind::SentBack,
        DecisionState::Taken { .. } => DecisionStateKind::Taken,
        DecisionState::Superseded(_) => DecisionStateKind::Superseded,
    }
}

fn require_item(state: &State, id: ItemId) -> Result<&crate::primitives::Item, Refusal> {
    state.items.get(&id).ok_or(Refusal::UnknownItem(id))
}

fn require_decision(state: &State, id: DecisionId) -> Result<&Decision, Refusal> {
    state.decisions.get(&id).ok_or(Refusal::UnknownDecision(id))
}

/// Look the item's move up in the table, or refuse.
fn item_move(
    state: &State,
    item: ItemId,
    command: CommandKind,
) -> Result<Move<ItemStateKind>, Refusal> {
    let i = require_item(state, item)?;
    let kind = item_state_kind(&i.state);
    transitions::lookup(transitions::ITEM, kind, command).ok_or(Refusal::IllegalItemTransition {
        item,
        state: i.state.name(),
        command,
    })
}

fn decision_move(
    state: &State,
    decision: DecisionId,
    command: CommandKind,
) -> Result<Move<DecisionStateKind>, Refusal> {
    let d = require_decision(state, decision)?;
    let kind = decision_state_kind(&d.state);
    transitions::lookup(transitions::DECISION, kind, command).ok_or(
        Refusal::IllegalDecisionTransition {
            decision,
            state: d.state.name(),
            command,
        },
    )
}

/// Look the action's move up in the table, or refuse.
fn action_move(
    state: &State,
    action: ActionId,
    command: CommandKind,
) -> Result<Move<ActionStateKind>, Refusal> {
    let a = state
        .actions
        .get(&action)
        .ok_or(Refusal::UnknownAction(action))?;
    let k = match a.state {
        ActionState::Open => ActionStateKind::Open,
        ActionState::Done { .. } => ActionStateKind::Done,
    };
    transitions::lookup(transitions::ACTION, k, command).ok_or(Refusal::IllegalActionTransition {
        action,
        state: if k == ActionStateKind::Open {
            "open"
        } else {
            "done"
        },
        command,
    })
}

/// `H("ris-report-v1" || previous report || log head)`.
pub fn report_hash(previous: &Hash, head: &Hash) -> Hash {
    use sha2::{Digest, Sha256};
    let h = Sha256::new_with_prefix(b"ris-report-v1")
        .chain_update(previous.0)
        .chain_update(head.0);
    Hash(h.finalize().into())
}

/// Apply a command to the state: the effects to append, or a refusal.
/// Nothing is appended here; the shell seals and stores the effects.
pub fn apply(state: &State, command: &Command) -> Result<Vec<Effect>, Refusal> {
    let kind = command.kind();
    match command {
        Command::PhaseOpen {
            goal,
            move_on,
            branch,
        } => phase_open(state, goal, *move_on, branch.as_ref()),

        Command::PhaseClose => phase_close(state, None),
        Command::PhaseCloseMerged { first, last } => phase_close(state, Some((first, last))),

        Command::PhaseReview { by, tip } => {
            if *by != Actor::Person {
                return Err(Refusal::ReviewIsForThePerson);
            }
            let phase = state.require_open_phase()?.id;
            Ok(vec![Effect::new(Structure::PhaseReviewed {
                phase,
                tip: tip.clone(),
            })])
        }

        Command::ItemAdd {
            goal,
            checks,
            depends_on,
            tag,
            carries,
            reworks,
            further,
            by,
        } => item_add(
            state,
            by,
            goal,
            Links {
                checks,
                depends_on,
                carries,
                reworks: *reworks,
                findings: match (reworks, further) {
                    (Rework::Disclaimed, _) => Findings::Cited,
                    (_, true) => Findings::Further,
                    (_, false) => Findings::For,
                },
            },
            tag,
        ),

        Command::FollowUpTake { decision, by } => follow_up_take(state, kind, *decision, by),
        Command::FollowUpReturn { decision, by } => follow_up_return(state, kind, *decision, by),
        Command::FollowUpRecord {
            decision,
            by,
            items,
            why,
        } => follow_up_record(state, kind, *decision, by, items, why.as_ref()),

        Command::Claim { item, agent } => claim(state, kind, *item, agent),

        Command::CitedChangeShow { item, to } => {
            require_item(state, *item)?;
            require_claimant(state, *item, &Actor::Agent(to.clone()))?;
            Ok(vec![Effect::new(Structure::CitedChangeShown {
                item: *item,
                to: to.clone(),
            })])
        }

        Command::DecisionRaise {
            by,
            about,
            class,
            question,
            options,
            recommended,
            rationale,
        } => decision_raise(
            state,
            kind,
            Raise {
                by,
                about: *about,
                class: *class,
                question,
                options,
                recommended: *recommended,
                rationale,
            },
        ),

        Command::Explain {
            decision,
            by,
            summary,
            pros,
            cons,
            why,
            facts,
        } => explain(
            state,
            kind,
            *decision,
            by,
            Case {
                summary,
                pros,
                cons,
                why,
                facts,
            },
        ),

        Command::SendBack { decision, by, why } => send_back(state, kind, *decision, by, why),

        Command::ReadDecision {
            decision,
            by,
            verdict,
        } => read_decision(state, kind, *decision, by, verdict),

        Command::RaiseRefused { by, points } => Ok(vec![Effect::new(Structure::DecisionRefused {
            by: by.clone(),
            points: points.clone(),
        })]),

        Command::Rewrite {
            decision,
            by,
            question,
            options,
            recommended,
            summary,
            pros,
            cons,
            why,
            facts,
        } => rewrite(
            state,
            kind,
            *decision,
            by,
            Wording {
                question,
                options,
                recommended: *recommended,
            },
            Case {
                summary,
                pros,
                cons,
                why,
                facts,
            },
        ),

        Command::Decide {
            decision,
            by,
            chosen,
            rationale,
        } => decide(state, kind, *decision, by, chosen, rationale),

        Command::CheckStarted { item, check, stage } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::CheckStarted {
                item: *item,
                check: check.clone(),
                stage: *stage,
            })])
        }

        Command::CheckRan {
            item,
            check,
            passed,
            evidence,
        } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::CheckRan {
                item: *item,
                check: check.clone(),
                passed: *passed,
                evidence: *evidence,
            })])
        }

        Command::PhaseCheckRan {
            check,
            commit,
            passed,
            evidence,
            since,
        } => {
            let phase = state.require_open_phase()?.id;
            if let Some(unknown) = since.iter().find(|i| !state.items.contains_key(i)) {
                return Err(Refusal::UnknownItem(*unknown));
            }
            Ok(vec![Effect::new(Structure::PhaseCheckRan {
                phase,
                check: check.clone(),
                commit: commit.clone(),
                passed: *passed,
                evidence: *evidence,
                since: since.clone(),
            })])
        }

        Command::MergeRefused { item, reason } => {
            if !state.items.contains_key(item) {
                return Err(Refusal::UnknownItem(*item));
            }
            Ok(vec![Effect::new(Structure::MergeRefused {
                item: *item,
                reason: *reason,
            })])
        }

        Command::MergeChecked { item, commit } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::MergeChecked {
                item: *item,
                commit: commit.clone(),
            })])
        }

        Command::MergeRebasing { item, commit, onto } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::MergeRebasing {
                item: *item,
                commit: commit.clone(),
                onto: onto.clone(),
            })])
        }

        Command::MergeAsked { item, seat } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::MergeAsked {
                item: *item,
                seat: seat.clone(),
            })])
        }

        Command::SupervisorStarted => Ok(vec![Effect::new(Structure::SupervisorStarted)]),
        Command::SupervisorEnded { started, reason } => {
            Ok(vec![Effect::new(Structure::SupervisorEnded {
                started: *started,
                reason: *reason,
            })])
        }

        Command::MergeLeft { item } => {
            if !state.items.contains_key(item) {
                return Err(Refusal::UnknownItem(*item));
            }
            Ok(vec![Effect::new(Structure::MergeLeft { item: *item })])
        }

        Command::WorkBegin {
            item,
            kind: work,
            by,
            process,
        } => {
            if !state.items.contains_key(item) {
                return Err(Refusal::UnknownItem(*item));
            }
            Ok(vec![Effect::new(Structure::WorkBegun {
                item: *item,
                kind: *work,
                by: by.clone(),
                process: *process,
            })])
        }

        Command::PhasePushed {
            phase,
            pushed_at,
            source,
        } => phase_pushed(state, *phase, *pushed_at, *source),

        Command::Done { item, by, evidence } => {
            item_move(state, *item, kind)?;
            require_claimant(state, *item, &Actor::Agent(by.clone()))?;
            if evidence.is_empty() {
                return Err(Refusal::NoEvidence(*item));
            }
            Ok(vec![Effect::new(Structure::ItemDone {
                item: *item,
                evidence: evidence.clone(),
            })])
        }

        Command::Merge {
            item,
            commit,
            lines,
        } => {
            item_move(state, *item, kind)?;
            Ok(vec![Effect::new(Structure::ItemMerged {
                item: *item,
                commit: commit.clone(),
                lines_added: lines.map(|l| l.added),
                lines_removed: lines.map(|l| l.removed),
            })])
        }

        Command::HandOver { item, by, commit } => hand_over(state, kind, *item, by, commit),

        Command::Audit { item, by } => audit(state, kind, *item, by),

        Command::Release { item, by } => {
            item_move(state, *item, kind)?;
            if *by != Actor::Person {
                require_claimant(state, *item, by)?;
            }
            Ok(vec![Effect::new(Structure::ItemReady {
                item: *item,
                by: Some(by.clone()),
            })])
        }

        Command::RunStart {
            seat,
            actor,
            runner,
            model,
            reasoning,
            process,
            at_reset,
            held_back_until,
        } => run_start(
            state,
            seat,
            actor,
            *process,
            *at_reset,
            runner,
            [("model", model), ("reasoning", reasoning)],
        )
        .map(|started| {
            std::iter::once(started)
                .chain(hold_moved(state, seat, *held_back_until))
                .collect()
        }),

        Command::RunStop {
            seat,
            actor,
            status,
            usage,
            resets_at,
            ended_at,
            held_back_until,
            unreachable,
            usage_limit,
        } => run_stop(
            state,
            seat,
            actor,
            usage.as_ref(),
            Structure::RunStopped {
                seat: seat.clone(),
                status: *status,
                resets_at: *resets_at,
                ended_at: *ended_at,
                held_back_until: *held_back_until,
                unreachable: *unreachable,
                usage_limit: *usage_limit,
            },
            *held_back_until,
        ),

        Command::SetupFault { seat, what, about } => {
            about.map_or(Ok(()), |item| fault_about(state, seat, item))?;
            Ok(vec![
                Effect::new(Structure::SetupFault {
                    seat: seat.clone(),
                    about: *about,
                })
                .with("what", what),
            ])
        }

        Command::Checkpoint {
            item,
            seat,
            actor,
            outcome,
        } => {
            require_seat_control(actor)?;
            if !state.items.contains_key(item) {
                return Err(Refusal::UnknownItem(*item));
            }
            Ok(vec![checkpoint_effect(*item, seat, outcome)])
        }

        Command::CheckpointTake { item, seat, commit } => {
            item_move(state, *item, kind)?;
            require_claimant(state, *item, &Actor::Agent(seat.clone()))?;
            Ok(vec![Effect::new(Structure::CheckpointTaken {
                item: *item,
                seat: seat.clone(),
                commit: commit.clone(),
            })])
        }

        Command::PassOn {
            item,
            seat,
            actor,
            resets_at,
            files,
            words,
        } => {
            item_move(state, *item, kind)?;
            require_seat_control(actor)?;
            require_claimant(state, *item, &Actor::Agent(seat.clone()))?;
            Ok(vec![
                Effect::new(Structure::ItemPassedOn {
                    item: *item,
                    seat: seat.clone(),
                    resets_at: *resets_at,
                })
                .with_some("files", files.as_ref())
                .with_some("words", words.as_ref()),
                Effect::new(Structure::ItemReady {
                    item: *item,
                    by: Some(actor.clone()),
                }),
            ])
        }

        Command::ConfigChange { command, actor } => {
            require_seat_control(actor)?;
            Ok(vec![Effect::new(Structure::ConfigChanged {
                command: *command,
            })])
        }

        Command::SpotPick {
            by,
            phase,
            previous,
            tip,
            places,
            count,
        } => {
            check_spot_phase(state, by, *phase)?;
            if state.spot_picks.get(phase).and_then(|v| v.last()).copied() != *previous {
                return Err(Refusal::SpotPickChanged);
            }
            Ok(vec![
                Effect::new(Structure::SpotPicked {
                    phase: *phase,
                    by: by.clone(),
                    tip: tip.clone(),
                    count: *count,
                })
                .with("places", places),
            ])
        }
        Command::SpotFinding {
            by,
            phase,
            pick,
            place,
            about,
            goal,
            checks,
        } => {
            check_spot_phase(state, by, *phase)?;
            if !state
                .spot_picks
                .get(phase)
                .is_some_and(|v| v.contains(pick))
            {
                return Err(Refusal::SpotPickChanged);
            }
            let finding = Effect::new(Structure::SpotFinding {
                phase: *phase,
                pick: *pick,
                place: *place,
                about: *about,
                item: state.next_item_id(),
            });
            let by = Actor::Agent(by.clone());
            finding_item(state, &by, *phase, *about, goal, checks, finding)
        }
        Command::LeapDraw {
            by,
            phase,
            tip,
            places,
            count,
        } => {
            check_leap_phase(state, by, *phase)?;
            Ok(vec![
                Effect::new(Structure::LeapDrawn {
                    phase: *phase,
                    tip: tip.clone(),
                    count: *count,
                })
                .with("places", places),
            ])
        }
        Command::LeapAnswer {
            by,
            phase,
            draw,
            place,
            about,
            goal,
            checks,
        } => {
            check_leap(state, by, *phase, *draw)?;
            let finding = Effect::new(Structure::LeapFinding {
                phase: *phase,
                draw: *draw,
                place: *place,
                about: *about,
                item: state.next_item_id(),
            });
            finding_item(state, by, *phase, *about, goal, checks, finding)
        }
        Command::LeapNothingWrong {
            by,
            phase,
            draw,
            place,
        } => {
            check_leap(state, by, *phase, *draw)?;
            Ok(vec![Effect::new(Structure::LeapNothingWrong {
                phase: *phase,
                draw: *draw,
                place: *place,
            })])
        }
        Command::JudgeRisk {
            by,
            level,
            path,
            why,
        } => judge_risk(state, by, *level, path, why),

        Command::RecordReview {
            by,
            kind,
            tip,
            raised,
        } => {
            require_active_seat(state, by)?;
            let phase = state.require_open_phase()?.id;
            if *kind == ReviewKind::SpotCheck && !state.spot_picks.contains_key(&phase) {
                return Err(Refusal::SpotPickChanged);
            }
            if let Some(unknown) = raised.iter().find(|i| !state.items.contains_key(i)) {
                return Err(Refusal::UnknownItem(*unknown));
            }
            Ok(vec![Effect::new(Structure::KindReviewed {
                phase,
                kind: *kind,
                seat: by.clone(),
                tip: tip.clone(),
                raised: raised.clone(),
            })])
        }

        Command::SkipReviews { kinds } => {
            let phase = state.require_open_phase()?.id;
            Ok(kinds
                .iter()
                .map(|kind| Effect::new(Structure::ReviewSkipped { phase, kind: *kind }))
                .collect())
        }

        Command::AskReviews { kinds } => {
            let phase = state.require_open_phase()?.id;
            Ok(vec![Effect::new(Structure::ReviewsAsked {
                phase,
                kinds: kinds.clone(),
            })])
        }

        Command::RaiseAction {
            by,
            what,
            done_when,
            blocks,
            informs,
        } => raise_action(state, kind, by, what, done_when, blocks, informs),

        Command::SetActionCheck { action, by, check } => {
            action_move(state, *action, kind)?;
            if *by != Actor::Person {
                return Err(Refusal::ActionIsForThePerson(*action));
            }
            if check.as_str().trim().is_empty() {
                return Err(Refusal::MalformedAction);
            }
            Ok(vec![
                Effect::new(Structure::ActionCheckSet { action: *action }).with("check", check),
            ])
        }

        Command::ActionDone {
            action,
            by,
            evidence,
            note,
        } => action_done(state, kind, *action, by, evidence, note.as_ref()),

        Command::Pause { seats, at, actor } => {
            seat_control(actor, seats, |seat| Structure::SeatPaused { seat, at: *at })
        }
        Command::Resume { seats, actor } => {
            seat_control(actor, seats, |seat| Structure::SeatResumed { seat })
        }
        Command::Up {
            seats,
            finish,
            actor,
        } => seat_control(actor, seats, |seat| Structure::SeatUp {
            seat,
            finish: *finish,
        }),

        Command::Supersede { item, by, actor } => supersede(state, kind, *item, *by, actor),

        Command::Retire {
            items,
            reason,
            kind: why,
            actor,
        } => retire(state, kind, items, reason, *why, actor),
        Command::RetireRequest {
            item,
            reason,
            kind: why,
            actor,
        } => retire_request(state, kind, *item, reason, *why, actor),
        Command::RetireRefuse {
            item,
            reason,
            actor,
        } => retire_refuse(state, kind, *item, reason, actor),

        Command::BringIn { item, actor } => {
            if *actor != Actor::Person {
                return Err(Refusal::BringInIsForThePerson(*item));
            }
            let open = state.require_open_phase()?.id;
            item_move(state, *item, kind)?;
            if state.items[item].phase == Some(open) {
                return Err(Refusal::AlreadyInOpenPhase(*item));
            }
            Ok(vec![Effect::new(Structure::ItemScoped {
                item: *item,
                phase: Some(open),
                by: Some(actor.clone()),
            })])
        }

        Command::Tag { item, phase, actor } => tag(state, kind, *item, *phase, actor),
        Command::Depend { item, on, by } => depend(state, kind, *item, on, by),

        Command::MessageSend {
            from,
            to,
            kind: message_kind,
            about,
            body,
        } => message_send(state, from, to, *message_kind, *about, body),
    }
}

fn require_active_seat(state: &State, seat: &AgentName) -> Result<(), Refusal> {
    if state.paused.contains(seat) {
        Err(Refusal::SeatPaused(seat.clone()))
    } else {
        Ok(())
    }
}

/// Refuse anyone but the person what is done to seats (bringing them
/// up or down, pausing, resuming).
pub fn require_seat_control(actor: &Actor) -> Result<(), Refusal> {
    if *actor == Actor::Person {
        Ok(())
    } else {
        Err(Refusal::SeatControlIsForThePerson)
    }
}

fn phase_open(
    state: &State,
    goal: &Text,
    move_on: bool,
    branch: Option<&Text>,
) -> Result<Vec<Effect>, Refusal> {
    if state.open_phase().is_some() {
        return Err(Refusal::PhaseAlreadyOpen);
    }
    let phase = state.next_phase_id();
    let opened = Effect::new(Structure::PhaseOpened { phase })
        .with("goal", goal)
        .with_some("branch", branch);
    let next = PhaseId(phase.0.saturating_add(1));
    let moved = state.tagged(phase).filter(|_| move_on).map(|i| {
        Effect::new(Structure::ItemScoped {
            item: i.id,
            phase: Some(next),
            by: None,
        })
    });
    Ok(std::iter::once(opened).chain(moved).collect())
}

/// Close the open phase; `merged` is where its work is on the main
/// line, when the closing merge was made elsewhere.
fn phase_close(
    state: &State,
    merged: Option<(&CommitHash, &CommitHash)>,
) -> Result<Vec<Effect>, Refusal> {
    let phase = state.require_open_phase()?.id;
    // The report covers the log up to and including this close; the
    // close's own hash is not known until sealed, so the report is taken
    // over the head before it. Verification recomputes it the same way.
    let report = report_hash(&state.last_report, &state.head);
    let closed = Effect::new(Structure::PhaseClosed { phase, report });
    // After the close, so the report covers the phase as it stood: what
    // has not merged goes back to the backlog.
    let unmerged = state
        .tagged(phase)
        .filter(|i| !matches!(i.state, ItemState::Merged { .. }))
        .map(|i| {
            Effect::new(Structure::ItemScoped {
                item: i.id,
                phase: None,
                by: None,
            })
        });
    // Last, so the close is the first event either way and the report is
    // taken over the same head.
    let on_main = merged.map(|(first, last)| {
        Effect::new(Structure::PhaseMerged {
            phase,
            first: first.clone(),
            last: last.clone(),
        })
    });
    Ok(std::iter::once(closed)
        .chain(unmerged)
        .chain(on_main)
        .collect())
}

/// A closed phase's push, recorded once.
fn phase_pushed(
    state: &State,
    phase: PhaseId,
    pushed_at: u64,
    source: PushSource,
) -> Result<Vec<Effect>, Refusal> {
    let known = state
        .phases
        .get(&phase)
        .ok_or(Refusal::UnknownPhase(phase))?;
    if matches!(known.state, PhaseState::Open) {
        return Err(Refusal::PhaseNotClosed(phase));
    }
    if state.pushed.contains_key(&phase) {
        return Err(Refusal::PushRecorded(phase));
    }
    Ok(vec![Effect::new(Structure::PhasePushed {
        phase,
        pushed_at,
        source,
    })])
}

/// An item may wait on `on`: it exists, and the item that stands for it
/// is not retired. A retired item never merges, so depending on it
/// would wait for ever.
fn require_dependency(state: &State, on: ItemId) -> Result<(), Refusal> {
    let dep = require_item(state, on)?;
    match state.items[&state.current(dep.id)].state {
        ItemState::Retired { .. } => Err(Refusal::DependsOnRetired(on)),
        _ => Ok(()),
    }
}

/// What a new item is linked to: its checks, the items it waits on,
/// the decisions it carries out, the merged work it corrects and what
/// it is to the findings its goal cites.
struct Links<'a> {
    checks: &'a [CheckId],
    depends_on: &'a [ItemId],
    carries: &'a [DecisionId],
    reworks: Rework,
    findings: Findings,
}

/// What a new item is to the findings its goal cites.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Findings {
    /// It is for them: refused where another item already is for one.
    For,
    /// It is for them, and meant as a further item for any that another
    /// item is already for; it is recorded as one only where another item
    /// is.
    Further,
    /// It cites them only as what it was read against or as an example,
    /// and is for none of them.
    Cited,
}

/// The events that add an item with `goal` and `links`, tagged as `tag`
/// says, by `by`.
fn item_add(
    state: &State,
    by: &Actor,
    goal: &Text,
    links: Links,
    tag: &Tag,
) -> Result<Vec<Effect>, Refusal> {
    let Links {
        checks,
        depends_on,
        carries,
        reworks,
        findings,
    } = links;
    for d in carries {
        if !state.decisions.contains_key(d) {
            return Err(Refusal::UnknownDecision(*d));
        }
    }
    let open = state.open_phase().map(|p| p.id);
    let to = match tag {
        Tag::Open => open,
        Tag::None => None,
        Tag::Phase(p) if state.takes_items(*p) => Some(*p),
        Tag::Phase(p) => return Err(Refusal::PhaseIsClosed(*p)),
    };
    for d in depends_on {
        require_dependency(state, *d)?;
    }
    if let Some(r) = reworks.item() {
        let reworked = require_item(state, r)?;
        if !matches!(reworked.state, ItemState::Merged { .. }) {
            return Err(Refusal::ReworksUnmerged(r));
        }
    }
    if reworks == Rework::Unstated
        && let Some((message, item)) = finding_about_merged(state, goal)
    {
        return Err(Refusal::FindingNotReworked { message, item });
    }
    let found = match findings {
        Findings::Cited => Vec::new(),
        Findings::For | Findings::Further => findings_cited(state, goal),
    };
    // An item already for a cited finding refuses a plain add, and is
    // what makes an add given --further a further item: without one the
    // flag was not needed, and the event does not record it.
    let has_item = finding_with_item(state, &found);
    if findings == Findings::For
        && let Some((message, item)) = has_item
    {
        return Err(Refusal::FindingHasItem { message, item });
    }
    let item = state.next_item_id();
    // Added where the log stands, in the open phase or in none, which is
    // what a phase's tally counts by; a tag for anywhere else is its own
    // event.
    let added = Effect::new(Structure::ItemAdded {
        item,
        phase: open,
        checks: checks.to_vec(),
        depends_on: depends_on.to_vec(),
        reworks: reworks.item(),
        by: Some(by.clone()),
        findings: found,
        further: findings == Findings::Further && has_item.is_some(),
    })
    .with("goal", goal);
    let scoped = (to != open).then(|| {
        Effect::new(Structure::ItemScoped {
            item,
            phase: to,
            by: None,
        })
    });
    let carried = (!carries.is_empty()).then(|| {
        Effect::new(Structure::ItemCarries {
            item,
            decisions: carries.iter().copied().sorted().dedup().collect(),
        })
    });
    Ok(std::iter::once(added)
        .chain(scoped)
        .chain(carried)
        .collect())
}

/// The first message `goal` cites that is a finding about an item that
/// has merged, with that item. It goes by the ids the goal cites and
/// what the log holds for each, and by none of the goal's other words.
fn finding_about_merged(state: &State, goal: &Text) -> Option<(MessageId, ItemId)> {
    named_in::<MessageId>(goal.as_str()).find_map(|id| {
        let about = finding(state, id)?.about?;
        matches!(state.items.get(&about)?.state, ItemState::Merged { .. }).then_some((id, about))
    })
}

/// The message `id`, where the log holds it as sent with `--kind
/// finding`.
fn finding(state: &State, id: MessageId) -> Option<&crate::primitives::Message> {
    state
        .messages
        .iter()
        .find(|m| m.id == id && m.kind == MessageKind::Finding)
}

/// The findings `goal` cites, each once, in the order it first cites
/// them: the ids it cites of messages the log holds as findings.
fn findings_cited(state: &State, goal: &Text) -> Vec<MessageId> {
    named_in::<MessageId>(goal.as_str())
        .unique()
        .filter(|id| finding(state, *id).is_some())
        .collect()
}

/// The first of `findings` that an item already is for, with that
/// item: one that is neither retired nor superseded, which the work
/// has set aside.
fn finding_with_item(state: &State, findings: &[MessageId]) -> Option<(MessageId, ItemId)> {
    findings.iter().find_map(|m| {
        state
            .items
            .values()
            .find(|i| {
                i.findings.contains(m)
                    && !matches!(
                        i.state,
                        ItemState::Retired { .. } | ItemState::Superseded { .. }
                    )
            })
            .map(|i| (*m, i.id))
    })
}

/// `by` hands `item` over at `commit`: only the seat that holds it, as
/// claimed or as the author of a done item.
fn hand_over(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    by: &AgentName,
    commit: &CommitHash,
) -> Result<Vec<Effect>, Refusal> {
    item_move(state, item, kind)?;
    require_claimant(state, item, &Actor::Agent(by.clone()))?;
    let i = &state.items[&item];
    if let (ItemState::Done { .. }, Some(author)) = (&i.state, &i.author)
        && author != by
    {
        return Err(Refusal::NotTheClaimant {
            item,
            holder: author.clone(),
        });
    }
    Ok(vec![Effect::new(Structure::ItemHandedOver {
        item,
        by: by.clone(),
        commit: commit.clone(),
    })])
}

/// Whether `seat` may start a merge of `item` now: not while the person
/// has it paused at its commit (`ris down --at-commit`), when the merge
/// waits for `ris up`. A merge already running is not asked this, and
/// goes on to its end.
pub fn merge_may_start(state: &State, seat: &AgentName, item: ItemId) -> Result<(), Refusal> {
    match state.stop_at(seat) {
        Some(StopAt::Commit) => Err(Refusal::MergeWaitsForUp {
            seat: seat.clone(),
            item,
        }),
        _ => Ok(()),
    }
}

/// The person's pause, resume or bringing up of `seats`: the event `of`
/// gives for each seat. Refused to anyone but the person.
fn seat_control(
    actor: &Actor,
    seats: &[AgentName],
    of: impl Fn(AgentName) -> Structure,
) -> Result<Vec<Effect>, Refusal> {
    require_seat_control(actor)?;
    Ok(seats
        .iter()
        .map(|seat| Effect::new(of(seat.clone())))
        .collect())
}

fn claim(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    agent: &AgentName,
) -> Result<Vec<Effect>, Refusal> {
    if state.takes_nothing_new(agent) {
        return Err(Refusal::SeatPaused(agent.clone()));
    }
    item_move(state, item, kind)?;
    let i = &state.items[&item];
    // An agent works the open phase's items only; the person brings a
    // backlog item in first.
    let open = state.require_open_phase()?.id;
    if Some(open) != i.phase {
        return Err(Refusal::NotInOpenPhase {
            item,
            phase: i.phase,
        });
    }
    let waiting_on = state.unlanded_dependencies(i);
    if !waiting_on.is_empty() {
        return Err(Refusal::DependenciesOpen { item, waiting_on });
    }
    Ok(vec![Effect::new(Structure::ItemClaimed {
        item,
        agent: agent.clone(),
    })])
}

/// A decision as raised: the fields of [`Command::DecisionRaise`].
struct Raise<'a> {
    by: &'a Actor,
    about: Option<ItemId>,
    class: DecisionClass,
    question: &'a Text,
    options: &'a [Text],
    recommended: usize,
    rationale: &'a Text,
}

fn decision_raise(state: &State, kind: CommandKind, r: Raise) -> Result<Vec<Effect>, Refusal> {
    shaped(r.options, r.recommended)?;
    if r.class == DecisionClass::Substantive {
        written_for_the_person(r.by, wording_faults(r.question, r.options))?;
    }
    if let Some(item) = r.about {
        item_move(state, item, kind)?;
        require_claimant(state, item, r.by)?;
    }
    let decision = state.next_decision_id();
    let raised = worded(
        Effect::new(Structure::DecisionRaised {
            decision,
            class: r.class,
            by: r.by.clone(),
            about: r.about,
            options: r.options.len(),
            recommended: r.recommended,
        }),
        r.question,
        r.options,
    );
    let then = match r.class {
        DecisionClass::Mechanical => Some(
            Effect::new(Structure::DecisionTaken {
                decision,
                by: r.by.clone(),
                chosen: r.recommended,
            })
            .with("rationale", r.rationale),
        ),
        DecisionClass::Substantive => r.about.map(|item| {
            Effect::new(Structure::ItemBlocked {
                item,
                on: vec![Blocker::Decision(decision)],
            })
        }),
    };
    Ok(std::iter::once(raised).chain(then).collect())
}

/// A decision has at least two options, and its recommendation is one
/// of them; refused as malformed otherwise.
fn shaped(options: &[Text], recommended: usize) -> Result<(), Refusal> {
    if options.len() < 2 || recommended >= options.len() {
        Err(Refusal::MalformedDecision)
    } else {
        Ok(())
    }
}

/// `effect` carrying a decision's wording: its question, and each
/// option as `option.{n}`.
fn worded(effect: Effect, question: &Text, options: &[Text]) -> Effect {
    options
        .iter()
        .enumerate()
        .fold(effect.with("question", question), |e, (n, o)| {
            e.with(&key::option(n), o)
        })
}

/// A setup fault of `seat` may be about `item` only where the item is
/// one the seat has in hand (`State::in_hand`): its merge is what ends
/// the fault, so an item another seat carries would end it on that
/// seat's work.
fn fault_about(state: &State, seat: &AgentName, item: ItemId) -> Result<(), Refusal> {
    require_item(state, item)?;
    if state.in_hand(seat).any(|i| i.id == item) {
        Ok(())
    } else {
        Err(Refusal::FaultAboutItemNotHeld {
            item,
            seat: seat.clone(),
        })
    }
}

/// The points of the standard that a question and its options fail.
fn wording_faults(question: &Text, options: &[Text]) -> Vec<Fault> {
    let options: Vec<&str> = options.iter().map(Text::as_str).collect();
    standard::wording(question.as_str(), &options)
}

/// A decision `by` writes for the person is refused where it has
/// `faults`. The person's own is not held to the standard: nobody else
/// has to read it.
fn written_for_the_person(by: &Actor, faults: Vec<Fault>) -> Result<(), Refusal> {
    if *by == Actor::Person || faults.is_empty() {
        Ok(())
    } else {
        Err(Refusal::NotAsADecisionIsWritten { faults })
    }
}

/// The case for a decision: the text fields of [`Command::Explain`].
struct Case<'a> {
    summary: &'a Text,
    pros: &'a [(usize, Text)],
    cons: &'a [(usize, Text)],
    why: &'a Text,
    facts: &'a Facts,
}

fn explain(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
    case: Case,
) -> Result<Vec<Effect>, Refusal> {
    decision_move(state, decision, kind)?;
    let d = &state.decisions[&decision];
    if *by != Actor::Person && *by != d.by {
        return Err(Refusal::NotTheRaiser(decision));
    }
    Ok(vec![case_effect(state, decision, by, d.options, &case)?])
}

/// The `DecisionExplained` that gives `decision`, with `options`
/// options, the case `case`; refused where a point cites no option, the
/// case is thin, or its facts are not as one written for the person
/// lists them ([`listed_facts`]).
fn case_effect(
    state: &State,
    decision: DecisionId,
    by: &Actor,
    options: usize,
    case: &Case,
) -> Result<Effect, Refusal> {
    if let Some((n, _)) = case
        .pros
        .iter()
        .chain(case.cons)
        .find(|(n, _)| *n >= options)
    {
        return Err(Refusal::NoSuchOption {
            decision,
            chosen: *n,
            options,
        });
    }
    let count = |list: &[(usize, Text)], n: usize| list.iter().filter(|(o, _)| *o == n).count();
    let pro_counts: Vec<usize> = (0..options).map(|n| count(case.pros, n)).collect();
    let con_counts: Vec<usize> = (0..options).map(|n| count(case.cons, n)).collect();
    let points: Vec<usize> = (0..options)
        .map(|n| pro_counts[n] + con_counts[n])
        .collect();
    let empty = case.summary.as_str().trim().is_empty() || case.why.as_str().trim().is_empty();
    if !empty {
        written_for_the_person(by, standard::case(case.summary.as_str(), &points))?;
    }
    if empty || standard::unpointed(&points).next().is_some() {
        return Err(Refusal::ThinExplanation(decision));
    }
    let facts = listed_facts(state, decision, by, case.facts)?;
    let points = [(Side::Pro, case.pros), (Side::Con, case.cons)]
        .into_iter()
        .flat_map(|(side, list)| {
            (0..options).flat_map(move |n| {
                list.iter()
                    .filter(move |(o, _)| *o == n)
                    .enumerate()
                    .map(move |(k, (_, text))| (key::point(n, side, k), text))
            })
        });
    let explained = Effect::new(Structure::DecisionExplained {
        decision,
        by: by.clone(),
        pros: pro_counts,
        cons: con_counts,
        facts: facts.iter().map(|f| f.check.checked()).collect(),
        no_facts: matches!(case.facts, Facts::NoneBecause(_)),
    })
    .with("summary", case.summary)
    .with("why", case.why);
    let explained = match case.facts {
        Facts::NoneBecause(why) => explained.with(key::NO_FACTS, why),
        Facts::Listed(_) => explained,
    };
    let explained = facts.iter().enumerate().fold(explained, |e, (k, f)| {
        e.with(&key::fact(k), &f.fact)
            .with(&key::fact_how(k), &f.how)
    });
    Ok(points.fold(explained, |e, (field, text)| e.with(&field, text)))
}

/// The facts a case lists, each found where its check cites it. A case
/// a seat writes for the person lists at least one, checked or not, or
/// says why it rests on none; the person's own is held to neither.
fn listed_facts<'a>(
    state: &State,
    decision: DecisionId,
    by: &Actor,
    facts: &'a Facts,
) -> Result<&'a [Fact], Refusal> {
    let listed: &[Fact] = match facts {
        Facts::Listed(listed) if listed.is_empty() && *by != Actor::Person => {
            return Err(Refusal::NoFactsListed(decision));
        }
        Facts::Listed(listed) => listed,
        Facts::NoneBecause(why) if !why.as_str().trim().is_empty() => &[],
        Facts::NoneBecause(_) => return Err(Refusal::NoFactsListed(decision)),
    };
    // Numbered by place in the list as given, unchecked facts included:
    // `missing` finds nothing to look up in one.
    match listed
        .iter()
        .enumerate()
        .find_map(|(n, f)| fact::missing(state, &f.check).map(|m| (n, m)))
    {
        Some((n, missing)) => Err(Refusal::FactNotFound {
            decision,
            fact: n + 1,
            missing,
        }),
        None => Ok(listed),
    }
}

/// `decision`'s wording as written again: the fields of
/// [`Command::Rewrite`] that [`Command::DecisionRaise`] also takes.
struct Wording<'a> {
    question: &'a Text,
    options: &'a [Text],
    recommended: usize,
}

/// The person sends an open decision back to its raiser, saying what is
/// unclear. It leaves their queue; the item it set aside stays aside.
fn send_back(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
    why: &Text,
) -> Result<Vec<Effect>, Refusal> {
    decision_move(state, decision, kind)?;
    if *by != Actor::Person {
        return Err(Refusal::SendBackIsForThePerson(decision));
    }
    if why.as_str().trim().is_empty() {
        return Err(Refusal::SendBackNeedsReason(decision));
    }
    Ok(vec![
        Effect::new(Structure::DecisionSentBack {
            decision,
            by: by.clone(),
        })
        .with("why", why),
    ])
}

/// An auditor's reading of an open decision is recorded, and a failed
/// one goes to the decision's raiser as a finding. What is read is a
/// decision another seat wrote for the person, with its case: the
/// person's own is held to no standard, and one with no case is not yet
/// what the person will read.
fn read_decision(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &AgentName,
    verdict: &Verdict,
) -> Result<Vec<Effect>, Refusal> {
    require_active_seat(state, by)?;
    decision_move(state, decision, kind)?;
    let d = &state.decisions[&decision];
    let Actor::Agent(raiser) = &d.by else {
        return Err(Refusal::ReadIsOfASeatsDecision(decision));
    };
    if raiser == by {
        return Err(Refusal::ReadOwnDecision(decision));
    }
    if d.explained.is_none() {
        return Err(Refusal::NoCaseToRead(decision));
    }
    let read = |failed: &[ReaderPoint], finding: Option<MessageId>| {
        Effect::new(Structure::DecisionRead {
            decision,
            by: by.clone(),
            failed: failed.to_vec(),
            finding,
        })
    };
    let message = state.next_message_id();
    match verdict {
        Verdict::Passed => Ok(vec![read(&[], None)]),
        Verdict::Failed { points, .. } if points.is_empty() => {
            Err(Refusal::FailedReadingNamesNoPoint(decision))
        }
        Verdict::Failed { points, finding } => Ok(vec![
            read(points, Some(message)),
            Effect::new(Structure::MessageSent {
                message,
                from: Actor::Agent(by.clone()),
                to: raiser.clone(),
                kind: MessageKind::Finding,
                about: d.about,
            })
            .with("body", finding),
        ]),
    }
}

/// The raiser writes a decision sent back to it again, wording and case
/// together, and it is back in the person's queue under its number.
fn rewrite(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
    wording: Wording,
    case: Case,
) -> Result<Vec<Effect>, Refusal> {
    decision_move(state, decision, kind)?;
    if *by != state.decisions[&decision].by {
        return Err(Refusal::RewriteIsForTheRaiser(decision));
    }
    shaped(wording.options, wording.recommended)?;
    written_for_the_person(by, wording_faults(wording.question, wording.options))?;
    let options = wording.options.len();
    let explained = case_effect(state, decision, by, options, &case)?;
    let rewritten = worded(
        Effect::new(Structure::DecisionRewritten {
            decision,
            by: by.clone(),
            options,
            recommended: wording.recommended,
        }),
        wording.question,
        wording.options,
    );
    Ok(vec![rewritten, explained])
}

fn decide(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
    chosen: &Choice,
    rationale: &Text,
) -> Result<Vec<Effect>, Refusal> {
    decision_move(state, decision, kind)?;
    let d = &state.decisions[&decision];
    if d.class == DecisionClass::Substantive && *by != Actor::Person {
        return Err(Refusal::SubstantiveIsForThePerson(decision));
    }
    let taken = match chosen {
        Choice::Option(n) => {
            if d.is_own_answer(*n) {
                return Err(Refusal::NoSuchOption {
                    decision,
                    chosen: *n,
                    options: d.options,
                });
            }
            Effect::new(Structure::DecisionTaken {
                decision,
                by: by.clone(),
                chosen: *n,
            })
        }
        Choice::Other(answer) => Effect::new(Structure::DecisionTaken {
            decision,
            by: by.clone(),
            chosen: Decision::own_answer_number(d.options),
        })
        .with("other", answer),
    };
    let follow_up = (d.class == DecisionClass::Substantive)
        .then(|| follow_up_on_taking(state, decision, by, matches!(chosen, Choice::Option(_))));
    // Items blocked only on this decision come back to Ready.
    Ok(std::iter::once(taken.with("rationale", rationale))
        .chain(follow_up)
        .chain(unblocked_by(state, Blocker::Decision(decision)))
        .collect())
}

/// What follows from a substantive decision as it is taken. One about
/// an item still in the work, answered by an offered option, is carried
/// by that item, whose brief already shows the answer. Any other (about
/// no item, about one merged, superseded or retired, or answered in the
/// decider's own words) is queued for a follow-up.
pub fn follow_up_on_taking(
    state: &State,
    decision: DecisionId,
    by: &Actor,
    offered: bool,
) -> Effect {
    let in_work = |item: &ItemId| state.items.get(item).is_some_and(|i| !i.state.is_settled());
    match state.decisions[&decision].about.filter(in_work) {
        Some(item) if offered => Effect::new(Structure::FollowedUp {
            decision,
            by: by.clone(),
            items: vec![item],
        }),
        _ => Effect::new(Structure::FollowUpQueued { decision }),
    }
}

fn follow_up_state_kind(f: &FollowUp) -> FollowUpStateKind {
    match f {
        FollowUp::Unrecorded => FollowUpStateKind::Unrecorded,
        FollowUp::Queued => FollowUpStateKind::Queued,
        FollowUp::Held { .. } => FollowUpStateKind::Held,
        FollowUp::Done { .. } => FollowUpStateKind::Done,
    }
}

/// Look the follow-up's move up in the table, or refuse. Only a taken
/// substantive decision has one.
fn follow_up_move(
    state: &State,
    decision: DecisionId,
    command: CommandKind,
) -> Result<Move<FollowUpStateKind>, Refusal> {
    let d = require_decision(state, decision)?;
    if d.class != DecisionClass::Substantive || !matches!(d.state, DecisionState::Taken { .. }) {
        return Err(Refusal::NoFollowUp(decision));
    }
    let kind = follow_up_state_kind(&d.follow_up);
    transitions::lookup(transitions::FOLLOW_UP, kind, command).ok_or_else(|| match &d.follow_up {
        FollowUp::Held { by, .. } => Refusal::FollowUpHeld {
            decision,
            holder: by.clone(),
        },
        FollowUp::Queued => Refusal::FollowUpNotHeld(decision),
        _ => Refusal::AlreadyFollowedUp(decision),
    })
}

/// Refuse `by` a follow-up someone else holds; the person may always
/// act on one.
fn require_follow_up_holder(
    state: &State,
    decision: DecisionId,
    by: &Actor,
) -> Result<(), Refusal> {
    match &state.decisions[&decision].follow_up {
        FollowUp::Held { by: holder, .. } if holder != by && *by != Actor::Person => {
            Err(Refusal::FollowUpHeld {
                decision,
                holder: holder.clone(),
            })
        }
        _ => Ok(()),
    }
}

fn follow_up_take(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    if let Actor::Agent(seat) = by
        && state.takes_nothing_new(seat)
    {
        return Err(Refusal::SeatPaused(seat.clone()));
    }
    follow_up_move(state, decision, kind)?;
    Ok(vec![Effect::new(Structure::FollowUpTaken {
        decision,
        by: by.clone(),
    })])
}

fn follow_up_return(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    follow_up_move(state, decision, kind)?;
    require_follow_up_holder(state, decision, by)?;
    Ok(vec![Effect::new(Structure::FollowUpReturned {
        decision,
        by: by.clone(),
    })])
}

fn follow_up_record(
    state: &State,
    kind: CommandKind,
    decision: DecisionId,
    by: &Actor,
    items: &[ItemId],
    why: Option<&Text>,
) -> Result<Vec<Effect>, Refusal> {
    follow_up_move(state, decision, kind)?;
    require_follow_up_holder(state, decision, by)?;
    for i in items {
        if !state.items.contains_key(i) {
            return Err(Refusal::UnknownItem(*i));
        }
    }
    let why = why.filter(|w| !w.as_str().trim().is_empty());
    if items.is_empty() && why.is_none() {
        return Err(Refusal::FollowUpNeedsReason(decision));
    }
    let effect = Effect::new(Structure::FollowedUp {
        decision,
        by: by.clone(),
        items: items.iter().copied().sorted().dedup().collect(),
    })
    .with_some("why", why);
    Ok(vec![effect])
}

/// The items blocked on nothing but `blocker`, moved back to Ready.
fn unblocked_by(state: &State, blocker: Blocker) -> impl Iterator<Item = Effect> + '_ {
    state.items.values().filter_map(move |i| match &i.state {
        ItemState::Blocked { on } if on.iter().all(|b| *b == blocker) => {
            Some(Effect::new(Structure::ItemReady {
                item: i.id,
                by: None,
            }))
        }
        _ => None,
    })
}

fn audit(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    by: &AgentName,
) -> Result<Vec<Effect>, Refusal> {
    require_active_seat(state, by)?;
    item_move(state, item, kind)?;
    let i = &state.items[&item];
    if i.author.as_ref() == Some(by) {
        return Err(Refusal::AuditOwnWork(item));
    }
    if i.audited_by.contains(by) {
        return Err(Refusal::AlreadyAudited {
            item,
            by: by.clone(),
        });
    }
    Ok(vec![Effect::new(Structure::ItemAudited {
        item,
        by: by.clone(),
    })])
}

/// A run's start, listing the items its seat holds as it starts and the
/// `process` that runs it, its text the runner and each of `given` (the
/// model and the reasoning level) that the run was given. What the start
/// changes of its seat's hold ([`hold_moved`]) the caller adds after it.
fn run_start(
    state: &State,
    seat: &AgentName,
    actor: &Actor,
    process: Option<Process>,
    at_reset: bool,
    runner: &Text,
    given: [(&'static str, &Option<Text>); 2],
) -> Result<Effect, Refusal> {
    require_seat_control(actor)?;
    require_active_seat(state, seat)?;
    if let Some(at) = state.running.get(seat) {
        return Err(Refusal::AlreadyRunning {
            seat: seat.clone(),
            since: *at,
        });
    }
    let started = Effect::new(Structure::RunStarted {
        seat: seat.clone(),
        by: Some(actor.clone()),
        holding: state.held_by(seat),
        process,
        at_reset,
    })
    .with("runner", runner);
    Ok(given.into_iter().fold(started, |e, (field, text)| {
        e.with_some(field, text.as_ref())
    }))
}

/// What a run's start or stop that finds `seat` holding back until
/// `held_back_until` (or, with `None`, not holding back) records of the
/// hold, by what the log last recorded of it (`State::holding_back`):
/// that a hold began, where the log has none standing; that it ended,
/// where the log has one standing and the seat no longer holds back;
/// and nothing where neither changes, so that each hold is recorded
/// once, however many runs start and stop during it.
fn hold_moved(state: &State, seat: &AgentName, held_back_until: Option<u64>) -> Option<Effect> {
    let standing = state.holding_back.contains_key(seat);
    match held_back_until {
        Some(until) if !standing => Some(Effect::new(Structure::HoldBegan {
            seat: seat.clone(),
            until,
        })),
        None if standing => Some(Effect::new(Structure::HoldEnded { seat: seat.clone() })),
        _ => None,
    }
}

/// A run's stop, and what it used where its output reports any: the
/// use as an event of its own beside the stop, citing the run by the
/// event that started it, with each model's name in its text and the
/// position of each name left out in its `left_out`. `stopped` is the
/// stop's event, with what the command gave of it kept as given, and
/// after it comes the change the stop makes to its seat's hold, where
/// `held_back_until` makes one ([`hold_moved`]).
fn run_stop(
    state: &State,
    seat: &AgentName,
    actor: &Actor,
    used: Option<&RunUsed>,
    stopped: Structure,
    held_back_until: Option<u64>,
) -> Result<Vec<Effect>, Refusal> {
    require_seat_control(actor)?;
    let Some(run) = state.running.get(seat) else {
        return Err(Refusal::NotRunning(seat.clone()));
    };
    let stopped = Effect::new(stopped);
    let used = used.map(|used| run_used_effect(seat, *run, used));
    Ok(std::iter::once(stopped)
        .chain(used)
        .chain(hold_moved(state, seat, held_back_until))
        .collect())
}

/// The event that records what became of `seat`'s unfinished work on
/// `item`: the checkpoint made, or that none was, with why in its text.
fn checkpoint_effect(item: ItemId, seat: &AgentName, outcome: &Checkpointed) -> Effect {
    match outcome {
        Checkpointed::Made {
            commit,
            left_unmerged,
            keeps,
        } => Effect::new(Structure::CheckpointMade {
            item,
            seat: seat.clone(),
            commit: commit.clone(),
            left_unmerged: *left_unmerged,
            keeps: keeps.clone(),
        }),
        Checkpointed::Refused { why } => Effect::new(Structure::CheckpointRefused {
            item,
            seat: seat.clone(),
        })
        .with("why", why),
    }
}

/// The `run_used` event of a run: `left_out` and the text part both
/// read from the one name per model, so they cannot disagree.
fn run_used_effect(seat: &AgentName, run: u64, used: &RunUsed) -> Effect {
    let left_out = (0u32..)
        .zip(&used.models)
        .filter(|(_, m)| **m == ModelName::LeftOut)
        .map(|(n, _)| n)
        .collect();
    let event = Effect::new(Structure::RunUsed {
        seat: seat.clone(),
        run,
        usage: used.usage.clone(),
        left_out,
    });
    used.models
        .iter()
        .enumerate()
        .fold(event, |e, (n, model)| match model {
            ModelName::Named(name) => e.with(&key::model(n), name),
            ModelName::NotGiven | ModelName::LeftOut => e,
        })
}

fn check_spot_phase(state: &State, by: &AgentName, phase: PhaseId) -> Result<(), Refusal> {
    require_active_seat(state, by)?;
    if state.open_phase().map(|p| p.id) != Some(phase) {
        return Err(Refusal::SpotPickChanged);
    }
    Ok(())
}

/// Refuse a leap to anyone but the person, and in any phase but the
/// open one.
fn check_leap_phase(state: &State, by: &Actor, phase: PhaseId) -> Result<(), Refusal> {
    if *by != Actor::Person {
        return Err(Refusal::LeapIsForThePerson);
    }
    if state.require_open_phase()?.id != phase {
        return Err(Refusal::LeapPhaseChanged(phase));
    }
    Ok(())
}

/// Refuse an answer at a place of the leap `draw` as a leap is refused
/// (`check_leap_phase`), and where `draw` is not a leap of `phase`.
fn check_leap(state: &State, by: &Actor, phase: PhaseId, draw: u64) -> Result<(), Refusal> {
    check_leap_phase(state, by, phase)?;
    if !state.is_leap(phase, draw) {
        return Err(Refusal::NotALeap(draw));
    }
    Ok(())
}

/// The item a finding at a drawn place adds, followed by `finding`,
/// the event that records where it came from. A finding `about` an item
/// of `phase` goes into that phase, and one about none to the backlog.
/// It reworks the item `about` cites where that item has merged, and
/// nothing else: a finding its text cites is what it was read against,
/// not work it corrects nor a finding it is for, and neither `ris
/// audit` nor `ris leap` has a --reworks, --no-rework or --further to
/// say otherwise.
fn finding_item(
    state: &State,
    by: &Actor,
    phase: PhaseId,
    about: Option<ItemId>,
    goal: &Text,
    checks: &[CheckId],
    finding: Effect,
) -> Result<Vec<Effect>, Refusal> {
    if let Some(id) = about
        && state.items.get(&id).and_then(|i| i.phase) != Some(phase)
    {
        return Err(Refusal::NotInOpenPhase {
            item: id,
            phase: state.items.get(&id).and_then(|i| i.phase),
        });
    }
    let tag = if about.is_some() {
        Tag::Open
    } else {
        Tag::None
    };
    let links = Links {
        checks,
        depends_on: &[],
        carries: &[],
        reworks: about
            .filter(|id| matches!(state.items[id].state, ItemState::Merged { .. }))
            .map_or(Rework::Disclaimed, Rework::Of),
        findings: Findings::Cited,
    };
    Ok(item_add(state, by, goal, links, &tag)?
        .into_iter()
        .chain([finding])
        .collect())
}

fn judge_risk(
    state: &State,
    by: &AgentName,
    level: RiskLevel,
    path: &Text,
    why: &Text,
) -> Result<Vec<Effect>, Refusal> {
    require_active_seat(state, by)?;
    let phase = state.require_open_phase()?.id;
    Ok(vec![
        Effect::new(Structure::RiskJudged {
            phase,
            seat: by.clone(),
            level,
        })
        .with("path", path)
        .with("why", why),
    ])
}

fn raise_action(
    state: &State,
    kind: CommandKind,
    by: &Actor,
    what: &Text,
    done_when: &Text,
    blocks: &[ItemId],
    informs: &[ItemId],
) -> Result<Vec<Effect>, Refusal> {
    if *by != Actor::Person {
        return Err(Refusal::RaiseActionIsForThePerson);
    }
    if what.as_str().trim().is_empty() || done_when.as_str().trim().is_empty() {
        return Err(Refusal::MalformedAction);
    }
    for item in blocks {
        item_move(state, *item, kind)?;
    }
    for item in informs {
        let i = require_item(state, *item)?;
        if i.state.is_settled() {
            return Err(Refusal::SettledItem(*item));
        }
    }
    let action = state.next_action_id();
    let raised = Effect::new(Structure::ActionRaised {
        action,
        by: by.clone(),
        blocks: blocks.to_vec(),
        informs: informs.to_vec(),
    })
    .with("what", what)
    .with("done_when", done_when);
    let blocked = blocks
        .iter()
        .map(|item| set_aside_on(state, *item, Blocker::Action(action)));
    Ok(std::iter::once(raised).chain(blocked).collect())
}

/// `item` set aside on `blocker` as well as on what it is set aside on
/// already, if anything.
fn set_aside_on(state: &State, item: ItemId, blocker: Blocker) -> Effect {
    let on = blockers(state, item)
        .iter()
        .cloned()
        .chain(std::iter::once(blocker))
        .collect();
    Effect::new(Structure::ItemBlocked { item, on })
}

/// What `item` is set aside on: nothing unless it is blocked.
fn blockers(state: &State, item: ItemId) -> &[Blocker] {
    match &state.items[&item].state {
        ItemState::Blocked { on } => on,
        _ => &[],
    }
}

fn action_done(
    state: &State,
    kind: CommandKind,
    action: ActionId,
    by: &Actor,
    evidence: &[EvidenceId],
    note: Option<&Text>,
) -> Result<Vec<Effect>, Refusal> {
    action_move(state, action, kind)?;
    if *by != Actor::Person {
        return Err(Refusal::ActionIsForThePerson(action));
    }
    let note = note.filter(|n| !n.as_str().trim().is_empty());
    if evidence.is_empty() && note.is_none() {
        return Err(Refusal::ActionNeedsResult(action));
    }
    let done = Effect::new(Structure::ActionDone {
        action,
        evidence: evidence.to_vec(),
    })
    .with_some("note", note);
    // Items blocked only on this action come back to Ready.
    Ok(std::iter::once(done)
        .chain(unblocked_by(state, Blocker::Action(action)))
        .collect())
}

fn supersede(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    by: ItemId,
    actor: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    if *actor != Actor::Person {
        return Err(Refusal::SupersedeIsForThePerson(item));
    }
    item_move(state, item, kind)?;
    let replacement = require_item(state, by)?;
    if by == item
        || matches!(replacement.state, ItemState::Superseded { .. })
        || state.would_wait_on_itself(item, by)
    {
        return Err(Refusal::NotAReplacement { item, by });
    }
    Ok(vec![Effect::new(Structure::ItemSuperseded { item, by })])
}

fn retire(
    state: &State,
    kind: CommandKind,
    items: &[ItemId],
    reason: &Text,
    why: Option<RetireKind>,
    actor: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    if *actor != Actor::Person {
        return Err(Refusal::RetireIsForThePerson);
    }
    require_reason(reason)?;
    // Each item once, in the order given.
    let named: Vec<ItemId> = items.iter().copied().unique().collect();
    if named.is_empty() {
        return Err(Refusal::NothingToRetire);
    }
    for item in &named {
        item_move(state, *item, kind)?;
        if state.merging.contains(item) {
            return Err(Refusal::RetireWhileMerging(*item));
        }
    }
    // An item still in the work that waits on one given here would wait
    // for ever: refuse, unless it is given too.
    for item in &named {
        let waiting = waiting_on_retired(state, *item, &named);
        if !waiting.is_empty() {
            return Err(Refusal::RetireWaitedOn {
                item: *item,
                waiting,
            });
        }
    }
    let kind = why.or_else(|| requested_kind(state, &named));
    Ok(vec![
        Effect::new(Structure::ItemsRetired { items: named, kind }).with("reason", reason),
    ])
}

/// The kind the open requests to retire `items` give, where every item
/// has one and they give the same: what a retire that gives no kind of
/// its own is recorded with.
fn requested_kind(state: &State, items: &[ItemId]) -> Option<RetireKind> {
    items
        .iter()
        .map(|item| state.items[item].retire_request.as_ref()?.kind)
        .all_equal_value()
        .ok()
        .flatten()
}

/// A seat asks the person to retire `item`, which it found nothing left
/// to build in: one that is not finished, that no other seat holds and
/// that has no request open. It is set aside on the request beside what
/// it is set aside on already; one the seat held, it gives up.
fn retire_request(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    reason: &Text,
    why: Option<RetireKind>,
    actor: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    let Actor::Agent(by) = actor else {
        return Err(Refusal::RetireRequestIsForASeat(item));
    };
    require_active_seat(state, by)?;
    item_move(state, item, kind)?;
    require_claimant(state, item, actor)?;
    require_reason(reason)?;
    if require_item(state, item)?.retire_request.is_some() {
        return Err(Refusal::RetireAlreadyRequested(item));
    }
    Ok(vec![
        Effect::new(Structure::RetireRequested {
            item,
            by: by.clone(),
            kind: why,
        })
        .with("reason", reason),
        set_aside_on(state, item, Blocker::RetireRequest),
    ])
}

/// The person refuses the open request to retire `item`, and `reason`
/// goes to the seat that asked as a handoff about the item. The item
/// returns to ready when nothing else holds it.
fn retire_refuse(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    reason: &Text,
    actor: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    if *actor != Actor::Person {
        return Err(Refusal::RetireRefuseIsForThePerson(item));
    }
    let Some(request) = &require_item(state, item)?.retire_request else {
        return Err(Refusal::NoRetireRequest(item));
    };
    item_move(state, item, kind)?;
    require_reason(reason)?;
    let message = state.next_message_id();
    let held = blockers(state, item)
        .iter()
        .any(|b| *b != Blocker::RetireRequest);
    let ready = (!held).then_some(Effect::new(Structure::ItemReady { item, by: None }));
    Ok([
        Effect::new(Structure::RetireRefused { item, message }),
        Effect::new(Structure::MessageSent {
            message,
            from: actor.clone(),
            to: request.by.clone(),
            kind: MessageKind::Handoff,
            about: Some(item),
        })
        .with("body", reason),
    ]
    .into_iter()
    .chain(ready)
    .collect())
}

/// A retire, a request to retire and its refusal each give a reason:
/// one with nothing but space in it is refused.
fn require_reason(reason: &Text) -> Result<(), Refusal> {
    if reason.as_str().trim().is_empty() {
        return Err(Refusal::RetireNeedsReason);
    }
    Ok(())
}

/// The items still in the work, other than those `named`, that depend
/// on `item`.
fn waiting_on_retired(state: &State, item: ItemId, named: &[ItemId]) -> Vec<ItemId> {
    state
        .items
        .values()
        .filter(|w| {
            !named.contains(&w.id)
                && !w.state.is_settled()
                && w.depends_on.iter().any(|d| state.current(*d) == item)
        })
        .map(|w| w.id)
        .collect()
}

fn tag(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    phase: Option<PhaseId>,
    actor: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    item_move(state, item, kind)?;
    if let Some(p) = phase
        && !state.takes_items(p)
    {
        return Err(Refusal::PhaseIsClosed(p));
    }
    let from = state.items[&item].phase;
    if from == phase {
        return Err(Refusal::AlreadyTagged { item, phase });
    }
    let open = state.open_phase().map(|p| p.id);
    if *actor != Actor::Person && open.is_some() && (from == open || phase == open) {
        return Err(Refusal::ScopeIsForThePerson(item));
    }
    Ok(vec![Effect::new(Structure::ItemScoped {
        item,
        phase,
        by: Some(actor.clone()),
    })])
}

fn depend(
    state: &State,
    kind: CommandKind,
    item: ItemId,
    on: &[ItemId],
    by: &Actor,
) -> Result<Vec<Effect>, Refusal> {
    item_move(state, item, kind)?;
    // Each item once, in the order given, without those it waits on
    // already.
    let held = &state.items[&item].depends_on;
    let added: Vec<ItemId> = on
        .iter()
        .copied()
        .unique()
        .filter(|d| !held.contains(d))
        .collect();
    if added.is_empty() {
        return Err(Refusal::AlreadyDependsOn(item));
    }
    for d in &added {
        require_dependency(state, *d)?;
        if state.waits_on(*d, item) {
            return Err(Refusal::WouldWaitOnItself { item, on: *d });
        }
    }
    Ok(vec![Effect::new(Structure::ItemDependencyAdded {
        item,
        depends_on: added,
        by: by.clone(),
    })])
}

fn message_send(
    state: &State,
    from: &Actor,
    to: &AgentName,
    kind: MessageKind,
    about: Option<ItemId>,
    body: &Text,
) -> Result<Vec<Effect>, Refusal> {
    if *from == Actor::Agent(to.clone()) {
        return Err(Refusal::MessageToSelf);
    }
    if let Some(item) = about
        && !state.items.contains_key(&item)
    {
        return Err(Refusal::UnknownItem(item));
    }
    Ok(vec![
        Effect::new(Structure::MessageSent {
            message: state.next_message_id(),
            from: from.clone(),
            to: to.clone(),
            kind,
            about,
        })
        .with("body", body),
    ])
}

/// Only the agent holding a claimed item may act on it as its author.
fn require_claimant(state: &State, item: ItemId, actor: &Actor) -> Result<(), Refusal> {
    if let Some(agent) = state.items[&item].state.claimant()
        && *actor != Actor::Agent(agent.clone())
    {
        return Err(Refusal::NotTheClaimant {
            item,
            holder: agent.clone(),
        });
    }
    Ok(())
}

/// Seal effects into events that follow `state`'s head, one salt each,
/// all stamped `at` (the shell's clock, milliseconds since the epoch).
/// `salt` is asked once for each event, given the event's `seq`.
pub fn seal(
    state: &State,
    effects: Vec<Effect>,
    at: u64,
    salt: impl Fn(u64) -> Salt,
) -> Vec<Event> {
    // Each event links to the one sealed before it, the first to the head.
    let sealed = |seq: u64, prev: Hash| {
        let e = effects.get(usize::try_from(seq - state.len - 1).ok()?)?;
        Some(Event::new(
            seq,
            prev,
            at,
            e.structure.clone(),
            e.text.clone(),
            salt(seq),
        ))
    };
    std::iter::successors(sealed(state.len + 1, state.head), |last| {
        sealed(last.seq + 1, last.hash)
    })
    .collect()
}

#[cfg(test)]
#[path = "tests/command.rs"]
mod tests;
