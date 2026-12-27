//! The Decisions view's document: the decisions waiting to be taken,
//! in the order raised, each with its case as `ris eli5 --json` gives
//! it ([`super::case`]), when it was raised, the phase open then and
//! the commands that answer it; every decision taken, in every phase,
//! the newest first, each with its case, when it was taken and the
//! phase open then;
//! the decisions sent back to be written again, each with its case;
//! the open requests to retire an item, apart from the decisions, with
//! the commands that answer one;
//! and every phase the log has, for the window's page to read through
//! and narrow. Built from the loaded log alone.

use itertools::Itertools;
use ris_core::primitives::{Decision, DecisionClass, DecisionState};

use super::{answer_commands, case, phase_head};
use crate::project::{Loaded, phase_of_each};
use crate::schema;

/// The decisions waiting and taken as `l` has them, built at `built_at`
/// (milliseconds since the Unix epoch). No look has failed for a
/// document just built.
pub fn decisions(l: &Loaded, built_at: u64) -> schema::Decisions {
    let taken: Vec<(u64, &Decision)> = l
        .state
        .decisions
        .values()
        .filter_map(|d| match d.state {
            DecisionState::Taken { at, .. } => Some((at, d)),
            _ => None,
        })
        .sorted_by_key(|(at, _)| std::cmp::Reverse(*at))
        .collect();
    let phase_of = phase_of_each(&l.log);
    let waiting: Vec<schema::WaitingDecision> = l
        .state
        .queued_decisions()
        .map(|d| {
            let case = case(l, d);
            schema::WaitingDecision {
                raised_at: l.event(d.at).map_or(0, |e| e.at),
                phase: phase_of.get(&d.at).copied(),
                decision: case.decision,
                explanation: case.explanation,
                answers: answer_commands(&d.id.to_string()).into(),
            }
        })
        .collect();
    let follow_ups = l.state.follow_ups().len();
    let retire_requests = super::retire::open(l);
    schema::Decisions {
        line: line(
            waiting.len(),
            taken.iter().map(|(_, d)| d.class),
            follow_ups,
        ),
        waiting,
        follow_ups,
        decisions: taken
            .iter()
            .map(|(at, d)| {
                let case = case(l, d);
                schema::TakenDecision {
                    taken_at: l.event(*at).map_or(0, |e| e.at),
                    phase: phase_of.get(at).copied(),
                    decision: case.decision,
                    explanation: case.explanation,
                }
            })
            .collect(),
        sent_back: l
            .state
            .decisions
            .values()
            .filter(|d| matches!(d.state, DecisionState::SentBack { .. }))
            .map(|d| case(l, d))
            .collect(),
        retire_line: super::retire::waiting(&retire_requests).unwrap_or_default(),
        retire_requests,
        retire_answers: super::retire::ANSWERS.to_owned(),
        phases: l
            .state
            .phases
            .values()
            .rev()
            .map(|p| phase_head(l, p))
            .collect(),
        built_at,
        stale_after_seconds: crate::progress::STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// What the view says at its top, a count of each of its lists: how
/// many decisions are `waiting` to be taken, then how many have been
/// taken, of `classes`, and how many of each class; and where any do,
/// how many taken decisions wait for a follow-up (`follow_ups`).
fn line(waiting: usize, classes: impl Iterator<Item = DecisionClass>, follow_ups: usize) -> String {
    let (substantive, mechanical) = classes.fold((0, 0), |(s, m), c| match c {
        DecisionClass::Substantive => (s + 1, m),
        DecisionClass::Mechanical => (s, m + 1),
    });
    let waits = match waiting {
        0 => "no decisions waiting to be taken".to_owned(),
        n => format!("{n} decision(s) waiting to be taken, the oldest first"),
    };
    let taken = match substantive + mechanical {
        0 => "no decisions taken yet".to_owned(),
        n => format!(
            "{n} decision(s) taken, the newest first: {substantive} substantive, {mechanical} mechanical"
        ),
    };
    let following = match follow_ups {
        0 => String::new(),
        n => format!("; {}", super::follow_ups_waiting(n)),
    };
    format!("{waits}; {taken}{following}")
}
