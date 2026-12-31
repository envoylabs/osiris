//! How the decisions put to the person stand against the standard for
//! writing one (`ris_core::standard`), as the log records it: which
//! queued decisions an auditor has still to read, which it failed, and
//! the figures of a phase by the seat that raised them.
//!
//! A decision counts here where a seat wrote it for the person: a
//! substantive one a seat raised. The person's own is held to no
//! standard, and a mechanical one is taken as it is raised. The aim the
//! figures are read against is that no decision reaches the person that
//! the auditor failed.

use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, AgentName, DecisionId};
use ris_core::primitives::{Decision, DecisionClass, Reading};
use ris_core::standard::ReaderPoint;

use crate::project::Loaded;
use crate::schema::metrics::DecisionsWritten;

/// The person's queue as far as a seat wrote it: the open substantive
/// decisions a seat raised, oldest first, each with the seat.
fn queued(l: &Loaded) -> impl Iterator<Item = (&Decision, &AgentName)> {
    l.state.queued_decisions().filter_map(|d| match &d.by {
        Actor::Agent(seat) => Some((d, seat)),
        Actor::Person => None,
    })
}

/// The queued decisions no auditor has read as they stand, each with
/// the seat that raised it: never read, with no case to read yet, or
/// with a case attached since the latest reading.
pub fn unread(l: &Loaded) -> Vec<(&Decision, &AgentName)> {
    queued(l).filter(|(d, _)| d.reading().is_none()).collect()
}

/// The queued decisions whose reading as they stand failed, each with
/// the seat that raised it and the reading.
pub fn failed(l: &Loaded) -> Vec<(&Decision, &AgentName, &Reading)> {
    queued(l)
        .filter_map(|(d, seat)| {
            d.reading()
                .filter(|read| !read.failed.is_empty())
                .map(|read| (d, seat, read))
        })
        .collect()
}

/// The decisions `seat`, an auditor, has to read now: the unread ones
/// another seat raised that have their case, each with its raiser.
pub fn to_read_by<'a>(l: &'a Loaded, seat: &AgentName) -> Vec<(&'a Decision, &'a AgentName)> {
    unread(l)
        .into_iter()
        .filter(|(d, raiser)| *raiser != seat && d.explained.is_some())
        .collect()
}

/// The figures of one phase, by the seat that raised: `during` is the
/// events written while the phase was open, and `log` the whole log,
/// where a decision's readings and cases are looked up, since they may
/// be written after the phase that raised it. A seat that raised none
/// and was refused none is absent.
pub fn by_seat(log: &[Event], during: &[&Event]) -> BTreeMap<AgentName, DecisionsWritten> {
    let raised = during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::DecisionRaised {
                decision,
                class: DecisionClass::Substantive,
                by: Actor::Agent(seat),
                ..
            } => Some((seat, *decision)),
            _ => None,
        })
        .into_group_map();
    let refused = during
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::DecisionRefused {
                by: Actor::Agent(seat),
                ..
            } => Some(seat),
            _ => None,
        })
        .counts();
    let seats: BTreeSet<&AgentName> = raised.keys().chain(refused.keys()).copied().collect();
    seats
        .into_iter()
        .map(|seat| {
            let decisions = raised.get(seat).map_or(&[][..], Vec::as_slice);
            let count =
                |is: &dyn Fn(DecisionId) -> bool| decisions.iter().filter(|d| is(**d)).count();
            (
                seat.clone(),
                DecisionsWritten {
                    raised: decisions.len(),
                    passed_first_reading: count(&|d| passed_first_reading(log, d)),
                    case_replaced: count(&|d| cases(log, d) > 1),
                    refused_at_raising: refused.get(seat).copied().unwrap_or(0),
                },
            )
        })
        .collect()
}

/// The figures of every seat together.
pub fn total<'a>(of_seats: impl IntoIterator<Item = &'a DecisionsWritten>) -> DecisionsWritten {
    of_seats
        .into_iter()
        .fold(DecisionsWritten::default(), |sum, seat| DecisionsWritten {
            raised: sum.raised + seat.raised,
            passed_first_reading: sum.passed_first_reading + seat.passed_first_reading,
            case_replaced: sum.case_replaced + seat.case_replaced,
            refused_at_raising: sum.refused_at_raising + seat.refused_at_raising,
        })
}

/// The first reading of `decision` in `log`, as the sequence number of
/// the event that records it and the points it failed; none where no
/// auditor has read it.
pub(crate) fn first_reading(log: &[Event], decision: DecisionId) -> Option<(u64, &[ReaderPoint])> {
    log.iter().find_map(|e| match &e.structure {
        Structure::DecisionRead {
            decision: d,
            failed,
            ..
        } if *d == decision => Some((e.seq, failed.as_slice())),
        _ => None,
    })
}

/// Whether the first reading of `decision` in `log` passed: false where
/// it failed, and where no auditor has read it.
fn passed_first_reading(log: &[Event], decision: DecisionId) -> bool {
    first_reading(log, decision).is_some_and(|(_, failed)| failed.is_empty())
}

/// How many times a case was attached to `decision` in `log`: more than
/// once where it was replaced, whether by its raiser attaching it again
/// or with the wording, after the person sent the decision back.
fn cases(log: &[Event], decision: DecisionId) -> usize {
    log.iter()
        .filter(|e| {
            matches!(
                &e.structure,
                Structure::DecisionExplained { decision: d, .. } if *d == decision
            )
        })
        .count()
}

/// The figures as one line, as `ris phase review` gives them.
pub fn line(figures: &DecisionsWritten) -> String {
    format!(
        "{} raised by seats, {} passed the auditor's reading at the first attempt, \
         {} had the case replaced, {} refused by ris at raising",
        figures.raised,
        figures.passed_first_reading,
        figures.case_replaced,
        figures.refused_at_raising
    )
}

#[cfg(test)]
#[path = "tests/standard.rs"]
mod tests;
