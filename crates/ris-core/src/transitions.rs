//! The transition table: for each primitive, which command may leave
//! each of its states, and where it goes.
//!
//! This is data, and it is the specification. The core's `apply` is
//! tested against it: every (state, command) pair here has exactly one
//! outcome, and `apply` must produce it. A pair not in the table is a
//! refusal. Adding a state variant without extending the table fails
//! the completeness test in this module.

use serde::{Deserialize, Serialize};

/// The commands of the first slice, by kind.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommandKind {
    PhaseOpen,
    PhaseClose,
    /// The person recording that they reviewed the open phase.
    PhaseReview,
    ItemAdd,
    Claim,
    /// Raising a mechanical decision: logged, the item carries on.
    RaiseMechanical,
    /// Raising a substantive decision: queued, the item is set aside.
    RaiseSubstantive,
    Decide,
    /// Recording that a check began to run against an item.
    CheckStarted,
    /// Recording a check's run against an item.
    CheckRan,
    /// Recording a run of a check that runs after merges, on the head of
    /// the open phase's work.
    PhaseCheckRan,
    MergeRefused,
    /// Recording that a merge vetted and checked an item's commit.
    MergeChecked,
    /// Recording that a merge is about to rebase an item's commit.
    MergeRebasing,
    /// Recording that a done item's merge was asked for: its place in
    /// the line of merges.
    MergeAsked,
    /// Recording that a merge asked for left the line, neither made nor
    /// refused for a recorded reason.
    MergeLeft,
    /// Recording a supervisor taking the lock for its first round.
    SupervisorStarted,
    /// Recording the reason a supervisor exited.
    SupervisorEnded,
    /// Recording that a worker began an item's checks or its merge.
    WorkBegin,
    /// Recording when a closed phase's work reached the remote.
    PhasePushed,
    Done,
    Merge,
    /// The holder handing a claimed or done item over, for ris to run
    /// its checks and then its merge with no agent running.
    HandOver,
    MessageSend,
    /// Returning a claimed item to ready: by its holder, or the person.
    Release,
    /// An auditor recording that it has reviewed an item.
    Audit,
    /// Attaching the full case for an open decision: pros and cons per
    /// option and why the recommendation holds.
    Explain,
    /// The person sending an open decision back to its raiser as
    /// unclear.
    SendBack,
    /// The raiser writing a decision sent back to it again: its
    /// question, its options and its case.
    Rewrite,
    /// An auditor recording its reading of an open decision against the
    /// points of the standard that only a reader checks.
    ReadDecision,
    /// Recording that a substantive decision was refused as a seat
    /// raised it, for how it was written.
    RaiseRefused,
    /// Recording that a seat's brief, at its claim, said merged work had
    /// changed code the item cites.
    CitedChangeShow,
    /// The person replacing an item that has not been started with
    /// another.
    Supersede,
    /// The person taking an item that will not be built out of the
    /// work, with a reason and no replacement.
    Retire,
    /// A seat asking the person to retire an item it found nothing left
    /// to build in; it sets the item aside.
    RetireRequest,
    /// The person refusing a seat's request to retire an item, which
    /// returns it to ready when nothing else holds it.
    RetireRefuse,
    /// The person bringing an item that has not been started from the
    /// backlog into the open phase.
    BringIn,
    /// Tagging an item that has not been started for the open phase, a
    /// later phase, or none.
    Tag,
    /// Recording that an item nobody has finished waits on further
    /// items.
    Depend,
    /// The person pausing seats, or resuming them.
    Pause,
    Resume,
    /// The person bringing seats up, for the supervisor to start.
    Up,
    /// The runner recording that a seat's agent started or stopped.
    RunStart,
    RunStop,
    /// A seat reporting a fault in its setup.
    SetupFault,
    /// Recording what became of the work a seat left unfinished when its
    /// run ended on a usage limit: a checkpoint, or why none was made.
    Checkpoint,
    /// The holder of an item recording that it put the work of the
    /// item's checkpoint in its worktree.
    CheckpointTake,
    /// Returning to ready, for another seat, an item claimed by a seat
    /// whose run ended on a usage limit too far off to wait for.
    PassOn,
    /// The person recording that a command of theirs changed the
    /// harness's configuration.
    ConfigChange,
    /// An auditor judging how closely a file's change should be read.
    JudgeRisk,
    SpotPick,
    SpotFinding,
    /// The person drawing places in the code to read.
    LeapDraw,
    /// The person saying what is wrong at a place a leap drew.
    LeapAnswer,
    /// The person saying nothing is wrong at a place a leap drew.
    LeapNothingWrong,
    /// An auditor recording a review of one kind over the phase.
    RecordReview,
    /// The person's close recording the kinds of review it goes without.
    SkipReviews,
    /// The person's close recording the kinds of review the
    /// configuration asked of the phase.
    AskReviews,
    /// Raising a person action; it sets aside the items it blocks.
    RaiseAction,
    /// The person recording an action done; items blocked only on it
    /// return to ready.
    ActionDone,
    /// The person giving an open action a check that closes it.
    SetActionCheck,
    /// Taking a queued decision's follow-up, so no one else takes it.
    FollowUpTake,
    /// Giving a held follow-up back to the queue.
    FollowUpReturn,
    /// Recording what follows from a taken decision: the items that
    /// carry it out, or that nothing is to be queued.
    FollowUpRecord,
}

impl CommandKind {
    /// Every kind, for completeness tests.
    pub const ALL: &[CommandKind] = &[
        Self::PhaseOpen,
        Self::PhaseClose,
        Self::PhaseReview,
        Self::ItemAdd,
        Self::Claim,
        Self::RaiseMechanical,
        Self::RaiseSubstantive,
        Self::Decide,
        Self::CheckStarted,
        Self::CheckRan,
        Self::PhaseCheckRan,
        Self::MergeRefused,
        Self::MergeChecked,
        Self::MergeRebasing,
        Self::MergeAsked,
        Self::MergeLeft,
        Self::SupervisorStarted,
        Self::SupervisorEnded,
        Self::WorkBegin,
        Self::PhasePushed,
        Self::Done,
        Self::Merge,
        Self::HandOver,
        Self::MessageSend,
        Self::Release,
        Self::Audit,
        Self::Explain,
        Self::SendBack,
        Self::Rewrite,
        Self::ReadDecision,
        Self::RaiseRefused,
        Self::CitedChangeShow,
        Self::Supersede,
        Self::Retire,
        Self::RetireRequest,
        Self::RetireRefuse,
        Self::BringIn,
        Self::Tag,
        Self::Depend,
        Self::Pause,
        Self::Resume,
        Self::Up,
        Self::RaiseAction,
        Self::ActionDone,
        Self::SetActionCheck,
        Self::RunStart,
        Self::RunStop,
        Self::SetupFault,
        Self::Checkpoint,
        Self::CheckpointTake,
        Self::PassOn,
        Self::ConfigChange,
        Self::JudgeRisk,
        Self::SpotPick,
        Self::SpotFinding,
        Self::LeapDraw,
        Self::LeapAnswer,
        Self::LeapNothingWrong,
        Self::RecordReview,
        Self::SkipReviews,
        Self::AskReviews,
        Self::FollowUpTake,
        Self::FollowUpReturn,
        Self::FollowUpRecord,
    ];
}

/// The shape of an item's state, without its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemStateKind {
    Ready,
    Claimed,
    Blocked,
    Done,
    Merged,
    Superseded,
    Retired,
}

impl ItemStateKind {
    pub const ALL: &[ItemStateKind] = &[
        Self::Ready,
        Self::Claimed,
        Self::Blocked,
        Self::Done,
        Self::Merged,
        Self::Superseded,
        Self::Retired,
    ];
}

/// The shape of a phase's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhaseStateKind {
    Open,
    Closed,
}

impl PhaseStateKind {
    pub const ALL: &[PhaseStateKind] = &[Self::Open, Self::Closed];
}

/// The shape of a decision's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecisionStateKind {
    Open,
    SentBack,
    Taken,
    Superseded,
}

impl DecisionStateKind {
    pub const ALL: &[DecisionStateKind] =
        &[Self::Open, Self::SentBack, Self::Taken, Self::Superseded];
}

/// What a command does to a state. Commands not listed for a state are
/// refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move<K> {
    /// The state changes to this kind.
    To(K),
    /// The command applies and is logged; the state does not change.
    Stay,
}

/// Commands that act on an item, from each item state.
pub const ITEM: &[(ItemStateKind, CommandKind, Move<ItemStateKind>)] = {
    use CommandKind as C;
    use ItemStateKind as S;
    &[
        (S::Ready, C::Claim, Move::To(S::Claimed)),
        (S::Claimed, C::RaiseMechanical, Move::Stay),
        (S::Claimed, C::RaiseSubstantive, Move::To(S::Blocked)),
        (S::Claimed, C::CheckStarted, Move::Stay),
        (S::Claimed, C::CheckRan, Move::Stay),
        (S::Claimed, C::Done, Move::To(S::Done)),
        // An item is handed over claimed, for its checks to run; or done,
        // again, after its merge was refused and its commit changed.
        (S::Claimed, C::HandOver, Move::Stay),
        (S::Done, C::HandOver, Move::Stay),
        // Until leases arrive with the daemon, a stuck claim is released
        // by hand.
        (S::Claimed, C::Release, Move::To(S::Ready)),
        // A claim whose seat stopped on a usage limit too far off to
        // wait for is passed on by ris, for another seat to take.
        (S::Claimed, C::PassOn, Move::To(S::Ready)),
        // The seat that holds an item takes the work of its checkpoint
        // into its worktree, and the log records that it did.
        (S::Claimed, C::CheckpointTake, Move::Stay),
        // The last blocker clearing returns the item to Ready; while
        // blockers remain, the decision is logged and the item stays.
        (S::Blocked, C::Decide, Move::To(S::Ready)),
        // Checks may run again on a done item (the merge runs them
        // all); its state does not change.
        (S::Done, C::CheckStarted, Move::Stay),
        (S::Done, C::CheckRan, Move::Stay),
        // A merge records the commit it vetted and checked before it
        // puts it on the branch; the item is merged by the record of
        // the merge, after.
        (S::Done, C::MergeChecked, Move::Stay),
        // A merge records the rebase it is about to start, so one it
        // leaves unfinished is told from the seat's own.
        (S::Done, C::MergeRebasing, Move::Stay),
        // A merge is asked for before it is made, and waits its turn in
        // the line; asking changes nothing of the item.
        (S::Done, C::MergeAsked, Move::Stay),
        (S::Done, C::Merge, Move::To(S::Merged)),
        // Audit never holds anything up: it is recorded against a done
        // or merged item, and findings are fixed forward.
        (S::Done, C::Audit, Move::Stay),
        (S::Merged, C::Audit, Move::Stay),
        // Merged: nothing. Changed only by a further item.
        // An item nobody has started may be replaced; one in progress
        // is released first, and one done or merged stands.
        (S::Ready, C::Supersede, Move::To(S::Superseded)),
        (S::Blocked, C::Supersede, Move::To(S::Superseded)),
        // An item that will not be built is retired: any that has not
        // merged, including one done and never merged, and one a seat
        // holds, whose claim ends with it. One whose merge is in the
        // line is refused until the merge ends (`retire` in the core).
        (S::Ready, C::Retire, Move::To(S::Retired)),
        (S::Blocked, C::Retire, Move::To(S::Retired)),
        (S::Claimed, C::Retire, Move::To(S::Retired)),
        (S::Done, C::Retire, Move::To(S::Retired)),
        // A seat that finds nothing left to build asks for a retirement:
        // of an item nobody holds, or one it holds itself, which it
        // gives up as a substantive decision is raised; one more blocker
        // on a blocked item leaves it blocked. A done or merged item is
        // past it. Refused, the request returns the item to Ready when
        // nothing else blocks it.
        (S::Ready, C::RetireRequest, Move::To(S::Blocked)),
        (S::Claimed, C::RetireRequest, Move::To(S::Blocked)),
        (S::Blocked, C::RetireRequest, Move::Stay),
        (S::Blocked, C::RetireRefuse, Move::To(S::Ready)),
        // Likewise an item nobody has started may be brought into the
        // open phase; its state does not change, only its phase.
        (S::Ready, C::BringIn, Move::Stay),
        (S::Blocked, C::BringIn, Move::Stay),
        // And tagged for another phase, or for none.
        (S::Ready, C::Tag, Move::Stay),
        (S::Blocked, C::Tag, Move::Stay),
        // An item nobody has finished may be found to wait on another.
        // A dependency holds back a claim, so it is recorded for an
        // item still to be claimed, or claimed and about to be
        // released; a done item is past its claim.
        (S::Ready, C::Depend, Move::Stay),
        (S::Claimed, C::Depend, Move::Stay),
        (S::Blocked, C::Depend, Move::Stay),
        // A person action that blocks an item sets it aside, claimed or
        // not, as a substantive decision does; one more blocker on a
        // blocked item leaves it blocked. Done, it returns the item to
        // Ready when nothing else blocks it.
        (S::Ready, C::RaiseAction, Move::To(S::Blocked)),
        (S::Claimed, C::RaiseAction, Move::To(S::Blocked)),
        (S::Blocked, C::RaiseAction, Move::Stay),
        (S::Blocked, C::ActionDone, Move::To(S::Ready)),
        // Superseded and Retired: nothing. Final.
    ]
};

/// Commands that act on a phase, from each phase state. `PhaseOpen` is
/// refused while a phase is open: one at a time.
pub const PHASE: &[(PhaseStateKind, CommandKind, Move<PhaseStateKind>)] = {
    use CommandKind as C;
    use PhaseStateKind as S;
    &[
        (S::Open, C::ItemAdd, Move::Stay),
        // An item is added whether or not a phase is open: with none
        // open it has no phase, or is tagged for a later one.
        (S::Closed, C::ItemAdd, Move::Stay),
        (S::Open, C::PhaseClose, Move::To(S::Closed)),
        // A review is recorded, and recorded again; the phase stays open.
        (S::Open, C::PhaseReview, Move::Stay),
        (S::Closed, C::PhaseOpen, Move::To(S::Open)),
    ]
};

/// Commands that act on a decision, from each decision state.
pub const DECISION: &[(DecisionStateKind, CommandKind, Move<DecisionStateKind>)] = {
    use CommandKind as C;
    use DecisionStateKind as S;
    &[
        (S::Open, C::Decide, Move::To(S::Taken)),
        // An open decision can be explained, and explained again: the
        // latest explanation is the one shown.
        (S::Open, C::Explain, Move::Stay),
        // The person may send an open decision back as unclear; it is
        // out of their queue, and not taken, until its raiser writes it
        // again, which puts it back in the queue.
        (S::Open, C::SendBack, Move::To(S::SentBack)),
        (S::SentBack, C::Rewrite, Move::To(S::Open)),
        // An auditor reads a decision while it is in the person's queue,
        // and again when its case is replaced; reading changes nothing
        // of it.
        (S::Open, C::ReadDecision, Move::Stay),
        // Taken and Superseded: nothing. A new decision supersedes.
    ]
};

/// The shape of a person action's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionStateKind {
    Open,
    Done,
}

impl ActionStateKind {
    pub const ALL: &[ActionStateKind] = &[Self::Open, Self::Done];
}

/// Commands that act on a person action, from each state.
pub const ACTION: &[(ActionStateKind, CommandKind, Move<ActionStateKind>)] = {
    use ActionStateKind as S;
    use CommandKind as C;
    // Done: nothing. Final.
    &[
        (S::Open, C::ActionDone, Move::To(S::Done)),
        (S::Open, C::SetActionCheck, Move::Stay),
    ]
};

/// The shape of a taken substantive decision's follow-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FollowUpStateKind {
    /// Nothing recorded: taken before follow-ups were recorded.
    Unrecorded,
    Queued,
    Held,
    Done,
}

impl FollowUpStateKind {
    pub const ALL: &[FollowUpStateKind] = &[Self::Unrecorded, Self::Queued, Self::Held, Self::Done];
}

/// Commands that act on a taken substantive decision's follow-up, from
/// each state. Who may act on a held one is checked beside the table:
/// its holder, or the person.
pub const FOLLOW_UP: &[(FollowUpStateKind, CommandKind, Move<FollowUpStateKind>)] = {
    use CommandKind as C;
    use FollowUpStateKind as S;
    &[
        (S::Queued, C::FollowUpTake, Move::To(S::Held)),
        (S::Queued, C::FollowUpRecord, Move::To(S::Done)),
        (S::Held, C::FollowUpReturn, Move::To(S::Queued)),
        (S::Held, C::FollowUpRecord, Move::To(S::Done)),
        // A decision taken before follow-ups were recorded counts as
        // followed up, and is never queued; what followed from it may
        // still be recorded.
        (S::Unrecorded, C::FollowUpRecord, Move::To(S::Done)),
        // Done: nothing. A further item cites the decision when added.
    ]
};

/// Look up a move. `None` is a refusal.
pub fn lookup<K: Copy + PartialEq>(
    table: &[(K, CommandKind, Move<K>)],
    state: K,
    command: CommandKind,
) -> Option<Move<K>> {
    table
        .iter()
        .find(|(s, c, _)| *s == state && *c == command)
        .map(|(_, _, m)| *m)
}

#[cfg(test)]
#[path = "tests/transitions.rs"]
mod tests;
