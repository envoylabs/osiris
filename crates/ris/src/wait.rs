//! A seat whose run ends with nothing left for it waits for more: the
//! process that started the run (`ris seat start --wait`, as `ris up`
//! runs it) stays while the phase is open, follows the log, and starts
//! the seat again in a fresh session once there is something for its
//! role. What is decided here has no effect; the waiting itself is
//! `cmd::seat`'s, and how it learns that the log moved is
//! `crate::log_wait`'s.
//!
//! A seat is not started in a loop: it starts again only when its queue
//! holds something that was not in it when its last run ended. A queue
//! that merely is not empty is no reason, since a seat can stop with
//! work it could not take, and every unrelated event (a message, another
//! seat's run) would start it again. Every reason to stop waiting (the
//! phase closing, the person pausing the seat or bringing the harness
//! down, another run of the seat starting) is an event, so the log
//! moving is when to look again.

use ris_core::ids::{AgentName, PhaseId};
use ris_core::primitives::{FollowUp, ItemState};

use crate::config::Role;
use crate::project::Loaded;

/// The name of the file a waiting seat's process holds locked, under
/// `.osiris/runs/`, which also names the process.
pub fn lock_name(seat: &str) -> String {
    format!("{seat}.wait")
}

/// Whether a seat whose run stopped for `reason` (a reason of
/// `crate::status::Stopped`) waits for more: a run that finished
/// normally, with an item in hand or with none, with or without work
/// ready for it, and not for a usage limit, a setup fault or a pause;
/// and only while a phase is open.
pub fn waits_after(reason: &str, phase_open: bool) -> bool {
    phase_open && matches!(reason, "nothing_left" | "work_ready" | "holding")
}

/// What a waiting seat in `role` waits for, in a few words.
pub fn waits_for(role: Role) -> &'static str {
    match role {
        Role::Auditor => "an item to review or a review of the phase to do",
        Role::Advisor => "a decision to follow up",
        Role::Lead | Role::Builder => "an item to claim or a decision to follow up",
    }
}

/// What there is for `seat`, in `role`, to take now, as ids in the
/// order its commands list them: for a lead or a builder the items it
/// has in hand (`State::in_hand`), which it finishes first, then the
/// items `ris ready` lists for it, then the taken decisions no seat is
/// following up; for an advisor those decisions; for an auditor the
/// open phase's done and merged items it did not write and has not
/// reviewed, then the kinds of review the phase has none recorded for
/// once every item of it has merged, as `ris audit` lists them.
pub fn queue(l: &Loaded, seat: &AgentName, role: Role) -> Vec<String> {
    let follow_ups = || {
        l.state
            .follow_ups()
            .into_iter()
            .filter(|d| matches!(d.follow_up, FollowUp::Queued))
            .map(|d| d.id.to_string())
            .collect::<Vec<_>>()
    };
    match role {
        Role::Lead | Role::Builder => l
            .state
            .in_hand(seat)
            .map(|i| i.id.to_string())
            .chain(crate::status::claimable(l, role))
            .chain(follow_ups())
            .collect(),
        Role::Advisor => follow_ups(),
        Role::Auditor => to_review(l, seat)
            .into_iter()
            .chain(reviews_due(l))
            .collect(),
    }
}

/// The kinds of review the open phase waits for, each by its word: none
/// until every item of the phase has merged.
fn reviews_due(l: &Loaded) -> Vec<String> {
    crate::reviews::due(l)
        .into_iter()
        .map(|kind| crate::reviews::said(kind).to_owned())
        .collect()
}

/// The open phase's done and merged items `seat` did not write and has
/// not reviewed, in id order.
fn to_review(l: &Loaded, seat: &AgentName) -> Vec<String> {
    let Some(open) = l.state.open_phase().map(|p| p.id) else {
        return Vec::new();
    };
    l.state
        .items
        .values()
        .filter(|i| i.phase == Some(open))
        .filter(|i| matches!(i.state, ItemState::Done { .. } | ItemState::Merged { .. }))
        .filter(|i| i.author.as_ref() != Some(seat) && !i.audited_by.contains(seat))
        .map(|i| i.id.to_string())
        .chain(l.spot_check_due.map(|phase| phase.to_string()))
        .collect()
}

/// Where a seat's wait starts: the phase open and the seat's queue when
/// its run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Since {
    /// The phase the seat waits in; the wait ends when it is no longer
    /// the open one, even where another has opened since.
    pub phase: PhaseId,
    /// What was in the seat's queue (`queue`) when its run ended.
    pub queue: Vec<String>,
}

/// Where `seat`'s wait, in `role`, starts with the log as `l` holds it;
/// `None` when no phase is open.
pub fn since(l: &Loaded, seat: &AgentName, role: Role) -> Option<Since> {
    let phase = l.state.open_phase()?.id;
    Some(Since {
        phase,
        queue: queue(l, seat, role),
    })
}

/// What a waiting seat does next, at one look at the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Start the seat again: its queue holds something it did not hold
    /// when the wait started.
    Start,
    /// Go on waiting.
    Wait,
    /// Stop waiting, for the reason given.
    End(&'static str),
}

/// What `seat`, in `role`, waiting from `since`, does next with the log
/// as `l` holds it: stop when no phase is open, when the phase it waited
/// in is no longer the open one (closed, and perhaps another opened,
/// between two looks), when it is paused (as `ris down` does), or when
/// another run of it has started; start again when its queue holds
/// something that was not in it at `since`; and otherwise wait.
pub fn next(l: &Loaded, seat: &AgentName, role: Role, since: &Since) -> Next {
    let Some(open) = l.state.open_phase() else {
        return Next::End("no phase is open");
    };
    if open.id != since.phase {
        return Next::End("the phase it waited in closed");
    }
    if l.state.paused.contains(seat) {
        return Next::End("paused by the person");
    }
    if l.state.running.contains_key(seat) {
        return Next::End("another run of it started");
    }
    if queue(l, seat, role)
        .iter()
        .any(|id| !since.queue.contains(id))
    {
        return Next::Start;
    }
    Next::Wait
}

#[cfg(test)]
#[path = "tests/wait.rs"]
mod tests;
