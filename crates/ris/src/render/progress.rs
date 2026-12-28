//! The progress page's document: the progress of the work as one
//! object, for a page to draw. The open phase and its state, its items,
//! the seats, the decisions waiting for the person, failed checks and
//! the latest events. Where `ris summary --json` carries a part too,
//! the same type and the same function build it, so the page and the
//! command cannot disagree.

use std::cmp::Reverse;

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{Actor, AgentName, DecisionId, ItemId};
use ris_core::primitives::{Item, ItemState, MessageKind};

use super::{
    Scope, about_words, blocker_id, class_name, decision_json, decisions_about, message_json,
    messages_about, next_phase, next_phase_json, phase_head, phase_state, shown_state,
};
use crate::project::Loaded;
use crate::schema;

/// The most characters of an item's goal the document carries.
pub const GOAL_START: usize = 120;

/// The most events the document carries.
pub const PROGRESS_EVENTS: usize = 30;

/// The progress of the work, for the progress page. `running`, `seats`
/// and `reviewed` are what `ris summary` is given: which seats' agents
/// are running now and what their runs say, read by the caller, and
/// whether the person's review stands at the tip of the phase's work.
/// `after_merge` is where each check that runs after merges stands on
/// that tip (`crate::status::after_merge`), and `supervisor` where the
/// supervisor stands (`crate::status::supervisor`), as `ris status`
/// gives it. `built_at` is the caller's clock, in milliseconds since the
/// Unix epoch.
///
/// With no phase open, the phase and its state are null and the items
/// empty, and the phase the next `ris phase open` opens is given with
/// what is tagged for it. The seats, the decisions and the events are
/// there either way. No look has failed for a document just built.
pub fn progress(
    l: &Loaded,
    running: &[AgentName],
    seats: Vec<schema::SummarySeat>,
    reviewed: bool,
    after_merge: &[schema::AfterMergeCheck],
    supervisor: &crate::status::Supervisor,
    built_at: u64,
) -> schema::Progress {
    let open = l.state.open_phase();
    let scope = open_scope(l);
    let items = listed(l, scope);
    schema::Progress {
        phase: open.map(|p| phase_head(l, p)),
        phase_state: phase_state(
            l,
            running,
            super::follower_running(&seats),
            reviewed,
            after_merge,
        ),
        next_phase: next_phase(l).map(|(phase, items)| next_phase_json(l, phase, &items)),
        items: items.iter().map(|i| progress_item(l, i)).collect(),
        graph: crate::graph::Graph::of_scope(l, scope).json(l),
        seats,
        supervisor: crate::status::supervisor_mark(supervisor),
        decisions: l
            .state
            .queued_decisions()
            .map(|d| decision_json(l, d))
            .collect(),
        failed_checks: failed_runs(l),
        events: l
            .log
            .iter()
            .rev()
            .filter_map(|e| progress_event(l, e))
            .take(PROGRESS_EVENTS)
            .collect(),
        built_at,
        stale_after_seconds: crate::progress::STALE_AFTER.as_secs(),
        look_error: None,
        config_unreadable: false,
    }
}

/// The progress page's template: the script that asks the window for
/// each later document goes in at `/*FOLLOW*/`, what the views share
/// (`super::work::SHARED`) at `/*SHARED*/`, the colours of the states
/// at `/*STATES*/`, and the first document at `/*DATA*/`.
pub(super) const PAGE: &str = include_str!("../../assets/progress.html");

/// The progress page, self-contained, with `doc` as its first document.
/// The page draws it, and every later document given to its
/// `showProgress` function, the same way; in the window, it asks for
/// each later one (`crate::follow`).
pub fn progress_page(doc: &schema::Progress) -> String {
    embed(&super::document(doc))
}

/// The page with the states' colours, the following script, what the
/// views share and `doc` written in: the document last, so no text in it is taken for
/// another's place; the document whole, in a script element
/// (`super::in_script`).
fn embed(doc: &serde_json::Value) -> String {
    PAGE.replacen("/*STATES*/", super::state_style::STATES, 1)
        .replacen("/*FOLLOW*/", crate::follow::SCRIPT, 1)
        .replacen("/*SHARED*/", super::work::SHARED, 1)
        .replacen("/*DATA*/", &super::in_script(doc), 1)
}

/// An item as the page lists it: the start of its goal, its state as
/// the summary shows it, the seat on it and what it waits on.
fn progress_item(l: &Loaded, i: &Item) -> schema::ProgressItem {
    let seat = match &i.state {
        ItemState::Claimed { agent } => Some(agent.clone()),
        ItemState::Done { .. } | ItemState::Merged { .. } => i.author.clone(),
        _ => None,
    };
    schema::ProgressItem {
        id: i.id,
        goal_start: goal_start(l.text(i.at, "goal")),
        state: shown_state(l, i),
        seat,
        waits_on: waits_on(l, i),
        audited_by: i.audited_by.clone(),
        decisions: decisions_about(l, i.id)
            .into_iter()
            .map(|d| decision_json(l, d))
            .collect(),
        messages: messages_about(l, i.id, &Actor::Person)
            .into_iter()
            .map(|m| message_json(l, m))
            .collect(),
    }
}

/// What an item waits on, by id: for a blocked item, the decisions,
/// items and person actions it is set aside on; for a ready one, its
/// dependencies not yet merged; nothing for any other.
pub(super) fn waits_on(l: &Loaded, i: &Item) -> Vec<String> {
    match &i.state {
        ItemState::Blocked { on } => on.iter().map(blocker_id).collect(),
        ItemState::Ready => l
            .state
            .unlanded_dependencies(i)
            .iter()
            .map(ToString::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// The start of a goal: its first sentence, which ends at the first
/// full stop followed by white space, or the whole goal when it has
/// none; cut at [`GOAL_START`] characters, ending in `…` when cut.
pub(crate) fn goal_start(goal: &str) -> String {
    let end = goal
        .char_indices()
        .find(|&(n, c)| c == '.' && goal[n + 1..].starts_with(char::is_whitespace))
        .map_or(goal.len(), |(n, _)| n + 1);
    crate::graph::cut(goal[..end].trim(), GOAL_START)
}

/// The items of `scope` the document lists: those neither superseded
/// nor retired.
fn listed(l: &Loaded, scope: Scope) -> Vec<&Item> {
    l.state
        .items
        .values()
        .filter(|i| scope.item(i) && !i.state.is_withdrawn())
        .collect()
}

/// What the document of `l` covers: the open phase alone, and nothing
/// with no phase open.
fn open_scope(l: &Loaded) -> Scope {
    Scope::Open(l.state.open_phase().map(|p| p.id))
}

/// The failed runs the document of `l` lists ([`progress`]'s
/// `failed_checks`): those of the items it lists. The window keeps the
/// evidence of each (`crate::records`).
pub fn failed_runs(l: &Loaded) -> Vec<schema::FailedRun> {
    failed_checks(l, &listed(l, open_scope(l)))
}

/// Every failed run of a check on `items`, newest first, each saying
/// whether a later run of the same check on the same item passed.
fn failed_checks(l: &Loaded, items: &[&Item]) -> Vec<schema::FailedRun> {
    items
        .iter()
        .flat_map(|i| {
            i.check_runs
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.passed)
                .map(move |(n, r)| {
                    let run = schema::FailedRun {
                        item: i.id,
                        check: r.check.clone(),
                        evidence: r.evidence,
                        at: l.event(r.at).map_or(0, |e| e.at),
                        passed_since: i.check_runs[n + 1..]
                            .iter()
                            .any(|later| later.passed && later.check == r.check),
                    };
                    (r.at, run)
                })
        })
        .sorted_by_key(|(seq, _)| Reverse(*seq))
        .map(|(_, run)| run)
        .collect()
}

/// An event as the page lists it, when it is one the page shows: a
/// claim, a merge, a finding, a decision raised or taken, or a seat
/// starting or stopping. `None` for any other.
fn progress_event(l: &Loaded, e: &Event) -> Option<schema::ProgressEvent> {
    let event = |kind,
                 by: Option<Actor>,
                 item: Option<ItemId>,
                 decision: Option<DecisionId>,
                 line: String| schema::ProgressEvent {
        seq: e.seq,
        at: e.at,
        kind,
        by,
        item,
        decision,
        line,
    };
    let seat = |s: &AgentName| Some(Actor::Agent(s.clone()));
    Some(match &e.structure {
        Structure::ItemClaimed { item, agent } => event(
            "claim",
            seat(agent),
            Some(*item),
            None,
            format!("{agent} claimed {item}"),
        ),
        Structure::ItemMerged { item, .. } => {
            let author = l.state.items.get(item).and_then(|i| i.author.clone());
            let line = match &author {
                Some(a) => format!("{a} merged {item}"),
                None => format!("{item} merged"),
            };
            event("merge", author.map(Actor::Agent), Some(*item), None, line)
        }
        Structure::MessageSent {
            from,
            to,
            kind: MessageKind::Finding,
            about,
            ..
        } => event(
            "finding",
            Some(from.clone()),
            *about,
            None,
            format!("{} sent {to} a finding{}", who(from), about_words(*about)),
        ),
        Structure::DecisionRaised {
            decision,
            class,
            by,
            about,
            ..
        } => event(
            "decision_raised",
            Some(by.clone()),
            *about,
            Some(*decision),
            format!(
                "{} raised {decision} ({}){}",
                who(by),
                class_name(*class),
                about_words(*about)
            ),
        ),
        Structure::DecisionTaken {
            decision,
            by,
            chosen,
        } => {
            let d = l.state.decisions.get(decision);
            let answer = match d {
                Some(d) if d.is_own_answer(*chosen) => "an answer of their own".to_owned(),
                _ => format!("option {chosen}"),
            };
            event(
                "decision_taken",
                Some(by.clone()),
                d.and_then(|d| d.about),
                Some(*decision),
                format!("{} took {decision}: {answer}", who(by)),
            )
        }
        Structure::RunStarted { seat: s, .. } => {
            event("seat_started", seat(s), None, None, format!("{s} started"))
        }
        Structure::RunStopped { seat: s, .. } => {
            event("seat_stopped", seat(s), None, None, format!("{s} stopped"))
        }
        _ => return None,
    })
}

/// Who did something, as an event's line gives them: the seat, or the
/// person.
fn who(actor: &Actor) -> String {
    match actor {
        Actor::Person => "the person".to_owned(),
        Actor::Agent(seat) => seat.to_string(),
    }
}

#[cfg(test)]
#[path = "tests/progress.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/progress_page.rs"]
mod page_tests;

#[cfg(test)]
#[path = "tests/progress_doc.rs"]
mod doc_tests;
