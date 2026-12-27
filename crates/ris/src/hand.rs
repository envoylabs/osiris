//! What the items a seat had when its run stopped wait for, and which
//! event after the stop is the one that each waits for: the supervisor
//! starts such a seat again when it comes (`crate::supervise`), and
//! `ris status` says what it waits for. What is decided here has no
//! effect.
//!
//! A seat's items at its stop are its hand ([`Hand`]): those it had in
//! hand (`State::in_hand`), finished and not merged or claimed, and
//! those it had claimed that were set aside, each with what it was set
//! aside on. Each kind waits for its own event ([`Wake`]):
//!
//! - [`Wake::Refused`]: a finished item, the refusal of its merge. A
//!   merge cut off by `ris down` writes nothing to the log, and `ris
//!   down` pauses the seat, so only `ris up` starts it again.
//! - [`Wake::Decided`]: an item set aside on a decision, the decision
//!   taken.
//! - [`Wake::Landed`]: an item set aside on another item, that item
//!   merged.
//! - [`Wake::Told`]: any of them, a message about it or to the seat.
//! - [`Wake::Once`]: an item in hand that the run which stopped did not
//!   start with, at once: the seat is started for it once, and not again
//!   for that item until one of the others comes, since the run started
//!   for it begins holding it. Not an item handed over (`ris done`),
//!   whose checks and merge ris carries on with no agent.
//!
//! An item handed over waits for what comes of its work, from its
//! hand-over on, even where that came before the run that handed it
//! over had stopped: [`Wake::Failed`], a check of it failed;
//! [`Wake::Refused`], its merge refused; [`Wake::Left`], its merge taken
//! out of the line of merges, its process gone; [`Wake::Merged`], its
//! merge landed, which the supervisor acts on only where the seat has
//! more to take. What came before the start of the run that stopped, that run
//! was started for, and is not counted again.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, DecisionId, ItemId};
use ris_core::primitives::{Blocker, Item, ItemState};
use ris_core::state::State;
use ris_core::text::Policy;

/// The items a seat had when its run stopped, by what each waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hand {
    /// Finished and not merged: each waits for its merge's refusal.
    pub done: Vec<ItemId>,
    /// Claimed.
    pub claimed: Vec<ItemId>,
    /// Claimed by the seat and set aside, each with what it waits on. An
    /// item set aside on several is here once for each.
    pub aside: Vec<(ItemId, AsideOn)>,
    /// Of the items in hand, those handed over, each with the event of
    /// its latest hand-over.
    pub handed: Vec<(ItemId, u64)>,
}

/// What an item set aside waits on that wakes its seat: a decision to
/// be taken or another item to merge. An item set aside on a person
/// action is not in a hand, since nothing a seat waits for clears it;
/// nor one set aside on a request to retire it, whose refusal reaches
/// the seat that asked as a message and returns the item to ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsideOn {
    Decision(DecisionId),
    Item(ItemId),
}

impl AsideOn {
    /// What `b` waits on, where it is one that wakes a seat.
    fn of(b: &Blocker) -> Option<Self> {
        match b {
            Blocker::Decision(d) => Some(Self::Decision(*d)),
            Blocker::Item(i) => Some(Self::Item(*i)),
            Blocker::Action(_) | Blocker::RetireRequest => None,
        }
    }
}

impl Hand {
    /// `seat`'s hand in `state`, the state as the log stood at its stop:
    /// its items in hand and those it set aside ([`set_aside_by`]).
    pub fn at(state: &State, seat: &AgentName) -> Self {
        let in_hand: Vec<_> = state.in_hand(seat).collect();
        let of = |done: bool| {
            in_hand
                .iter()
                .filter(|i| matches!(i.state, ItemState::Done { .. }) == done)
                .map(|i| i.id)
                .collect()
        };
        Self {
            handed: in_hand
                .iter()
                .filter_map(|i| state.handed_over.get(&i.id).map(|at| (i.id, *at)))
                .collect(),
            done: of(true),
            claimed: of(false),
            aside: set_aside_by(state, seat)
                .flat_map(|(i, on)| on.iter().filter_map(AsideOn::of).map(move |b| (i.id, b)))
                .collect(),
        }
    }

    /// Every item of the hand, in hand or set aside, each once.
    pub fn items(&self) -> Vec<ItemId> {
        let all: std::collections::BTreeSet<ItemId> = self
            .done
            .iter()
            .chain(&self.claimed)
            .copied()
            .chain(self.aside.iter().map(|(i, _)| *i))
            .collect();
        all.into_iter().collect()
    }

    /// Whether `item` is one of the hand's handed over before event `seq`.
    fn handed_before(&self, item: ItemId, seq: u64) -> bool {
        self.handed.iter().any(|(i, at)| *i == item && *at < seq)
    }

    /// Whether `item` is one of the hand's handed over, whenever.
    fn is_handed(&self, item: ItemId) -> bool {
        self.handed_before(item, u64::MAX)
    }
}

/// The items `seat` set aside, in id order, each with what it is set
/// aside on. An item set aside is the seat's where the seat is its
/// author, and only in the open phase, as a done item in hand is. Its
/// author is the seat whose claim it was when it was set aside: only the
/// seat holding an item's claim may set it aside on a decision, and a
/// blocked item cannot be claimed (`ris_core::transitions::ITEM`). A
/// ready item is set aside only by a person action.
pub fn set_aside_by<'a>(
    state: &'a State,
    seat: &'a AgentName,
) -> impl Iterator<Item = (&'a Item, &'a [Blocker])> {
    let open = state.open_phase().map(|p| p.id);
    state
        .items
        .values()
        .filter(move |i| i.author.as_ref() == Some(seat) && open.is_some() && i.phase == open)
        .filter_map(|i| match &i.state {
            ItemState::Blocked { on } => Some((i, on.as_slice())),
            _ => None,
        })
}

/// What, of what a hand waits for, came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Refused,
    Failed,
    Left,
    Merged,
    Decided,
    Landed,
    Told,
    Once,
}

impl Wake {
    /// What came, as the supervisor's output names it.
    pub fn said(self) -> &'static str {
        match self {
            Self::Refused => "the merge of an item it finished was refused",
            Self::Failed => "a check of an item it handed over failed",
            Self::Left => "the merge of an item it handed over left the line of merges",
            Self::Merged => "an item it handed over merged, and it has more to take",
            Self::Decided => "a decision an item it set aside waits on was taken",
            Self::Landed => "an item that an item it set aside waits on merged",
            Self::Told => "a message about its item, or to it, was sent",
            Self::Once => "it stopped with an item in hand that its run did not start with",
        }
    }
}

/// What `hand`, `seat`'s at its stop (event `stop`), is woken by, in
/// order: each event of `after`, the log since the start of the run that
/// stopped, that one of its items waits for; then, where an item in hand
/// and not handed over is one that run did not start holding
/// (`started_holding`), [`Wake::Once`]. Every wake is given, not only the
/// first, so that one the caller does not act on (a [`Wake::Merged`]
/// where the seat has nothing more to take) leaves the later ones to be
/// found.
pub fn wakes<'a>(
    hand: &'a Hand,
    seat: &'a AgentName,
    after: &'a [Event],
    stop: u64,
    started_holding: &'a [ItemId],
) -> impl Iterator<Item = Wake> + 'a {
    after
        .iter()
        .map(move |e| woken_by(hand, seat, e, stop))
        .chain(std::iter::once_with(move || {
            hand.done
                .iter()
                .chain(&hand.claimed)
                .filter(|i| !hand.is_handed(**i))
                .any(|i| !started_holding.contains(i))
                .then_some(Wake::Once)
        }))
        .flatten()
}

/// What of `hand`, `seat`'s at its stop (event `stop`), the event `e`
/// is what it waits for, if anything: what came of an item handed over
/// before `e`, wherever `e` falls; anything else only after the stop.
fn woken_by(hand: &Hand, seat: &AgentName, e: &Event, stop: u64) -> Option<Wake> {
    let aside_on = |wanted: AsideOn| hand.aside.iter().any(|(_, b)| *b == wanted);
    let handed = |item: &ItemId| hand.handed_before(*item, e.seq);
    match &e.structure {
        Structure::CheckRan {
            item,
            passed: false,
            ..
        } if handed(item) => Some(Wake::Failed),
        Structure::MergeRefused { item, .. } if handed(item) => Some(Wake::Refused),
        Structure::MergeLeft { item } if handed(item) => Some(Wake::Left),
        Structure::ItemMerged { item, .. } if handed(item) => Some(Wake::Merged),
        _ if e.seq <= stop => None,
        Structure::MergeRefused { item, .. } if hand.done.contains(item) => Some(Wake::Refused),
        Structure::DecisionTaken { decision, .. } if aside_on(AsideOn::Decision(*decision)) => {
            Some(Wake::Decided)
        }
        Structure::ItemMerged { item, .. } if aside_on(AsideOn::Item(*item)) => Some(Wake::Landed),
        Structure::MessageSent { to, about, .. }
            if !hand.items().is_empty()
                && (to == seat || about.is_some_and(|i| hand.items().contains(&i))) =>
        {
            Some(Wake::Told)
        }
        _ => None,
    }
}

/// What the inbox of `seat` shows of why `item`, which it handed over,
/// did not land: what its work printed of why (`printed`, read from the
/// work's error output where the work ended without success, empty where
/// a worker died saying nothing), as [`work_said`] lets it be shown,
/// and, where its merge left the line of merges after its latest
/// hand-over in `log`, that it did and what asks for it again. `None`
/// where its work did not fail and its merge did not leave the line; a
/// work that failed saying nothing is a failure all the same.
pub fn not_landed(
    log: &[Event],
    state: &State,
    item: ItemId,
    seat: &AgentName,
    printed: Option<String>,
    policy: &Policy,
) -> Option<String> {
    let work_said = printed.map(|raw| work_said(&raw, failure_recorded(log, state, item), policy));
    let left = since_hand_over(log, state, item)
        .any(|s| matches!(s, Structure::MergeLeft { item: i } if *i == item))
        .then(|| crate::render::merge_line::gone(item, seat));
    match (work_said, left) {
        (said, None) => said,
        (None, Some(left)) => Some(left),
        (Some(said), Some(left)) if said.is_empty() => Some(left),
        (Some(said), Some(left)) => Some(format!("{said}\n{left}")),
    }
}

/// What the log records of `item` after its latest hand-over in `state`.
fn since_hand_over<'a>(
    log: &'a [Event],
    state: &State,
    item: ItemId,
) -> impl Iterator<Item = &'a Structure> {
    let handed_at = state.handed_over.get(&item).copied().unwrap_or(0);
    log.iter()
        .filter(move |e| e.seq > handed_at)
        .map(|e| &e.structure)
}

/// Whether `log` records a failure of `item` after its latest hand-over
/// in `state`: a check of it that failed, its merge refused, or its
/// merge taken out of the line of merges.
pub fn failure_recorded(log: &[Event], state: &State, item: ItemId) -> bool {
    since_hand_over(log, state, item).any(|s| match s {
        Structure::CheckRan {
            item: i,
            passed: false,
            ..
        }
        | Structure::MergeRefused { item: i, .. }
        | Structure::MergeLeft { item: i } => *i == item,
        _ => false,
    })
}

/// What the inbox shows of `raw`, what a hand-over's work printed to its
/// error output. The work's directory under `.osiris/work/` is written
/// by no command and may be written by any seat, so what it holds is
/// shown only where the log, which only ris writes, records a failure
/// of the item since the hand-over (`recorded`), and only where it
/// passes the scan every recorded text passes (`ris_core::text`). Else
/// it is left out, saying why.
fn work_said(raw: &str, recorded: bool, policy: &Policy) -> String {
    let raw = raw.trim_end();
    match (recorded, ris_core::text::scan(raw, policy)) {
        (false, _) => crate::render::work_unrecorded().to_owned(),
        (true, Some(category)) => crate::render::work_left_out(category),
        (true, None) => raw.to_owned(),
    }
}

/// What `hand`, `seat`'s, waits for, each in a few words, in the order
/// of its items: empty where it holds nothing.
pub fn waits_on(hand: &Hand, seat: &AgentName) -> Vec<String> {
    let items = hand.items();
    hand.done
        .iter()
        .filter(|i| !hand.is_handed(**i))
        .map(|i| format!("a refusal of {i}'s merge"))
        .chain(
            hand.handed
                .iter()
                .map(|(i, _)| format!("what comes of {i}'s checks and merge, handed over")),
        )
        .chain(hand.aside.iter().map(|(i, b)| match b {
            AsideOn::Decision(d) => format!("{d} to be taken, for {i}"),
            AsideOn::Item(x) => format!("{x} to merge, for {i}"),
        }))
        .chain((!items.is_empty()).then(|| {
            let named: Vec<String> = items.iter().map(ToString::to_string).collect();
            format!("a message about {} or to {seat}", named.join(" or "))
        }))
        .collect()
}

#[cfg(test)]
#[path = "tests/hand.rs"]
mod tests;
