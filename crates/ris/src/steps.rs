//! What the person had to do in each phase, counted by kind, and how
//! each decision put to the person was answered. Read from the log
//! alone; nothing is recorded here.
//!
//! An event counts in the phase that was open when it was written: a
//! phase's opening and close count in it, and an event written while no
//! phase is open counts in none.
//!
//! The person's steps are of four kinds ([`StepKind`]), and [`step`] is
//! the one table of which event is which. The process and decisions are
//! what the working model asks of the person; corrections to the plan
//! and unsticking are work the harness or the plan left to the person,
//! the numbers to bring down.

use std::collections::{BTreeMap, BTreeSet};

use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, AgentName, DecisionId, PhaseId};

/// A kind of step of the person's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Opening the phase, starting a seat for the first time in it, the
    /// review, the close.
    Process,
    /// Taking a decision.
    Decision,
    /// Superseding or retiring an item, bringing one into the open
    /// phase, moving one between phases.
    Correction,
    /// Starting a seat again in a phase it has already run in, pausing
    /// or resuming a seat, releasing an item a seat holds, changing a
    /// seat's binding or an allow list, marking a person action done.
    Unsticking,
}

/// How a decision the person took was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The recommended option.
    Recommended,
    /// Another of the options offered.
    OtherOffered,
    /// An answer of the person's own: the options offered missed what
    /// the person wanted.
    OwnAnswer,
}

/// One phase's counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The person's steps, by kind; a kind with none is absent.
    pub steps: BTreeMap<StepKind, u64>,
    /// The decisions the person took, by how each was answered; a class
    /// with none is absent.
    pub answers: BTreeMap<Answer, u64>,
}

/// The kind of step `event` is, where it is a step of the person's:
/// the one table. `started_before` says whether the seat a
/// `RunStarted` names has already been started in this phase. An event
/// that a seat or the person may cause counts only where it names the
/// person as its cause, so one written before it named its cause, and
/// one an advisor or a seat caused, is not counted.
pub fn step(event: &Structure, started_before: bool) -> Option<StepKind> {
    let person = |by: &Option<Actor>| *by == Some(Actor::Person);
    Some(match event {
        Structure::PhaseOpened { .. }
        | Structure::PhaseReviewed { .. }
        | Structure::PhaseClosed { .. } => StepKind::Process,
        Structure::RunStarted { .. } if started_before => StepKind::Unsticking,
        Structure::RunStarted { .. } => StepKind::Process,
        Structure::DecisionTaken {
            by: Actor::Person, ..
        } => StepKind::Decision,
        Structure::ItemSuperseded { .. } | Structure::ItemsRetired { .. } => StepKind::Correction,
        Structure::ItemScoped { by, .. } if person(by) => StepKind::Correction,
        Structure::SeatPaused { .. }
        | Structure::SeatResumed { .. }
        | Structure::ConfigChanged { .. }
        | Structure::ActionDone { .. } => StepKind::Unsticking,
        Structure::ItemReady { by, .. } if person(by) => StepKind::Unsticking,
        _ => return None,
    })
}

/// How a decision with `options` offered and `recommended` among them
/// was answered by choosing `chosen`, where an answer of the person's
/// own is recorded as the option after the offered ones.
pub fn answer(options: usize, recommended: usize, chosen: usize) -> Answer {
    if chosen >= options {
        Answer::OwnAnswer
    } else if chosen == recommended {
        Answer::Recommended
    } else {
        Answer::OtherOffered
    }
}

/// Each phase's counts, from the whole log in order. A phase with no
/// step of the person's and no decision taken is absent.
pub fn count(log: &[Event]) -> BTreeMap<PhaseId, Counts> {
    let mut out: BTreeMap<PhaseId, Counts> = BTreeMap::new();
    let mut open: Option<PhaseId> = None;
    let mut started: BTreeSet<AgentName> = BTreeSet::new();
    let mut offered: BTreeMap<DecisionId, (usize, usize)> = BTreeMap::new();
    for e in log {
        let s = &e.structure;
        if let Structure::PhaseOpened { phase } = s {
            open = Some(*phase);
            started.clear();
        }
        if let Structure::DecisionRaised {
            decision,
            options,
            recommended,
            ..
        } = s
        {
            offered.insert(*decision, (*options, *recommended));
        }
        let before = match s {
            Structure::RunStarted { seat } => !started.insert(seat.clone()),
            _ => false,
        };
        if let Some(phase) = open {
            let counts = out.entry(phase).or_default();
            if let Some(kind) = step(s, before) {
                *counts.steps.entry(kind).or_default() += 1;
            }
            if let Structure::DecisionTaken {
                decision,
                by: Actor::Person,
                chosen,
            } = s
                && let Some((options, recommended)) = offered.get(decision)
            {
                *counts
                    .answers
                    .entry(answer(*options, *recommended, *chosen))
                    .or_default() += 1;
            }
        }
        if let Structure::PhaseClosed { .. } = s {
            open = None;
        }
    }
    out.retain(|_, c| !c.steps.is_empty() || !c.answers.is_empty());
    out
}

#[cfg(test)]
#[path = "tests/steps.rs"]
mod tests;
