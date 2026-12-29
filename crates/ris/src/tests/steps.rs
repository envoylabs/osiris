use ris_core::command::{Choice, Command, Tag, apply};
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{ConfigCommand, DecisionClass, StopAt};
use ris_core::state::State;

use super::*;
use crate::project::Loaded;
use crate::written::{add, loaded, open, seat, text as t};

/// A substantive decision raised by `by`, of three options,
/// recommending the second.
fn raise(by: Actor) -> Command {
    Command::DecisionRaise {
        by,
        about: None,
        class: DecisionClass::Substantive,
        question: t("which?"),
        options: vec![t("a"), t("b"), t("c")],
        recommended: 1,
        rationale: t(""),
    }
}

fn decide(decision: u32, chosen: Choice) -> Command {
    Command::Decide {
        decision: DecisionId(decision),
        by: Actor::Person,
        chosen,
        rationale: t(""),
    }
}

fn start(name: &str) -> Command {
    Command::RunStart {
        seat: seat(name),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    }
}

fn stop(name: &str) -> Command {
    Command::RunStop {
        seat: seat(name),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    }
}

#[test]
fn a_decision_sent_back_is_unsticking_and_answered_as_written_again() {
    let kite = Actor::Agent(seat("kite"));
    let l = loaded([
        open("one"),
        // Raised recommending option 1 of three.
        raise(kite.clone()),
        Command::SendBack {
            decision: DecisionId(1),
            by: Actor::Person,
            why: t("unclear"),
        },
        // Written again with two options, recommending option 0.
        Command::Rewrite {
            decision: DecisionId(1),
            by: kite,
            question: t("which, plainly?"),
            options: vec![t("a"), t("b")],
            recommended: 0,
            summary: t("which, and what happens today"),
            pros: vec![(0, t("short")), (1, t("long"))],
            cons: vec![],
            why: t("short"),
            facts: ris_core::fact::Facts::NoneBecause(t("it asks a preference")),
        },
        decide(1, Choice::Option(0)),
    ]);
    let counts = &count(&l.log)[&PhaseId(1)];
    assert_eq!(counts.steps[&StepKind::Unsticking], 1, "the send-back");
    assert_eq!(
        counts.answers,
        BTreeMap::from([(Answer::Recommended, 1)]),
        "option 0 is what it recommends as written again"
    );
}

#[test]
fn each_class_of_answer_is_counted_an_answer_of_the_persons_own_among_them() {
    let advisor = Actor::Agent(seat("kite"));
    let l = loaded(
        std::iter::once(open("one"))
            .chain(std::iter::repeat_n(raise(advisor), 4))
            .chain([
                decide(1, Choice::Option(1)),
                decide(2, Choice::Option(1)),
                decide(3, Choice::Option(2)),
                decide(4, Choice::Other(t("neither: do it this way"))),
            ]),
    );
    let counts = &count(&l.log)[&PhaseId(1)];
    assert_eq!(
        counts.answers,
        BTreeMap::from([
            (Answer::Recommended, 2),
            (Answer::OtherOffered, 1),
            (Answer::OwnAnswer, 1),
        ])
    );
    assert_eq!(counts.steps[&StepKind::Decision], 4);
    assert_eq!(counts.steps[&StepKind::Process], 1, "the opening");
}

#[test]
fn a_seat_started_again_in_a_phase_is_unsticking_and_its_first_start_the_process() {
    let l = loaded([
        open("one"),
        start("rook"),
        stop("rook"),
        start("rook"),
        stop("rook"),
        Command::PhaseClose,
        // In the next phase the seat's first start is the process again.
        open("two"),
        start("rook"),
    ]);
    let counts = count(&l.log);
    let first = &counts[&PhaseId(1)].steps;
    assert_eq!(first[&StepKind::Process], 3, "open, first start, close");
    assert_eq!(first[&StepKind::Unsticking], 1, "the second start");
    let second = &counts[&PhaseId(2)].steps;
    assert_eq!(second[&StepKind::Process], 2, "open, first start");
    assert!(!second.contains_key(&StepKind::Unsticking));
}

#[test]
fn pausing_or_resuming_several_seats_is_one_step_a_command() {
    let three = ["rook", "heron", "wren"];
    let l = loaded([
        open("one"),
        // `ris down`: one command, three events.
        pause(&three),
        // `ris up`: one command resuming all three.
        resume(&three),
        // Two commands that each pause one seat, one after the other,
        // are two steps.
        pause(&["rook"]),
        pause(&["heron"]),
    ]);
    let steps = &count(&l.log)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Unsticking], 4, "down, up, and two pauses");
}

/// The person's pause of `seats` at their next claim.
fn pause(seats: &[&str]) -> Command {
    Command::Pause {
        seats: seats.iter().map(|s| seat(s)).collect(),
        at: StopAt::Claim,
        actor: Actor::Person,
    }
}

/// The person's resume of `seats`.
fn resume(seats: &[&str]) -> Command {
    Command::Resume {
        seats: seats.iter().map(|s| seat(s)).collect(),
        actor: Actor::Person,
    }
}

/// The unsticking steps counted in each phase, none where there are none.
fn unsticking(l: &Loaded) -> Vec<(PhaseId, u64)> {
    count(&l.log)
        .into_iter()
        .map(|(p, c)| (p, c.steps.get(&StepKind::Unsticking).copied().unwrap_or(0)))
        .collect()
}

#[test]
fn a_close_as_the_quickstart_closes_a_phase_and_the_next_ris_up_are_not_unsticking() {
    let l = loaded([
        open("one"),
        // `ris down`, `ris phase close`, the next phase, its first `ris up`.
        pause(&["rook", "wren"]),
        Command::PhaseClose,
        open("two"),
        resume(&["rook", "wren"]),
    ]);
    assert_eq!(unsticking(&l), vec![(PhaseId(1), 0), (PhaseId(2), 0)]);
}

#[test]
fn a_seat_paused_and_resumed_inside_a_phase_is_two_steps() {
    let l = loaded([
        open("one"),
        pause(&["rook"]),
        resume(&["rook"]),
        Command::PhaseClose,
    ]);
    assert_eq!(unsticking(&l), vec![(PhaseId(1), 2)]);
}

#[test]
fn a_pause_before_a_close_counts_where_one_of_its_seats_is_resumed_before_the_close() {
    let l = loaded([
        open("one"),
        // One command pauses both; heron is resumed before the close, so
        // its pause was a step, and the command that took it counts.
        pause(&["rook", "heron"]),
        resume(&["heron"]),
        Command::PhaseClose,
        open("two"),
        // rook was paused across the close: its resume is not a step.
        resume(&["rook"]),
    ]);
    assert_eq!(unsticking(&l), vec![(PhaseId(1), 2), (PhaseId(2), 0)]);
}

#[test]
fn a_pause_whose_time_is_unknown_counts_for_each_seat() {
    // Events upgraded from format version 1 carry `at` 0: nothing says
    // which command wrote them, so each counts.
    let l = loaded([open("one"), pause(&["rook", "heron"])]);
    let events: Vec<Event> = l.log.into_iter().map(|e| Event { at: 0, ..e }).collect();
    let steps = &count(&events)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Unsticking], 2);
}

#[test]
fn a_supersede_is_a_correction_and_a_binding_changed_is_unsticking() {
    let l = loaded([
        open("one"),
        add("first", Tag::Open),
        add("its replacement", Tag::Open),
        Command::Supersede {
            item: ItemId(1),
            by: ItemId(2),
            actor: Actor::Person,
        },
        Command::ConfigChange {
            command: ConfigCommand::SeatSet,
            actor: Actor::Person,
        },
    ]);
    let steps = &count(&l.log)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Correction], 1);
    assert_eq!(steps[&StepKind::Unsticking], 1);
    // The event gives the command and nothing from the configuration.
    let changed = l.log.last().unwrap();
    assert_eq!(
        serde_json::to_value(&changed.structure).unwrap(),
        serde_json::json!({"event": "config_changed", "command": "seat_set"})
    );
    assert!(changed.text.as_ref().is_none_or(|t| t.is_empty()));
}

#[test]
fn a_seat_may_not_record_a_change_to_the_configuration() {
    let command = Command::ConfigChange {
        command: ConfigCommand::SeatAdd,
        actor: Actor::Agent(seat("rook")),
    };
    assert!(apply(&State::default(), &command).is_err());
    loaded([Command::ConfigChange {
        command: ConfigCommand::SeatAdd,
        actor: Actor::Person,
    }]);
}

#[test]
fn an_item_moved_between_phases_by_the_advisor_is_not_the_persons() {
    let l = loaded([
        open("one"),
        add("for later", Tag::None),
        add("also for later", Tag::None),
        Command::Tag {
            item: ItemId(1),
            phase: Some(PhaseId(2)),
            actor: Actor::Agent(seat("kite")),
        },
        Command::Tag {
            item: ItemId(2),
            phase: Some(PhaseId(2)),
            actor: Actor::Person,
        },
        // A tag written with an item, by the harness, is no one's step.
        add("tagged as added", Tag::Phase(PhaseId(2))),
    ]);
    let steps = &count(&l.log)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Correction], 1, "the person's tag alone");
}

/// A dependency the person gives an item is a correction to the plan;
/// one a seat records as it works is no step of the person's.
#[test]
fn a_dependency_the_person_records_is_a_correction_and_a_seats_is_not() {
    let depend = |item: u32, by: Actor| Command::Depend {
        item: ItemId(item),
        on: vec![ItemId(1)],
        by,
    };
    let l = loaded([
        open("one"),
        add("the base", Tag::Open),
        add("built on it", Tag::Open),
        add("also built on it", Tag::Open),
        depend(2, Actor::Agent(seat("kite"))),
        depend(3, Actor::Person),
    ]);
    let steps = &count(&l.log)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Correction], 1, "the person's alone");
}

#[test]
fn an_event_written_before_it_named_its_cause_is_not_counted() {
    // A release or tag from an older log gives no cause: not counted.
    let released =
        serde_json::from_str::<Structure>(r#"{"event":"item_ready","item":"I-1"}"#).unwrap();
    assert_eq!(step(&released, false), None);
    let by_person = Structure::ItemReady {
        item: ItemId(1),
        by: Some(Actor::Person),
    };
    assert_eq!(step(&by_person, false), Some(StepKind::Unsticking));
    let by_holder = Structure::ItemReady {
        item: ItemId(1),
        by: Some(Actor::Agent(seat("rook"))),
    };
    assert_eq!(step(&by_holder, false), None);
}

#[test]
fn a_run_started_counts_only_where_it_names_the_person() {
    let older =
        serde_json::from_str::<Structure>(r#"{"event":"run_started","seat":"rook"}"#).unwrap();
    assert_eq!(
        step(&older, false),
        None,
        "written before it gave its cause"
    );
    let by = |actor: Actor| Structure::RunStarted {
        seat: seat("rook"),
        by: Some(actor),
        holding: vec![],
        process: None,
        at_reset: false,
    };
    assert_eq!(step(&by(Actor::Person), false), Some(StepKind::Process));
    assert_eq!(step(&by(Actor::Person), true), Some(StepKind::Unsticking));
    assert_eq!(step(&by(Actor::Agent(seat("kite"))), false), None);
    // The core writes who started it.
    let l = loaded([start("rook")]);
    assert_eq!(
        serde_json::to_value(&l.log[0].structure).unwrap(),
        serde_json::json!({"event": "run_started", "seat": "rook", "by": {"kind": "person"}})
    );
}
