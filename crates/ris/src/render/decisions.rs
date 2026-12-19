//! The Decisions view's document: every decision taken, in every phase,
//! the newest first, each with its case as `ris eli5 --json` gives it
//! ([`super::eli5_case`]), when it was taken and the phase open then;
//! the decisions sent back to be written again, each with its case;
//! and every phase the log has, for the window's page to read through
//! and narrow. Built from the loaded log alone.

use ris_core::event::{Event, Structure};
use ris_core::ids::PhaseId;
use ris_core::primitives::{Decision, DecisionClass, DecisionState};

use super::{eli5_case, phase_head};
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
    let open = phases_open(&l.log);
    schema::Decisions {
        line: line(taken.iter().map(|(_, d)| d.class)),
        decisions: taken
            .iter()
            .map(|(at, d)| {
                let case = eli5_case(l, d).1;
                schema::TakenDecision {
                    taken_at: l.event(*at).map_or(0, |e| e.at),
                    phase: open_at(&open, *at),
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
            .map(|d| eli5_case(l, d).1)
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

/// Where in `log` the open phase changes: the sequence number of each
/// event that opens or closes a phase, in order, with the phase open
/// from that event on (none after a close).
fn phases_open(log: &[Event]) -> Vec<(u64, Option<PhaseId>)> {
    log.iter()
        .filter_map(|e| match e.structure {
            Structure::PhaseOpened { phase } => Some((e.seq, Some(phase))),
            Structure::PhaseClosed { .. } => Some((e.seq, None)),
            _ => None,
        })
        .collect()
}

/// The phase open at the event `seq`, by the changes `open` lists
/// ([`phases_open`]); none before the first phase opens.
fn open_at(open: &[(u64, Option<PhaseId>)], seq: u64) -> Option<PhaseId> {
    let before = open.partition_point(|(at, _)| *at <= seq);
    before.checked_sub(1).and_then(|n| open[n].1)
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
