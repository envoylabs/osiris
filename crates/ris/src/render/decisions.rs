//! The Decisions view's document: every decision taken, in every phase,
//! the newest first, each with its case as `ris eli5 --json` gives it
//! ([`super::case`]), when it was taken and the phase open then;
//! the decisions sent back to be written again, each with its case;
//! and every phase the log has, for the window's page to read through
//! and narrow. Built from the loaded log alone.

use itertools::Itertools;
use ris_core::primitives::{Decision, DecisionClass, DecisionState};

use super::{case, phase_head};
use crate::project::{Loaded, phase_of_each};
use crate::schema;

/// The decisions taken as `l` has them, built at `built_at`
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
    schema::Decisions {
        line: line(taken.iter().map(|(_, d)| d.class)),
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

/// What the view says at its top: how many decisions have been taken,
/// of `classes`, and how many of each class.
fn line(classes: impl Iterator<Item = DecisionClass>) -> String {
    let (substantive, mechanical) = classes.fold((0, 0), |(s, m), c| match c {
        DecisionClass::Substantive => (s + 1, m),
        DecisionClass::Mechanical => (s, m + 1),
    });
    match substantive + mechanical {
        0 => "no decisions taken yet".to_owned(),
        n => format!(
            "{n} decision(s) taken, the newest first: {substantive} substantive, {mechanical} mechanical"
        ),
    }
}
