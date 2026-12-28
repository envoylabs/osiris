//! State: a fold over the event log.
//!
//! [`State::fold`] reads each event's structural part and nothing else.
//! The text part is not available to it by type, so replaying a log
//! with every text removed gives the same state as replaying it whole.
//!
//! Each event folded makes a new state; none is changed in place. The
//! state's maps, sets and list are persistent ([`Map`], [`Set`],
//! [`List`]): an insert gives back a new one that shares what it holds
//! with the one it came from, so a new state costs about what changed in
//! it. `cargo bench -p ris-core --bench fold` measures the fold.

use itertools::Itertools;
use serde::{Deserialize, Serialize};

use crate::event::Event;
use crate::ids::{Actor, DecisionId, Hash, ItemId, MessageId, PhaseId};
use crate::primitives::{
    Decision, DecisionState, FollowUp, Item, ItemState, Message, Phase, PhaseState,
};

mod fold;

use fold::{grouped, listed};

/// A map in the state, in key order. An insert or a removal gives back
/// a new map and leaves this one as it was. Its pointers are atomic, so
/// a state may be sent to and shared between threads, as before the
/// state was made of these.
pub type Map<K, V> = rpds::RedBlackTreeMapSync<K, V>;

/// A set in the state, in order; an insert or a removal gives back a
/// new set.
pub type Set<T> = rpds::RedBlackTreeSetSync<T>;

/// A list in the state, in the order added; a push gives back a new
/// list.
pub type List<T> = rpds::VectorSync<T>;

/// Everything the log says, as of its last event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Number of events folded; the next event's `seq` is `len + 1`.
    pub len: u64,
    /// The last event's hash; [`Hash::ZERO`] when empty.
    pub head: Hash,
    pub phases: Map<PhaseId, Phase>,
    pub items: Map<ItemId, Item>,
    pub decisions: Map<DecisionId, Decision>,
    pub messages: List<Message>,
    /// The last closed phase's report hash; [`Hash::ZERO`] before any.
    pub last_report: Hash,
    /// The links read backwards, kept by the fold.
    pub index: Index,
    /// Seats the person has paused.
    pub paused: Set<crate::ids::AgentName>,
    /// How far each paused seat goes before it stops, for a pause not at
    /// its next claim (`StopAt::is_claim`); a seat paused at its next
    /// claim is not in it.
    #[serde(default)]
    pub stops_at: Map<crate::ids::AgentName, crate::primitives::StopAt>,
    /// Seats the person brought up to finish what they hold (`SeatUp`
    /// with `finish`), whose run has not stopped since: each takes
    /// nothing new, and its run's stop pauses it.
    #[serde(default)]
    pub finishing: Set<crate::ids::AgentName>,
    /// Each item's latest hand-over (`ItemHandedOver`), as the event that
    /// recorded it, for as long as the claim it was made under stands: a
    /// release, or any move back to ready, clears it.
    #[serde(default)]
    pub handed_over: Map<ItemId, u64>,
    /// Items whose merge was refused after their latest hand-over: the
    /// seat is to change the commit and hand it over again, so no commit
    /// of the item stands to be read until it does. A hand-over, a merge
    /// or a move back to ready clears it.
    #[serde(default)]
    pub refused: Set<ItemId>,
    /// Items whose merge is in the line of merges: asked for and not
    /// ended (`Structure::line_move`). The line's order is read from the
    /// log by what makes the merges.
    #[serde(default)]
    pub merging: Set<ItemId>,
    pub actions: Map<crate::ids::ActionId, crate::primitives::Action>,
    /// Seats whose agent the runner started and has not seen stop, with
    /// the event that started it.
    pub running: Map<crate::ids::AgentName, u64>,
    /// Seats that hold back near their usage limit, as the log last
    /// recorded it, with the `HoldBegan` event of each one's hold; a
    /// `HoldEnded` removes it.
    #[serde(default)]
    pub holding_back: Map<crate::ids::AgentName, u64>,
    /// Setup faults each seat reported since its latest run started, as
    /// the events that recorded them, oldest first.
    #[serde(default)]
    pub faults: Map<crate::ids::AgentName, Vec<u64>>,
    /// Seats the person brought up (`SeatUp`) whose run has not started
    /// since, and that have not been paused, nor had a setup fault
    /// recorded, since: the seats the supervisor is to start.
    #[serde(default)]
    pub brought_up: Set<crate::ids::AgentName>,
    /// The risk judgements auditors recorded in each phase, as the
    /// events that recorded them, oldest first. The file each is about
    /// is in the event's text, which the fold does not read.
    #[serde(default)]
    pub risks: Map<crate::ids::PhaseId, Vec<u64>>,
    #[serde(default)]
    pub spot_picks: Map<PhaseId, Vec<u64>>,
    /// The person's leaps in each phase, as the events that drew them,
    /// oldest first. The places each drew are in the event's text.
    #[serde(default)]
    pub leaps: Map<PhaseId, Vec<u64>>,
    /// Each phase's latest review that still stands: the person's
    /// review, and the tip it was taken at. A merge of one of the
    /// phase's items after it moves the tip, and removes it.
    #[serde(default)]
    pub reviews: Map<crate::ids::PhaseId, Review>,
    /// The reviews of a kind auditors recorded in each phase, oldest
    /// first. A merge after one does not remove it: each kind is asked
    /// for once in a phase.
    #[serde(default)]
    pub kind_reviews: Map<crate::ids::PhaseId, Vec<KindReview>>,
    /// The kinds of review each phase was closed without, as the person
    /// skipped them at its close.
    #[serde(default)]
    pub skipped_reviews: Map<crate::ids::PhaseId, Vec<crate::primitives::ReviewKind>>,
    /// The kinds of review the configuration asked of each phase when it
    /// closed. A phase closed before ris recorded them has none here.
    #[serde(default)]
    pub asked_reviews: Map<crate::ids::PhaseId, Vec<crate::primitives::ReviewKind>>,
    /// Where each phase's work is on the main line, for a phase whose
    /// closing merge was made elsewhere and found there at its close.
    #[serde(default)]
    pub on_main: Map<crate::ids::PhaseId, OnMain>,
    /// When each closed phase's work reached the remote, where it is
    /// recorded.
    #[serde(default)]
    pub pushed: Map<crate::ids::PhaseId, Pushed>,
    /// The runs of the checks that run after merges, in each phase,
    /// oldest first.
    #[serde(default)]
    pub phase_checks: Map<crate::ids::PhaseId, Vec<PhaseCheck>>,
}

/// A run of a check that runs after merges, on a commit at the head of
/// a phase's work: the event that recorded it, the check, the commit,
/// whether it passed, its output as evidence, and the phase's merges
/// since the check's last run that passed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseCheck {
    pub at: u64,
    pub check: crate::ids::CheckId,
    pub commit: crate::ids::CommitHash,
    pub passed: bool,
    pub evidence: crate::ids::EvidenceId,
    pub since: Vec<ItemId>,
}

/// When a phase's closing commit reached the main line's
/// remote-tracking branch, in milliseconds since the Unix epoch, and
/// how that was learned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pushed {
    pub at: u64,
    pub source: crate::primitives::PushSource,
}

/// A phase's work on the main line: the commits there where it starts
/// and ends, the same commit when one carries all of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnMain {
    pub first: crate::ids::CommitHash,
    pub last: crate::ids::CommitHash,
}

/// The person reviewed a phase: the event that recorded it, and the
/// commit at the tip of the phase's work then, when it is in git.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub at: u64,
    pub tip: Option<crate::ids::CommitHash>,
}

/// An auditor's review of one kind over a phase's change set: the
/// event that recorded it, the seat, and the commit at the tip of the
/// phase's work then, when it is in git.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindReview {
    pub at: u64,
    pub kind: crate::primitives::ReviewKind,
    pub seat: crate::ids::AgentName,
    pub tip: Option<crate::ids::CommitHash>,
    /// The items the review added for what it found.
    pub raised: Vec<ItemId>,
    /// How many of the phase's items have merged since it was recorded.
    pub merged_since: u32,
}

/// The reverse index: links that events record in one direction, read
/// in the other. Derived, like the rest of the state, and rebuilt on
/// every fold; [`State::check_index`] compares it with a full scan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// For each item, the items that depend on it, in id order.
    pub dependents: Map<ItemId, Vec<ItemId>>,
    /// For each item, the decisions raised about it, in the order raised.
    pub decisions_about: Map<ItemId, Vec<DecisionId>>,
    /// For each item, the items it directly replaced, in id order.
    pub replaced: Map<ItemId, Vec<ItemId>>,
    /// For each item, the person actions that block or inform it, in
    /// the order raised.
    pub actions_about: Map<ItemId, Vec<crate::ids::ActionId>>,
    /// For each decision, the items that carry it out, in id order.
    #[serde(default)]
    pub carried_by: Map<DecisionId, Vec<ItemId>>,
    /// For each item, the items added to correct its merged work, in
    /// the order added.
    #[serde(default)]
    pub reworked_by: Map<ItemId, Vec<ItemId>>,
}

/// The index disagrees with a scan of the items and decisions: a bug in
/// the fold, never a fact about the log.
#[derive(Clone, Debug, PartialEq, Eq, derive_more::Display)]
#[display("the reverse index disagrees with a scan of the state; this is a bug in ris")]
pub struct IndexMismatch {
    pub kept: Index,
    pub scanned: Index,
}

impl std::error::Error for IndexMismatch {}

/// A structural reference that the log should have made impossible.
#[derive(Clone, Debug, PartialEq, Eq, derive_more::Display)]
pub enum FoldError {
    #[display("event {seq} refers to unknown {item}")]
    UnknownItem { seq: u64, item: ItemId },
    #[display("event {seq} refers to unknown {decision}")]
    UnknownDecision { seq: u64, decision: DecisionId },
    #[display("event {seq} refers to unknown {phase}")]
    UnknownPhase { seq: u64, phase: PhaseId },
    #[display("event {seq} refers to unknown {action}")]
    UnknownAction {
        seq: u64,
        action: crate::ids::ActionId,
    },
}

impl std::error::Error for FoldError {}

impl State {
    /// The state after every event in `log`, from empty.
    pub fn fold(log: &[Event]) -> Result<Self, FoldError> {
        let state = Self::default().after(log)?;
        debug_assert_eq!(state.check_index(), Ok(()));
        Ok(state)
    }

    /// This state with each of `events` folded after it, in order: the
    /// state a command leaves, from the state it was applied to and the
    /// events it sealed.
    pub fn after(self, events: &[Event]) -> Result<Self, FoldError> {
        events.iter().try_fold(self, Self::after_event)
    }

    /// The latest review of `kind` recorded for `phase`, if one was.
    pub fn kind_review(
        &self,
        phase: crate::ids::PhaseId,
        kind: crate::primitives::ReviewKind,
    ) -> Option<&KindReview> {
        self.kind_reviews
            .get(&phase)?
            .iter()
            .rev()
            .find(|r| r.kind == kind)
    }

    /// The kinds of review `phase` has none recorded for, in order.
    pub fn reviews_missing(
        &self,
        phase: crate::ids::PhaseId,
    ) -> Vec<crate::primitives::ReviewKind> {
        crate::primitives::ReviewKind::ALL
            .into_iter()
            .filter(|k| self.kind_review(phase, *k).is_none())
            .collect()
    }

    /// Whether the event `draw` drew a leap of `phase`.
    pub fn is_leap(&self, phase: crate::ids::PhaseId, draw: u64) -> bool {
        self.leaps.get(&phase).is_some_and(|v| v.contains(&draw))
    }

    /// The phase that is open, if one is.
    pub fn open_phase(&self) -> Option<&Phase> {
        self.phases
            .values()
            .find(|p| matches!(p.state, PhaseState::Open))
    }

    /// The current phase for an operation that needs one.
    pub fn require_open_phase(&self) -> Result<&Phase, crate::Refusal> {
        self.open_phase().ok_or(crate::Refusal::NoOpenPhase)
    }

    /// Whether an item may be tagged for `phase`: the open phase, or a
    /// later one, which is any that has not been opened yet. A closed
    /// phase takes no more items.
    pub fn takes_items(&self, phase: PhaseId) -> bool {
        self.open_phase().is_some_and(|p| p.id == phase) || phase.0 as usize > self.phases.size()
    }

    /// The items tagged for `phase` that are neither superseded nor
    /// retired, in id order.
    pub fn tagged(&self, phase: PhaseId) -> impl Iterator<Item = &Item> {
        self.items
            .values()
            .filter(move |i| i.phase == Some(phase) && !i.state.is_withdrawn())
    }

    /// Items an agent may claim now: ready, with every dependency merged.
    pub fn ready(&self) -> impl Iterator<Item = &Item> {
        self.items.values().filter(|i| {
            matches!(i.state, ItemState::Ready) && self.unlanded_dependencies(i).is_empty()
        })
    }

    /// The ids of the items `seat` has in hand (`in_hand`), in id
    /// order. These are the items a run's token split counts as being
    /// worked between a claim and a merge or release.
    pub fn held_by(&self, seat: &crate::ids::AgentName) -> Vec<ItemId> {
        self.in_hand(seat).map(|i| i.id).collect()
    }

    /// Whether `seat` may take no new work (a claim, a follow-up): it is
    /// paused, or brought up only to finish what it holds.
    pub fn takes_nothing_new(&self, seat: &crate::ids::AgentName) -> bool {
        self.paused.contains(seat) || self.finishing.contains(seat)
    }

    /// How far `seat` goes before it stops, where the person has paused
    /// it; `None` where it is not paused.
    pub fn stop_at(&self, seat: &crate::ids::AgentName) -> Option<crate::primitives::StopAt> {
        self.paused
            .contains(seat)
            .then(|| self.stops_at.get(seat).copied().unwrap_or_default())
    }

    /// The items `seat` has in hand, in id order: those it has claimed,
    /// and those of the open phase it finished (done) that have not
    /// merged. Either is the seat's to carry to its merge before it
    /// claims another. A done item of a phase that has closed is not:
    /// no merge is left to carry it to, since a merge lands on the open
    /// phase's branch.
    pub fn in_hand<'a>(
        &'a self,
        seat: &'a crate::ids::AgentName,
    ) -> impl Iterator<Item = &'a Item> {
        let open = self.open_phase().map(|p| p.id);
        self.items.values().filter(move |i| match &i.state {
            ItemState::Claimed { agent } => agent == seat,
            ItemState::Done { .. } => {
                i.author.as_ref() == Some(seat) && open.is_some() && i.phase == open
            }
            _ => false,
        })
    }

    /// Whether a commit of `item` stands to be read: it has merged, or it
    /// is done and its seat handed it over at a commit (`ris done`) whose
    /// merge has not been refused since. A done item with no hand-over
    /// recorded, or whose merge was refused, has its change only in its
    /// seat's worktree until the seat hands it over again.
    pub fn commit_stands(&self, item: &Item) -> bool {
        match item.state {
            ItemState::Merged { .. } => true,
            ItemState::Done { .. } => {
                self.handed_over.contains_key(&item.id) && !self.refused.contains(&item.id)
            }
            _ => false,
        }
    }

    /// The items `seat` has in hand ([`Self::in_hand`]) of which no
    /// commit stands to be read ([`Self::commit_stands`]), in id order.
    /// So an item it has claimed, and one it finished whose merge was
    /// refused, which it is to put right and hand over again: the change
    /// of either is only in the seat's worktree. An item handed over
    /// with no merge refused since is not among them, since its commit
    /// stands. These are not all the items that wait for the seat: one
    /// handed over whose merge left the line of merges keeps its commit
    /// and waits for the seat to hand it over again, which the log holds
    /// and the state does not.
    pub fn to_finish<'a>(
        &'a self,
        seat: &'a crate::ids::AgentName,
    ) -> impl Iterator<Item = &'a Item> {
        self.in_hand(seat).filter(|i| !self.commit_stands(i))
    }

    /// Whether `item` is in `seat`'s review queue: it awaits the seat's
    /// review ([`Item::awaits_review_by`]) and its commit stands to be
    /// read ([`Self::commit_stands`]).
    pub fn awaits_review_by(&self, item: &Item, seat: &crate::ids::AgentName) -> bool {
        item.awaits_review_by(seat) && self.commit_stands(item)
    }

    /// Whether `item` would be in `seat`'s review queue but for its
    /// commit, which does not stand yet: the seat that holds it is to
    /// hand it over.
    pub fn awaits_commit_for(&self, item: &Item, seat: &crate::ids::AgentName) -> bool {
        item.awaits_review_by(seat) && !self.commit_stands(item)
    }

    /// Dependencies of `item` that have not merged. A superseded
    /// dependency stands for its replacement.
    pub fn unlanded_dependencies(&self, item: &Item) -> Vec<ItemId> {
        item.depends_on
            .iter()
            .map(|d| self.current(*d))
            .filter(|d| {
                !matches!(
                    self.items.get(d).map(|i| &i.state),
                    Some(ItemState::Merged { .. })
                )
            })
            .collect()
    }

    /// Whether superseding `item` by `by` would make `by` wait on
    /// itself: its dependencies, followed through replacements with
    /// `item` standing for `by`, reach `by` again. Every cycle a
    /// supersede forms passes through `by`.
    pub fn would_wait_on_itself(&self, item: ItemId, by: ItemId) -> bool {
        let after = |d: ItemId| {
            let c = self.current(d);
            if c == item { by } else { c }
        };
        self.waited_on(by, after).contains(&by)
    }

    /// Whether `item` waits on `on`: the item that stands for it is
    /// `on`, or its dependencies, followed through replacements, reach
    /// `on`. Where it does, a dependency of `on` on `item` would make
    /// `on` wait on itself.
    pub fn waits_on(&self, item: ItemId, on: ItemId) -> bool {
        let item = self.current(item);
        item == on || self.waited_on(item, |d| self.current(d)).contains(&on)
    }

    /// Every item `from` waits on, directly or through other items,
    /// where `after` gives the item that stands for a dependency.
    fn waited_on(
        &self,
        from: ItemId,
        after: impl Fn(ItemId) -> ItemId,
    ) -> std::collections::BTreeSet<ItemId> {
        // The items reached, a step of dependencies at a time, each step
        // holding those not reached before it.
        std::iter::successors(
            Some((vec![from], std::collections::BTreeSet::new())),
            |(step, seen)| {
                let next: std::collections::BTreeSet<ItemId> = step
                    .iter()
                    .filter_map(|i| self.items.get(i))
                    .flat_map(|it| it.depends_on.iter().map(|d| after(*d)))
                    .filter(|d| !seen.contains(d))
                    .collect();
                (!next.is_empty()).then(|| {
                    let seen = seen.union(&next).copied().collect();
                    (next.into_iter().collect(), seen)
                })
            },
        )
        .last()
        .map(|(_, seen)| seen)
        .unwrap_or_default()
    }

    /// The item that stands for `item` now: itself, or the end of its
    /// chain of replacements. The chain cannot loop: an item is only
    /// superseded by one that is not itself superseded.
    pub fn current(&self, item: ItemId) -> ItemId {
        std::iter::successors(Some(item), |i| match self.items.get(i).map(|i| &i.state) {
            Some(ItemState::Superseded { by }) => Some(*by),
            _ => None,
        })
        .last()
        .unwrap_or(item)
    }

    /// The index as a scan of the items and decisions gives it.
    pub fn scan_index(&self) -> Index {
        let items = || self.items.values();
        Index {
            dependents: grouped(items().flat_map(|i| i.depends_on.iter().map(|d| (*d, i.id)))),
            decisions_about: grouped(
                self.decisions
                    .values()
                    .filter_map(|d| d.about.map(|a| (a, d.id))),
            ),
            replaced: grouped(items().filter_map(|i| match i.state {
                ItemState::Superseded { by } => Some((by, i.id)),
                _ => None,
            })),
            actions_about: grouped(
                self.actions
                    .values()
                    .flat_map(|a| a.blocks.iter().chain(&a.informs).map(|i| (*i, a.id))),
            ),
            carried_by: grouped(items().flat_map(|i| i.carries.iter().map(|d| (*d, i.id)))),
            reworked_by: grouped(items().filter_map(|i| i.reworks.map(|r| (r, i.id)))),
        }
    }

    /// Whether the kept index matches a scan.
    pub fn check_index(&self) -> Result<(), Box<IndexMismatch>> {
        let scanned = self.scan_index();
        if scanned == self.index {
            Ok(())
        } else {
            Err(Box::new(IndexMismatch {
                kept: self.index.clone(),
                scanned,
            }))
        }
    }

    /// Items that depend on `item`, in id order.
    pub fn dependents(&self, item: ItemId) -> &[ItemId] {
        listed(&self.index.dependents, &item)
    }

    /// Decisions raised about `item`, in the order raised.
    pub fn decisions_about(&self, item: ItemId) -> &[DecisionId] {
        listed(&self.index.decisions_about, &item)
    }

    /// `item` and every item it stands for: those it replaced, and
    /// those they replaced, in no particular order.
    pub fn lineage(&self, item: ItemId) -> Vec<ItemId> {
        std::iter::successors(Some(vec![item]), |step| {
            let next: Vec<ItemId> = step
                .iter()
                .filter_map(|i| self.index.replaced.get(i))
                .flatten()
                .copied()
                .collect();
            (!next.is_empty()).then_some(next)
        })
        .flatten()
        .collect()
    }

    /// Open decisions, in the order raised.
    pub fn open_decisions(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .values()
            .filter(|d| matches!(d.state, DecisionState::Open))
    }

    /// The person's queue ([`Decision::is_queued`]): the open
    /// substantive decisions, in the order raised.
    pub fn queued_decisions(&self) -> impl Iterator<Item = &Decision> {
        self.decisions.values().filter(|d| d.is_queued())
    }

    /// The open requests to retire an item, for the person to answer,
    /// each with its item, in item id order.
    pub fn retire_requests(
        &self,
    ) -> impl Iterator<Item = (&crate::primitives::Item, &crate::primitives::RetireRequest)> {
        self.items
            .values()
            .filter_map(|i| i.retire_request.as_ref().map(|r| (i, r)))
    }

    /// Decisions that wait on someone, open or sent back to be written
    /// again ([`DecisionState::is_pending`]), in the order raised.
    pub fn pending_decisions(&self) -> impl Iterator<Item = &Decision> {
        self.decisions.values().filter(|d| d.state.is_pending())
    }

    /// Decisions the person sent back to `by`, their raiser, that are
    /// not yet written again, in the order raised.
    pub fn sent_back_to<'a>(&'a self, by: &'a Actor) -> impl Iterator<Item = &'a Decision> {
        self.decisions
            .values()
            .filter(move |d| matches!(d.state, DecisionState::SentBack { .. }) && d.by == *by)
    }

    /// Items added to correct `item`'s merged work, in the order added.
    pub fn reworked_by(&self, item: ItemId) -> &[ItemId] {
        listed(&self.index.reworked_by, &item)
    }

    /// Items that carry out `decision`, in id order.
    pub fn carried_by(&self, decision: DecisionId) -> &[ItemId] {
        listed(&self.index.carried_by, &decision)
    }

    /// The follow-up queue: taken decisions with nothing recorded as
    /// following from them, whether or not someone holds the follow-up,
    /// oldest taken first.
    pub fn follow_ups(&self) -> Vec<&Decision> {
        self.decisions
            .values()
            .filter(|d| matches!(d.follow_up, FollowUp::Queued | FollowUp::Held { .. }))
            .sorted_by_key(|d| match d.state {
                DecisionState::Taken { at, .. } => at,
                _ => d.at,
            })
            .collect()
    }

    pub fn next_phase_id(&self) -> PhaseId {
        PhaseId(next_number(self.phases.size()))
    }

    pub fn next_item_id(&self) -> ItemId {
        ItemId(next_number(self.items.size()))
    }

    pub fn next_decision_id(&self) -> DecisionId {
        DecisionId(next_number(self.decisions.size()))
    }

    pub fn next_action_id(&self) -> crate::ids::ActionId {
        crate::ids::ActionId(next_number(self.actions.size()))
    }

    /// Person actions that block or inform `item`, in the order raised.
    pub fn actions_about(&self, item: ItemId) -> &[crate::ids::ActionId] {
        listed(&self.index.actions_about, &item)
    }

    pub fn next_message_id(&self) -> MessageId {
        MessageId(next_number(self.messages.len()))
    }
}

/// IDs in each series start at one and are never reused.
fn next_number(count: usize) -> u32 {
    count as u32 + 1
}
