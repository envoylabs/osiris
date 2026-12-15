//! What a waiting seat decides, against a real store: a project of the
//! test's own, changed through the core's commands as the shell's would
//! change it. No test waits: each look is one call.

use std::path::PathBuf;

use ris_core::command::{Choice, Command, Tag};
use ris_core::ids::{Actor, AgentName, EvidenceId, Hash, ItemId};
use ris_core::primitives::DecisionClass;

use super::*;
use crate::project::Project;

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open. Not a git repository: nothing here asks git.
fn project(name: &str) -> Project {
    let dir: PathBuf = std::env::temp_dir().join(format!("ris-wait-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let mut p = Project::init(&dir, false).unwrap();
    let goal = p.text("goal", "the phase").unwrap();
    p.run(&Command::PhaseOpen {
        goal,
        move_on: false,
        branch: None,
    })
    .unwrap();
    p
}

fn add_item(p: &mut Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    p.run(&Command::ItemAdd {
        goal,
        checks: Vec::new(),
        depends_on: Vec::new(),
        tag: Tag::Open,
        carries: Vec::new(),
        reworks: None,
    })
    .unwrap();
}

fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

#[test]
fn a_seat_waits_after_a_run_that_finished_holding_nothing_while_a_phase_is_open() {
    for reason in ["nothing_left", "work_ready"] {
        assert!(waits_after(reason, true), "{reason}");
        assert!(!waits_after(reason, false), "{reason} with no phase open");
    }
    for reason in ["usage_limit", "setup_fault", "paused", "ended", "waiting"] {
        assert!(!waits_after(reason, true), "{reason}");
    }
}

#[test]
fn a_waiting_builder_starts_again_only_once_the_log_has_moved_and_there_is_an_item() {
    let mut p = project("builder");
    let rook = seat("rook");
    let since = p.load().unwrap().state.len;
    assert_eq!(
        next(&p.load().unwrap(), &rook, Role::Builder, since),
        Next::Wait
    );

    add_item(&mut p, "the work");
    let l = p.load().unwrap();
    assert_eq!(queue(&l, &rook, Role::Builder), vec!["I-1".to_owned()]);
    assert_eq!(next(&l, &rook, Role::Builder, since), Next::Start);
    // The same queue with no move since: not started in a loop.
    assert_eq!(next(&l, &rook, Role::Builder, l.state.len), Next::Wait);
    // An auditor has nothing in an item that is only ready.
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, since), Next::Wait);
}

#[test]
fn a_waiting_auditor_starts_again_for_a_done_item_it_did_not_write_and_has_not_reviewed() {
    let mut p = project("auditor");
    add_item(&mut p, "the work");
    let since = p.load().unwrap().state.len;
    let item = ItemId(1);
    p.run(&Command::Claim {
        item,
        agent: seat("rook"),
    })
    .unwrap();
    // The core asks for evidence and does not read it.
    p.run(&Command::Done {
        item,
        by: seat("rook"),
        evidence: vec![EvidenceId(Hash([1; 32]))],
    })
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        queue(&l, &seat("wren"), Role::Auditor),
        vec!["I-1".to_owned()]
    );
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, since), Next::Start);
    // Its author does not review it.
    assert!(queue(&l, &seat("rook"), Role::Auditor).is_empty());

    p.run(&Command::Audit {
        item,
        by: seat("wren"),
    })
    .unwrap();
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("wren"), Role::Auditor).is_empty());
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, since), Next::Wait);
}

#[test]
fn a_taken_decision_no_seat_follows_up_is_work_for_every_role_but_the_auditor() {
    let mut p = project("follow-up");
    let since = p.load().unwrap().state.len;
    let question = p.text("question", "which way").unwrap();
    let options = vec![
        p.text("option", "a").unwrap(),
        p.text("option", "b").unwrap(),
    ];
    let rationale = p.text("rationale", "because").unwrap();
    p.run(&Command::DecisionRaise {
        by: Actor::Agent(seat("kite")),
        about: None,
        class: DecisionClass::Substantive,
        question,
        options,
        recommended: 0,
        rationale: rationale.clone(),
    })
    .unwrap();
    // Open, it is the person's and nobody's work yet.
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("kite"), Role::Advisor).is_empty());

    let id = l.state.decisions.keys().next().copied().unwrap();
    p.run(&Command::Decide {
        decision: id,
        by: Actor::Person,
        chosen: Choice::Option(0),
        rationale,
    })
    .unwrap();
    let l = p.load().unwrap();
    let d = vec![id.to_string()];
    assert_eq!(queue(&l, &seat("kite"), Role::Advisor), d);
    assert_eq!(queue(&l, &seat("heron"), Role::Lead), d);
    assert_eq!(queue(&l, &seat("rook"), Role::Builder), d);
    assert!(queue(&l, &seat("wren"), Role::Auditor).is_empty());
    assert_eq!(next(&l, &seat("kite"), Role::Advisor, since), Next::Start);

    // Held by a seat, it is no longer waiting for one.
    p.run(&Command::FollowUpTake {
        decision: id,
        by: Actor::Agent(seat("heron")),
    })
    .unwrap();
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("kite"), Role::Advisor).is_empty());
}

#[test]
fn a_wait_ends_when_the_seat_is_paused_runs_again_or_the_phase_closes() {
    let mut p = project("ends");
    add_item(&mut p, "the work");
    let rook = seat("rook");

    let runner = p.text("runner", "claude").unwrap();
    p.run(&Command::RunStart {
        seat: rook.clone(),
        actor: Actor::Person,
        runner,
        model: None,
        reasoning: None,
    })
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, 0),
        Next::End("another run of it started")
    );
    p.run(&Command::RunStop {
        seat: rook.clone(),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
    })
    .unwrap();

    p.run(&Command::Pause {
        seats: vec![rook.clone()],
        actor: Actor::Person,
    })
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, 0),
        Next::End("paused by the person")
    );

    p.run(&Command::PhaseClose).unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, 0),
        Next::End("no phase is open")
    );
}
