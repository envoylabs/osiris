//! State: a fold over the event log.
//!
//! [`State::fold`] reads each event's structural part and nothing else.
//! The text part is not available to it by type, so replaying a log
//! with every text removed gives the same state as replaying it whole.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::event::{Event, Structure};
use crate::ids::{Actor, DecisionId, Hash, ItemId, MessageId, PhaseId};
use crate::primitives::{
    Blocker, CheckRun, Decision, DecisionState, FollowUp, Item, ItemState, Message, Phase,
    PhaseState,
};

/// Everything the log says, as of its last event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Number of events folded; the next event's `seq` is `len + 1`.
    pub len: u64,
    /// The last event's hash; [`Hash::ZERO`] when empty.
    pub head: Hash,
    pub phases: BTreeMap<PhaseId, Phase>,
    pub items: BTreeMap<ItemId, Item>,
    pub decisions: BTreeMap<DecisionId, Decision>,
    pub messages: Vec<Message>,
    /// The last closed phase's report hash; [`Hash::ZERO`] before any.
    pub last_report: Hash,
    /// The links read backwards, kept by the fold.
    pub index: Index,
    /// Seats the person has paused.
    pub paused: std::collections::BTreeSet<crate::ids::AgentName>,
    /// How far each paused seat goes before it stops, for a pause not at
    /// its next claim (`StopAt::is_claim`); a seat paused at its next
    /// claim is not in it.
    #[serde(default)]
    pub stops_at: BTreeMap<crate::ids::AgentName, crate::primitives::StopAt>,
    /// Seats the person brought up to finish what they hold (`SeatUp`
    /// with `finish`), whose run has not stopped since: each takes
    /// nothing new, and its run's stop pauses it.
    #[serde(default)]
    pub finishing: std::collections::BTreeSet<crate::ids::AgentName>,
    /// Each item's latest hand-over (`ItemHandedOver`), as the event that
    /// recorded it, for as long as the claim it was made under stands: a
    /// release, or any move back to ready, clears it.
    #[serde(default)]
    pub handed_over: BTreeMap<ItemId, u64>,
    /// Items whose merge was refused after their latest hand-over: the
    /// seat is to change the commit and hand it over again, so no commit
    /// of the item stands to be read until it does. A hand-over, a merge
    /// or a move back to ready clears it.
    #[serde(default)]
    pub refused: std::collections::BTreeSet<ItemId>,
    pub actions: BTreeMap<crate::ids::ActionId, crate::primitives::Action>,
    /// Seats whose agent the runner started and has not seen stop, with
    /// the event that started it.
    pub running: BTreeMap<crate::ids::AgentName, u64>,
    /// Setup faults each seat reported since its latest run started, as
    /// the events that recorded them, oldest first.
    #[serde(default)]
    pub faults: BTreeMap<crate::ids::AgentName, Vec<u64>>,
    /// Seats the person brought up (`SeatUp`) whose run has not started
    /// since, and that have not been paused, nor had a setup fault
    /// recorded, since: the seats the supervisor is to start.
    #[serde(default)]
    pub brought_up: std::collections::BTreeSet<crate::ids::AgentName>,
    /// The risk judgements auditors recorded in each phase, as the
    /// events that recorded them, oldest first. The file each is about
    /// is in the event's text, which the fold does not read.
    #[serde(default)]
    pub risks: BTreeMap<crate::ids::PhaseId, Vec<u64>>,
    #[serde(default)]
    pub spot_picks: BTreeMap<PhaseId, Vec<u64>>,
    /// Each phase's latest review that still stands: the person's
    /// review, and the tip it was taken at. A merge of one of the
    /// phase's items after it moves the tip, and removes it.
    #[serde(default)]
    pub reviews: BTreeMap<crate::ids::PhaseId, Review>,
    /// The reviews of a kind auditors recorded in each phase, oldest
    /// first. A merge after one does not remove it: each kind is asked
    /// for once in a phase.
    #[serde(default)]
    pub kind_reviews: BTreeMap<crate::ids::PhaseId, Vec<KindReview>>,
    /// The kinds of review each phase was closed without, as the person
    /// skipped them at its close.
    #[serde(default)]
    pub skipped_reviews: BTreeMap<crate::ids::PhaseId, Vec<crate::primitives::ReviewKind>>,
    /// Where each phase's work is on the main line, for a phase whose
    /// closing merge was made elsewhere and found there at its close.
    #[serde(default)]
    pub on_main: BTreeMap<crate::ids::PhaseId, OnMain>,
    /// When each closed phase's work reached the remote, where it is
    /// recorded.
    #[serde(default)]
    pub pushed: BTreeMap<crate::ids::PhaseId, Pushed>,
    /// The runs of the checks that run after merges, in each phase,
    /// oldest first.
    #[serde(default)]
    pub phase_checks: BTreeMap<crate::ids::PhaseId, Vec<PhaseCheck>>,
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
    /// For each item, the items that depend on it, in the order added.
    pub dependents: BTreeMap<ItemId, Vec<ItemId>>,
    /// For each item, the decisions raised about it, in the order raised.
    pub decisions_about: BTreeMap<ItemId, Vec<DecisionId>>,
    /// For each item, the items it directly replaced, in id order.
    pub replaced: BTreeMap<ItemId, Vec<ItemId>>,
    /// For each item, the person actions that block or inform it, in
    /// the order raised.
    pub actions_about: BTreeMap<ItemId, Vec<crate::ids::ActionId>>,
    /// For each decision, the items that carry it out, in id order.
    #[serde(default)]
    pub carried_by: BTreeMap<DecisionId, Vec<ItemId>>,
    /// For each item, the items added to correct its merged work, in
    /// the order added.
    #[serde(default)]
    pub reworked_by: BTreeMap<ItemId, Vec<ItemId>>,
}

/// The index disagrees with a scan of the items and decisions: a bug in
/// the fold, never a fact about the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexMismatch {
    pub kept: Index,
    pub scanned: Index,
}

impl std::fmt::Display for IndexMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the reverse index disagrees with a scan of the state; this is a bug in ris")
    }
}

impl std::error::Error for IndexMismatch {}

/// A structural reference that the log should have made impossible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoldError {
    UnknownItem {
        seq: u64,
        item: ItemId,
    },
    UnknownDecision {
        seq: u64,
        decision: DecisionId,
    },
    UnknownPhase {
        seq: u64,
        phase: PhaseId,
    },
    UnknownAction {
        seq: u64,
        action: crate::ids::ActionId,
    },
}

impl std::fmt::Display for FoldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownItem { seq, item } => write!(f, "event {seq} refers to unknown {item}"),
            Self::UnknownDecision { seq, decision } => {
                write!(f, "event {seq} refers to unknown {decision}")
            }
            Self::UnknownPhase { seq, phase } => write!(f, "event {seq} refers to unknown {phase}"),
            Self::UnknownAction { seq, action } => {
                write!(f, "event {seq} refers to unknown {action}")
            }
        }
    }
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
    pub fn after(mut self, events: &[Event]) -> Result<Self, FoldError> {
        for e in events {
            self.apply_event(e)?;
        }
        Ok(self)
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

    /// The phase that is open, if one is.
    pub fn open_phase(&self) -> Option<&Phase> {
        self.phases
            .values()
            .find(|p| matches!(p.state, PhaseState::Open))
    }

    /// Whether an item may be tagged for `phase`: the open phase, or a
    /// later one, which is any that has not been opened yet. A closed
    /// phase takes no more items.
    pub fn takes_items(&self, phase: PhaseId) -> bool {
        self.open_phase().is_some_and(|p| p.id == phase) || phase.0 as usize > self.phases.len()
    }

    /// The items tagged for `phase` that are neither superseded nor
    /// retired, in id order.
    pub fn tagged(&self, phase: PhaseId) -> impl Iterator<Item = &Item> {
        self.items.values().filter(move |i| {
            i.phase == Some(phase)
                && !matches!(
                    i.state,
                    ItemState::Superseded { .. } | ItemState::Retired { .. }
                )
        })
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
    /// `item` standing for `by`, reach `by` again. Items are added
    /// depending only on items that exist, so a supersede is the only
    /// way a cycle forms, and every cycle it forms passes through `by`.
    pub fn would_wait_on_itself(&self, item: ItemId, by: ItemId) -> bool {
        let after = |d: ItemId| {
            let c = self.current(d);
            if c == item { by } else { c }
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut stack = vec![by];
        while let Some(i) = stack.pop() {
            let Some(it) = self.items.get(&i) else {
                continue;
            };
            for d in &it.depends_on {
                let d = after(*d);
                if d == by {
                    return true;
                }
                if seen.insert(d) {
                    stack.push(d);
                }
            }
        }
        false
    }

    /// The item that stands for `item` now: itself, or the end of its
    /// chain of replacements. The chain cannot loop: an item is only
    /// superseded by one that is not itself superseded.
    pub fn current(&self, mut item: ItemId) -> ItemId {
        while let Some(ItemState::Superseded { by }) = self.items.get(&item).map(|i| &i.state) {
            item = *by;
        }
        item
    }

    /// The index as a scan of the items and decisions gives it.
    pub fn scan_index(&self) -> Index {
        let mut ix = Index::default();
        for i in self.items.values() {
            for d in &i.depends_on {
                ix.dependents.entry(*d).or_default().push(i.id);
            }
            if let ItemState::Superseded { by } = i.state {
                ix.replaced.entry(by).or_default().push(i.id);
            }
            for d in &i.carries {
                ix.carried_by.entry(*d).or_default().push(i.id);
            }
            if let Some(r) = i.reworks {
                ix.reworked_by.entry(r).or_default().push(i.id);
            }
        }
        for d in self.decisions.values() {
            if let Some(a) = d.about {
                ix.decisions_about.entry(a).or_default().push(d.id);
            }
        }
        for a in self.actions.values() {
            for i in a.blocks.iter().chain(&a.informs) {
                ix.actions_about.entry(*i).or_default().push(a.id);
            }
        }
        ix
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

    /// Items that depend on `item`, in the order added.
    pub fn dependents(&self, item: ItemId) -> &[ItemId] {
        self.index.dependents.get(&item).map_or(&[], Vec::as_slice)
    }

    /// Decisions raised about `item`, in the order raised.
    pub fn decisions_about(&self, item: ItemId) -> &[DecisionId] {
        self.index
            .decisions_about
            .get(&item)
            .map_or(&[], Vec::as_slice)
    }

    /// `item` and every item it stands for: those it replaced, and
    /// those they replaced, in no particular order.
    pub fn lineage(&self, item: ItemId) -> Vec<ItemId> {
        let mut out = vec![item];
        let mut n = 0;
        while n < out.len() {
            if let Some(r) = self.index.replaced.get(&out[n]) {
                out.extend(r);
            }
            n += 1;
        }
        out
    }

    /// Open decisions, in the order raised.
    pub fn open_decisions(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .values()
            .filter(|d| matches!(d.state, DecisionState::Open))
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
        self.index.reworked_by.get(&item).map_or(&[], Vec::as_slice)
    }

    /// Items that carry out `decision`, in id order.
    pub fn carried_by(&self, decision: DecisionId) -> &[ItemId] {
        self.index
            .carried_by
            .get(&decision)
            .map_or(&[], Vec::as_slice)
    }

    /// The follow-up queue: taken decisions with nothing recorded as
    /// following from them, whether or not someone holds the follow-up,
    /// oldest taken first.
    pub fn follow_ups(&self) -> Vec<&Decision> {
        let mut queue: Vec<&Decision> = self
            .decisions
            .values()
            .filter(|d| matches!(d.follow_up, FollowUp::Queued | FollowUp::Held { .. }))
            .collect();
        queue.sort_by_key(|d| match d.state {
            DecisionState::Taken { at, .. } => at,
            _ => d.at,
        });
        queue
    }

    pub fn next_phase_id(&self) -> PhaseId {
        PhaseId(self.phases.len() as u32 + 1)
    }

    pub fn next_item_id(&self) -> ItemId {
        ItemId(self.items.len() as u32 + 1)
    }

    pub fn next_decision_id(&self) -> DecisionId {
        DecisionId(self.decisions.len() as u32 + 1)
    }

    pub fn next_action_id(&self) -> crate::ids::ActionId {
        crate::ids::ActionId(self.actions.len() as u32 + 1)
    }

    /// Person actions that block or inform `item`, in the order raised.
    pub fn actions_about(&self, item: ItemId) -> &[crate::ids::ActionId] {
        self.index
            .actions_about
            .get(&item)
            .map_or(&[], Vec::as_slice)
    }

    pub fn next_message_id(&self) -> MessageId {
        MessageId(self.messages.len() as u32 + 1)
    }

    /// Fold one event. Reads `e.structure`, `e.seq` and `e.hash` only.
    pub fn apply_event(&mut self, e: &Event) -> Result<(), FoldError> {
        let seq = e.seq;
        match &e.structure {
            Structure::PhaseOpened { phase } => {
                self.phases.insert(
                    *phase,
                    Phase {
                        id: *phase,
                        at: seq,
                        state: PhaseState::Open,
                    },
                );
            }
            Structure::PhaseClosed { phase, report } => {
                let p = self
                    .phases
                    .get_mut(phase)
                    .ok_or(FoldError::UnknownPhase { seq, phase: *phase })?;
                p.state = PhaseState::Closed { report: *report };
                self.last_report = *report;
            }
            Structure::ItemAdded {
                item,
                phase,
                checks,
                depends_on,
                reworks,
            } => self.item_added(seq, *item, *phase, checks, depends_on, *reworks),
            Structure::ItemScoped { item, phase, .. } => {
                // The phase may be one not opened yet: a tag is a plan.
                self.item_mut(seq, *item)?.phase = *phase;
            }
            Structure::ItemClaimed { item, agent } => {
                let i = self.item_mut(seq, *item)?;
                i.author = Some(agent.clone());
                i.state = ItemState::Claimed {
                    agent: agent.clone(),
                };
            }
            Structure::ItemAudited { item, by } => {
                self.item_mut(seq, *item)?.audited_by.push(by.clone());
            }
            Structure::ItemBlocked { item, on } => {
                self.item_mut(seq, *item)?.state = ItemState::Blocked { on: on.clone() };
            }
            Structure::ItemReady { item, .. } => {
                self.item_mut(seq, *item)?.state = ItemState::Ready;
                // Ready, the item is held by no seat, and what was
                // handed over of it is no one's to wait for. A claim is
                // made only of a ready item (`crate::transitions::ITEM`),
                // so no claim finds a hand-over standing.
                self.handed_over.remove(item);
                self.refused.remove(item);
            }
            Structure::ItemDone { item, evidence } => {
                self.item_mut(seq, *item)?.state = ItemState::Done {
                    evidence: evidence.clone(),
                };
            }
            Structure::ItemMerged { item, commit } => self.item_merged(seq, *item, commit)?,
            Structure::ActionRaised {
                action,
                by,
                blocks,
                informs,
            } => self.action_raised(seq, *action, by, blocks, informs),
            Structure::ActionCheckSet { action } => {
                self.action_mut(seq, *action)?.check = Some(seq);
            }
            Structure::ActionDone { action, evidence } => {
                self.action_done(seq, *action, evidence)?;
            }
            Structure::RunStarted { seat, .. } => {
                self.running.insert(seat.clone(), seq);
                // A new run is the person's retry after fixing the
                // setup: what the last run reported is cleared.
                self.faults.remove(seat);
                self.brought_up.remove(seat);
            }
            Structure::SetupFault { seat } => {
                self.faults.entry(seat.clone()).or_default().push(seq);
                // A start that failed before its run is recorded as a
                // fault: the seat is not started again until the person
                // brings it up again.
                self.brought_up.remove(seat);
            }
            Structure::RiskJudged { phase, .. } => {
                self.risks.entry(*phase).or_default().push(seq);
            }
            Structure::SpotPicked { phase, .. } => {
                self.spot_picks.entry(*phase).or_default().push(seq);
            }
            Structure::SpotFinding { .. } => {}
            Structure::KindReviewed {
                phase,
                kind,
                seat,
                tip,
                raised,
            } => {
                self.kind_reviews
                    .entry(*phase)
                    .or_default()
                    .push(KindReview {
                        at: seq,
                        kind: *kind,
                        seat: seat.clone(),
                        tip: tip.clone(),
                        raised: raised.clone(),
                        merged_since: 0,
                    });
            }
            Structure::PhaseCheckRan {
                phase,
                check,
                commit,
                passed,
                evidence,
                since,
            } => {
                self.phase_checks
                    .entry(*phase)
                    .or_default()
                    .push(PhaseCheck {
                        at: seq,
                        check: check.clone(),
                        commit: commit.clone(),
                        passed: *passed,
                        evidence: *evidence,
                        since: since.clone(),
                    });
            }
            Structure::ReviewSkipped { phase, kind } => {
                self.skipped_reviews.entry(*phase).or_default().push(*kind);
            }
            Structure::PhaseReviewed { phase, tip } => {
                self.reviews.insert(
                    *phase,
                    Review {
                        at: seq,
                        tip: tip.clone(),
                    },
                );
            }
            Structure::PhaseMerged { phase, first, last } => {
                if !self.phases.contains_key(phase) {
                    return Err(FoldError::UnknownPhase { seq, phase: *phase });
                }
                self.on_main.insert(
                    *phase,
                    OnMain {
                        first: first.clone(),
                        last: last.clone(),
                    },
                );
            }
            Structure::PhasePushed {
                phase,
                pushed_at,
                source,
            } => {
                if !self.phases.contains_key(phase) {
                    return Err(FoldError::UnknownPhase { seq, phase: *phase });
                }
                self.pushed.insert(
                    *phase,
                    Pushed {
                        at: *pushed_at,
                        source: *source,
                    },
                );
            }
            Structure::RunStopped { seat, .. } => {
                self.running.remove(seat);
                // A seat brought up to finish what it held is down once
                // its run has stopped.
                if self.finishing.remove(seat) {
                    self.paused.insert(seat.clone());
                }
            }
            // A record of what a run used, read from the log by the run it
            // names; nothing in the state depends on it.
            Structure::RunUsed { .. } | Structure::MergeChecked { .. } => {}
            // A refused merge is otherwise read from the log by what
            // tells its seat; the state keeps only that the item's commit
            // is to change (`refused`).
            Structure::MergeRefused { item, .. } => {
                self.refused.insert(*item);
            }
            // The line of merges is read from the log by what makes the
            // merges; nothing in the state depends on it.
            Structure::MergeAsked { .. }
            | Structure::MergeLeft { .. }
            | Structure::SupervisorStarted
            | Structure::SupervisorEnded { .. } => {}
            // A worker's process is read from the log by what stops it;
            // nothing in the state depends on it.
            Structure::WorkBegun { .. } => {}
            // A check's start is read from the log by what says which
            // check is running; the state keeps the run once it ends.
            Structure::CheckStarted { .. } => {}
            // A record for counting the person's steps; the configuration
            // it names is not in the state.
            Structure::ConfigChanged { .. } => {}
            Structure::SeatPaused { seat, at } => {
                self.paused.insert(seat.clone());
                if at.is_claim() {
                    self.stops_at.remove(seat);
                } else {
                    self.stops_at.insert(seat.clone(), *at);
                }
                // A pause takes back the person's bringing it up: it is
                // started again only by `ris up`.
                self.brought_up.remove(seat);
                self.finishing.remove(seat);
            }
            Structure::ItemHandedOver { item, .. } => {
                self.handed_over.insert(*item, seq);
                self.refused.remove(item);
            }
            Structure::SeatResumed { seat } => {
                self.paused.remove(seat);
                self.stops_at.remove(seat);
            }
            Structure::SeatUp { seat, finish } => {
                self.brought_up.insert(seat.clone());
                if *finish {
                    // Not paused, so that its run may start; it takes
                    // nothing new (`takes_nothing_new`) instead.
                    self.paused.remove(seat);
                    self.stops_at.remove(seat);
                    self.finishing.insert(seat.clone());
                } else {
                    self.finishing.remove(seat);
                }
            }
            Structure::ItemSuperseded { item, by } => {
                self.item_mut(seq, *item)?.state = ItemState::Superseded { by: *by };
                // In id order, as a scan of the items gives it.
                let r = self.index.replaced.entry(*by).or_default();
                r.push(*item);
                r.sort();
            }
            Structure::ItemsRetired { items } => {
                for item in items {
                    self.item_mut(seq, *item)?.state = ItemState::Retired { at: seq };
                }
            }
            Structure::DecisionRaised {
                decision,
                class,
                by,
                about,
                options,
                recommended,
            } => {
                let raised = Decision {
                    id: *decision,
                    class: *class,
                    by: by.clone(),
                    at: seq,
                    worded: seq,
                    options: *options,
                    recommended: *recommended,
                    about: *about,
                    state: DecisionState::Open,
                    explained: None,
                    follow_up: FollowUp::Unrecorded,
                    read: None,
                };
                self.decision_raised(raised);
            }
            Structure::DecisionExplained {
                decision,
                by,
                pros,
                cons,
            } => {
                self.decision_mut(seq, *decision)?.explained =
                    Some(crate::primitives::Explanation {
                        at: seq,
                        by: by.clone(),
                        pros: pros.clone(),
                        cons: cons.clone(),
                    });
            }
            Structure::DecisionRead {
                decision,
                by,
                failed,
            } => {
                self.decision_mut(seq, *decision)?.read = Some(crate::primitives::Reading {
                    at: seq,
                    by: by.clone(),
                    failed: failed.clone(),
                });
            }
            // A refusal raised nothing: it is in the log to be counted.
            Structure::DecisionRefused { .. } => {}
            Structure::DecisionTaken {
                decision,
                by,
                chosen,
            } => self.decision_taken(seq, *decision, by, *chosen)?,
            Structure::DecisionSentBack { decision, by } => {
                self.decision_mut(seq, *decision)?.state = DecisionState::SentBack {
                    by: by.clone(),
                    at: seq,
                };
            }
            Structure::DecisionRewritten {
                decision,
                options,
                recommended,
                ..
            } => {
                let d = self.decision_mut(seq, *decision)?;
                d.worded = seq;
                d.options = *options;
                d.recommended = *recommended;
                // The case it had was for the wording it replaces; the
                // `DecisionExplained` written with it gives the new one.
                d.explained = None;
                d.state = DecisionState::Open;
            }
            Structure::ItemCarries { item, decisions } => {
                for d in decisions {
                    self.decision_mut(seq, *d)?;
                    self.carry(seq, *item, *d)?;
                }
            }
            Structure::FollowUpQueued { decision } => {
                self.decision_mut(seq, *decision)?.follow_up = FollowUp::Queued;
            }
            Structure::FollowUpTaken { decision, by } => {
                self.decision_mut(seq, *decision)?.follow_up = FollowUp::Held {
                    by: by.clone(),
                    at: seq,
                };
            }
            Structure::FollowUpReturned { decision, .. } => {
                self.decision_mut(seq, *decision)?.follow_up = FollowUp::Queued;
            }
            Structure::FollowedUp {
                decision,
                by,
                items,
            } => {
                self.decision_mut(seq, *decision)?.follow_up = FollowUp::Done {
                    by: by.clone(),
                    items: items.clone(),
                    at: seq,
                };
                for i in items {
                    self.carry(seq, *i, *decision)?;
                }
            }
            Structure::CheckRan {
                item,
                check,
                passed,
                evidence,
            } => {
                self.item_mut(seq, *item)?.check_runs.push(CheckRun {
                    check: check.clone(),
                    passed: *passed,
                    evidence: *evidence,
                    at: seq,
                });
            }
            Structure::MessageSent {
                message,
                from,
                to,
                kind,
                about,
            } => {
                self.messages.push(Message {
                    id: *message,
                    from: from.clone(),
                    to: to.clone(),
                    kind: *kind,
                    about: *about,
                    at: seq,
                });
            }
        }
        self.len = seq;
        self.head = e.hash;
        Ok(())
    }

    fn item_added(
        &mut self,
        seq: u64,
        item: ItemId,
        phase: Option<PhaseId>,
        checks: &[crate::ids::CheckId],
        depends_on: &[ItemId],
        reworks: Option<ItemId>,
    ) {
        self.items.insert(
            item,
            Item {
                id: item,
                phase,
                added_in: phase,
                at: seq,
                checks: checks.to_vec(),
                depends_on: depends_on.to_vec(),
                check_runs: Vec::new(),
                author: None,
                audited_by: Vec::new(),
                state: ItemState::Ready,
                carries: Vec::new(),
                reworks,
            },
        );
        for d in depends_on {
            self.index.dependents.entry(*d).or_default().push(item);
        }
        if let Some(r) = reworks {
            self.index.reworked_by.entry(r).or_default().push(item);
        }
    }

    fn item_merged(
        &mut self,
        seq: u64,
        item: ItemId,
        commit: &crate::ids::CommitHash,
    ) -> Result<(), FoldError> {
        // The phase's work moved on: a review before this no longer
        // covers it.
        // A review of a kind stays, and counts what merged after it.
        if let Some(phase) = self.item_mut(seq, item)?.phase {
            self.reviews.remove(&phase);
            for review in self.kind_reviews.entry(phase).or_default() {
                review.merged_since += 1;
            }
        }
        let i = self.item_mut(seq, item)?;
        let evidence = match &i.state {
            ItemState::Done { evidence } => evidence.clone(),
            _ => Vec::new(),
        };
        i.state = ItemState::Merged {
            evidence,
            commit: commit.clone(),
        };
        self.refused.remove(&item);
        Ok(())
    }

    fn action_raised(
        &mut self,
        seq: u64,
        action: crate::ids::ActionId,
        by: &crate::ids::Actor,
        blocks: &[ItemId],
        informs: &[ItemId],
    ) {
        self.actions.insert(
            action,
            crate::primitives::Action {
                id: action,
                by: by.clone(),
                at: seq,
                blocks: blocks.to_vec(),
                informs: informs.to_vec(),
                check: None,
                state: crate::primitives::ActionState::Open,
            },
        );
        for i in blocks.iter().chain(informs) {
            self.index.actions_about.entry(*i).or_default().push(action);
        }
    }

    fn action_done(
        &mut self,
        seq: u64,
        action: crate::ids::ActionId,
        evidence: &[crate::ids::EvidenceId],
    ) -> Result<(), FoldError> {
        self.action_mut(seq, action)?.state = crate::primitives::ActionState::Done {
            at: seq,
            evidence: evidence.to_vec(),
        };
        // The move back to Ready is its own event, emitted by apply.
        self.clear_blocker(Blocker::Action(action));
        Ok(())
    }

    fn decision_raised(&mut self, decision: Decision) {
        if let Some(a) = decision.about {
            self.index
                .decisions_about
                .entry(a)
                .or_default()
                .push(decision.id);
        }
        self.decisions.insert(decision.id, decision);
    }

    fn decision_taken(
        &mut self,
        seq: u64,
        decision: DecisionId,
        by: &crate::ids::Actor,
        chosen: usize,
    ) -> Result<(), FoldError> {
        self.decision_mut(seq, decision)?.state = DecisionState::Taken {
            by: by.clone(),
            chosen,
            at: seq,
        };
        // The move back to Ready is its own event, emitted by apply.
        self.clear_blocker(Blocker::Decision(decision));
        Ok(())
    }

    /// Record that `item` carries out `decision`, once, keeping both
    /// lists in id order as a scan of the items gives them.
    fn carry(&mut self, seq: u64, item: ItemId, decision: DecisionId) -> Result<(), FoldError> {
        let i = self.item_mut(seq, item)?;
        if i.carries.contains(&decision) {
            return Ok(());
        }
        i.carries.push(decision);
        i.carries.sort();
        let by = self.index.carried_by.entry(decision).or_default();
        by.push(item);
        by.sort();
        Ok(())
    }

    /// Clear `blocker` from every item blocked on it.
    fn clear_blocker(&mut self, blocker: Blocker) {
        for i in self.items.values_mut() {
            if let ItemState::Blocked { on } = &mut i.state {
                on.retain(|b| *b != blocker);
            }
        }
    }

    fn item_mut(&mut self, seq: u64, item: ItemId) -> Result<&mut Item, FoldError> {
        self.items
            .get_mut(&item)
            .ok_or(FoldError::UnknownItem { seq, item })
    }

    fn decision_mut(&mut self, seq: u64, decision: DecisionId) -> Result<&mut Decision, FoldError> {
        self.decisions
            .get_mut(&decision)
            .ok_or(FoldError::UnknownDecision { seq, decision })
    }

    fn action_mut(
        &mut self,
        seq: u64,
        action: crate::ids::ActionId,
    ) -> Result<&mut crate::primitives::Action, FoldError> {
        self.actions
            .get_mut(&action)
            .ok_or(FoldError::UnknownAction { seq, action })
    }
}
