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
//! the numbers to bring down. Pausing every seat before a phase closes
//! and resuming them in the next phase are steps the working model
//! takes, not interventions, so they are not counted at all.
//!
//! `ris metrics` gives a phase's steps by kind.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use itertools::Itertools;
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
    /// or resuming seats (one step a command, however many seats it
    /// names, and none for pausing seats that stay paused across a
    /// phase's close or for resuming them after it), releasing an item a
    /// seat holds, changing a seat's binding or an allow list, marking a
    /// person action done, sending a decision back as unclear.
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
        Structure::RunStarted { by, .. } if person(by) && started_before => StepKind::Unsticking,
        Structure::RunStarted { by, .. } if person(by) => StepKind::Process,
        Structure::DecisionTaken {
            by: Actor::Person, ..
        } => StepKind::Decision,
        Structure::ItemSuperseded { .. } | Structure::ItemsRetired { .. } => StepKind::Correction,
        Structure::ItemScoped { by, .. } if person(by) => StepKind::Correction,
        Structure::SeatPaused { .. }
        | Structure::SeatResumed { .. }
        | Structure::ConfigChanged { .. }
        | Structure::ActionDone { .. }
        | Structure::DecisionSentBack { .. } => StepKind::Unsticking,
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

/// Whether `e` was written by the same command as `prev`, the event
/// before it, where that command writes one event a seat: pausing or
/// resuming seats, which is one step however many seats it names. One
/// command's events are sealed with one reading of the clock and
/// appended together (`Project::run`), so they stand next to one another
/// with the same `at`. An event whose time is unknown (`at` 0, upgraded
/// from format version 1) is taken as a command of its own.
fn same_command(prev: Option<&Event>, e: &Event) -> bool {
    let one_a_seat = |s: &Structure| {
        matches!(
            s,
            Structure::SeatPaused { .. } | Structure::SeatResumed { .. }
        )
    };
    prev.is_some_and(|p| {
        e.at != 0
            && p.at == e.at
            && one_a_seat(&e.structure)
            && std::mem::discriminant(&p.structure) == std::mem::discriminant(&e.structure)
    })
}

/// What [`around_closes`] has found, event by event.
#[derive(Clone, Debug, Default)]
struct Bracket {
    /// The seats paused now, each with the index of the event that
    /// paused it.
    paused: BTreeMap<AgentName, usize>,
    /// The seats that were still paused when a phase closed and have not
    /// been resumed since.
    carried: BTreeSet<AgentName>,
    /// The indices of the pause and resume events that stand around a
    /// close.
    found: BTreeSet<usize>,
}

/// The indices in `log` of the pause and resume events that stand around
/// a phase's close: a seat's pause still in force when a phase closes,
/// and the resume, after that close, of a seat so paused. Closing a phase
/// as the quickstart closes one (`ris down`, then `ris phase close`) and
/// opening the next (`ris up`) writes them, and no seat was stuck.
fn around_closes(log: &[Event]) -> BTreeSet<usize> {
    let without = |set: &BTreeSet<AgentName>, seat: &AgentName| -> BTreeSet<AgentName> {
        set.iter().filter(|s| *s != seat).cloned().collect()
    };
    log.iter()
        .enumerate()
        .fold(Bracket::default(), |b, (i, e)| match &e.structure {
            Structure::SeatPaused { seat, .. } => Bracket {
                paused: b
                    .paused
                    .iter()
                    .filter(|(s, _)| *s != seat)
                    .map(|(s, at)| (s.clone(), *at))
                    .chain(std::iter::once((seat.clone(), i)))
                    .collect(),
                carried: without(&b.carried, seat),
                found: b.found,
            },
            Structure::SeatResumed { seat } => Bracket {
                paused: b
                    .paused
                    .iter()
                    .filter(|(s, _)| *s != seat)
                    .map(|(s, at)| (s.clone(), *at))
                    .collect(),
                carried: without(&b.carried, seat),
                found: if b.carried.contains(seat) {
                    b.found.iter().copied().chain(std::iter::once(i)).collect()
                } else {
                    b.found
                },
            },
            Structure::PhaseClosed { .. } => Bracket {
                carried: b.carried.iter().chain(b.paused.keys()).cloned().collect(),
                found: b.found.iter().chain(b.paused.values()).copied().collect(),
                paused: b.paused,
            },
            _ => b,
        })
        .found
}

/// The indices in `log` of the first events of the commands that are not
/// counted: a command each of whose events stands around a close
/// ([`around_closes`]). A command that pauses a seat that stays paused
/// across the close and one that is resumed before it is counted, as the
/// second seat's pause was a step.
fn not_counted(log: &[Event]) -> BTreeSet<usize> {
    let around = around_closes(log);
    let firsts: Vec<usize> = (0..log.len())
        .filter(|&i| !same_command(i.checked_sub(1).map(|j| &log[j]), &log[i]))
        .collect();
    firsts
        .iter()
        .zip(
            firsts
                .iter()
                .skip(1)
                .copied()
                .chain(std::iter::once(log.len())),
        )
        .filter(|&(&first, end)| (first..end).all(|i| around.contains(&i)))
        .map(|(&first, _)| first)
        .collect()
}

/// Each phase's counts, from the whole log in order. A phase with no
/// step of the person's and no decision taken is absent. A step counts
/// once for the command that took it ([`same_command`]), and the pause
/// before a close and the resume after it ([`not_counted`]) not at all.
pub fn count(log: &[Event]) -> BTreeMap<PhaseId, Counts> {
    let skipped = not_counted(log);
    // What a decision offers is what it was raised with, or written with
    // again after the person sent it back: each such event, in order.
    let worded: HashMap<DecisionId, Vec<(usize, Offer)>> = log
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.structure {
            Structure::DecisionRaised {
                decision,
                options,
                recommended,
                ..
            }
            | Structure::DecisionRewritten {
                decision,
                options,
                recommended,
                ..
            } => Some((*decision, (i, (*options, *recommended)))),
            _ => None,
        })
        .into_group_map();
    let offered = &|decision: &DecisionId, at: usize| {
        let each = worded.get(decision)?;
        each.iter().rev().find(|(i, _)| *i < at).map(|(_, o)| *o)
    };
    let skipped = &skipped;
    let counted: Vec<(PhaseId, Counted)> = phase_spans(log)
        .into_iter()
        .flat_map(|(phase, span)| {
            // A seat's first start in the phase; a later one is a start
            // again.
            let firsts: BTreeSet<usize> = span
                .clone()
                .filter_map(|i| match &log[i].structure {
                    Structure::RunStarted { seat, .. } => Some((i, seat)),
                    _ => None,
                })
                .unique_by(|(_, seat)| *seat)
                .map(|(i, _)| i)
                .collect();
            span.flat_map(move |i| {
                let e = &log[i];
                let prev = i.checked_sub(1).map(|j| &log[j]);
                let before =
                    matches!(e.structure, Structure::RunStarted { .. }) && !firsts.contains(&i);
                let stepped = step(&e.structure, before)
                    .filter(|_| !same_command(prev, e) && !skipped.contains(&i))
                    .map(Counted::Step);
                let answered = match &e.structure {
                    Structure::DecisionTaken {
                        decision,
                        by: Actor::Person,
                        chosen,
                    } => offered(decision, i).map(|(options, recommended)| {
                        Counted::Answer(answer(options, recommended, *chosen))
                    }),
                    _ => None,
                };
                stepped.into_iter().chain(answered).map(move |c| (phase, c))
            })
            .collect::<Vec<_>>()
        })
        .collect();
    counted
        .into_iter()
        .into_group_map()
        .into_iter()
        .map(|(phase, each)| {
            let steps = each
                .iter()
                .filter_map(|c| match c {
                    Counted::Step(kind) => Some(*kind),
                    Counted::Answer(_) => None,
                })
                .sorted()
                .dedup_with_count()
                .map(|(n, kind)| (kind, n as u64))
                .collect();
            let answers = each
                .iter()
                .filter_map(|c| match c {
                    Counted::Answer(a) => Some(*a),
                    Counted::Step(_) => None,
                })
                .sorted()
                .dedup_with_count()
                .map(|(n, a)| (a, n as u64))
                .collect();
            (phase, Counts { steps, answers })
        })
        .collect()
}

/// What a decision offers: how many options, and which is recommended.
type Offer = (usize, usize);

/// One thing counted for a phase: a step of the person's, or a decision
/// the person took, by how it was answered.
#[derive(Clone, Copy)]
enum Counted {
    Step(StepKind),
    Answer(Answer),
}

/// Each phase opened in `log`, with the events it was open for: from its
/// opening to its closing, or to the event before another phase opens,
/// or to the end of the log.
fn phase_spans(log: &[Event]) -> Vec<(PhaseId, std::ops::Range<usize>)> {
    log.iter()
        .enumerate()
        .filter_map(|(o, e)| match &e.structure {
            Structure::PhaseOpened { phase } => {
                let end = log[o + 1..]
                    .iter()
                    .position(|later| {
                        matches!(
                            later.structure,
                            Structure::PhaseClosed { .. } | Structure::PhaseOpened { .. }
                        )
                    })
                    .map_or(log.len(), |k| {
                        let at = o + 1 + k;
                        match log[at].structure {
                            Structure::PhaseClosed { .. } => at + 1,
                            _ => at,
                        }
                    });
                Some((*phase, o..end))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/steps.rs"]
mod tests;
