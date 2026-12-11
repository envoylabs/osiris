//! The Decisions view's document: every decision taken, in every phase,
//! the newest first, each with its case as `ris eli5 --json` gives it
//! ([`super::eli5_case`]) and when it was taken, for the window's page
//! to read through. Built from the loaded log alone.

use ris_core::primitives::{Decision, DecisionClass, DecisionState};

use super::eli5_case;
use crate::project::Loaded;
use crate::schema;

/// The decisions taken as `l` has them, built at `built_at`
/// (milliseconds since the Unix epoch). No look has failed for a
/// document just built.
pub fn decisions(l: &Loaded, built_at: u64) -> schema::Decisions {
    let mut taken: Vec<(u64, &Decision)> = l
        .state
        .decisions
        .values()
        .filter_map(|d| match d.state {
            DecisionState::Taken { at, .. } => Some((at, d)),
            _ => None,
        })
        .collect();
    taken.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    schema::Decisions {
        line: line(taken.iter().map(|(_, d)| d.class)),
        decisions: taken
            .iter()
            .map(|(at, d)| {
                let case = eli5_case(l, d).1;
                schema::TakenDecision {
                    taken_at: l.event(*at).map_or(0, |e| e.at),
                    decision: case.decision,
                    explanation: case.explanation,
                }
            })
            .collect(),
        built_at,
        stale_after_seconds: crate::progress::STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// What the view says at its top: how many decisions have been taken,
/// of `classes`, and how many of each class.
fn line(classes: impl Iterator<Item = DecisionClass>) -> String {
    let (mut substantive, mut mechanical) = (0, 0);
    for c in classes {
        match c {
            DecisionClass::Substantive => substantive += 1,
            DecisionClass::Mechanical => mechanical += 1,
        }
    }
    match substantive + mechanical {
        0 => "no decisions taken yet".to_owned(),
        n => format!(
            "{n} decision(s) taken, the newest first: {substantive} substantive, {mechanical} mechanical"
        ),
    }
}
