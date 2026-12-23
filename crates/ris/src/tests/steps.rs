use ris_core::command::{Choice, Command, Tag, apply, seal};
use ris_core::event::Salt;
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{ConfigCommand, DecisionClass, StopAt};
use ris_core::state::State;
use ris_core::text::{Policy, Text};

use super::*;

/// A log the test writes, one command at a time, through the core.
struct Log {
    events: Vec<Event>,
    state: State,
}

impl Log {
    fn new() -> Self {
        Self {
            events: Vec::new(),
            state: State::default(),
        }
    }

    /// Apply `command` and append its events, all with one time, as the
    /// shell seals a command's events; each command's time is later
    /// than the one before it. The log with the command applied is a
    /// new one.
    fn run(self, command: Command) -> Self {
        let effects = apply(&self.state, &command).expect("the command applies");
        let at = self.events.len() as u64 + 1;
        let sealed = seal(&self.state, effects, at, |_| Salt([0; 16]));
        let events: Vec<Event> = self.events.into_iter().chain(sealed).collect();
        let state = State::fold(&events).expect("the log folds");
        Self { events, state }
    }
}

fn t(s: &str) -> Text {
    Text::new("text", s, &Policy::default()).unwrap()
}

fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

fn add(goal: &str, tag: Tag) -> Command {
    Command::ItemAdd {
        goal: t(goal),
        checks: vec![],
        depends_on: vec![],
        tag,
        carries: vec![],
        reworks: ris_core::command::Rework::Unstated,
    }
}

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
    }
}

fn stop(name: &str) -> Command {
    Command::RunStop {
        seat: seat(name),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
    }
}

#[test]
fn a_decision_sent_back_is_unsticking_and_answered_as_written_again() {
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let kite = Actor::Agent(seat("kite"));
    // Raised recommending option 1 of three.
    let log = log.run(raise(kite.clone()));
    let log = log.run(Command::SendBack {
        decision: DecisionId(1),
        by: Actor::Person,
        why: t("unclear"),
    });
    // Written again with two options, recommending option 0.
    let log = log.run(Command::Rewrite {
        decision: DecisionId(1),
        by: kite,
        question: t("which, plainly?"),
        options: vec![t("a"), t("b")],
        recommended: 0,
        summary: t("which, and what happens today"),
        pros: vec![(0, t("short")), (1, t("long"))],
        cons: vec![],
        why: t("short"),
    });
    let log = log.run(decide(1, Choice::Option(0)));
    let counts = &count(&log.events)[&PhaseId(1)];
    assert_eq!(counts.steps[&StepKind::Unsticking], 1, "the send-back");
    assert_eq!(
        counts.answers,
        BTreeMap::from([(Answer::Recommended, 1)]),
        "option 0 is what it recommends as written again"
    );
}

#[test]
fn each_class_of_answer_is_counted_an_answer_of_the_persons_own_among_them() {
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let advisor = Actor::Agent(seat("kite"));
    let log = (0..4).fold(log, |log, _| log.run(raise(advisor.clone())));
    let log = log.run(decide(1, Choice::Option(1)));
    let log = log.run(decide(2, Choice::Option(1)));
    let log = log.run(decide(3, Choice::Option(2)));
    let log = log.run(decide(4, Choice::Other(t("neither: do it this way"))));
    let counts = &count(&log.events)[&PhaseId(1)];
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
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let log = log.run(start("rook"));
    let log = log.run(stop("rook"));
    let log = log.run(start("rook"));
    let log = log.run(stop("rook"));
    let log = log.run(Command::PhaseClose);
    // In the next phase the seat's first start is the process again.
    let log = log.run(Command::PhaseOpen {
        goal: t("two"),
        move_on: false,
        branch: None,
    });
    let log = log.run(start("rook"));
    let counts = count(&log.events);
    let first = &counts[&PhaseId(1)].steps;
    assert_eq!(first[&StepKind::Process], 3, "open, first start, close");
    assert_eq!(first[&StepKind::Unsticking], 1, "the second start");
    let second = &counts[&PhaseId(2)].steps;
    assert_eq!(second[&StepKind::Process], 2, "open, first start");
    assert!(!second.contains_key(&StepKind::Unsticking));
}

#[test]
fn pausing_or_resuming_several_seats_is_one_step_a_command() {
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let three = vec![seat("rook"), seat("heron"), seat("wren")];
    // `ris down`: one command, three events.
    let log = log.run(Command::Pause {
        seats: three.clone(),
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    // `ris up`: one command resuming all three.
    let log = log.run(Command::Resume {
        seats: three,
        actor: Actor::Person,
    });
    // Two commands that each pause one seat, one after the other, are
    // two steps.
    let log = log.run(Command::Pause {
        seats: vec![seat("rook")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    let log = log.run(Command::Pause {
        seats: vec![seat("heron")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    let steps = &count(&log.events)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Unsticking], 4, "down, up, and two pauses");
}

fn open(log: Log, goal: &str) -> Log {
    log.run(Command::PhaseOpen {
        goal: t(goal),
        move_on: false,
        branch: None,
    })
}

fn pause(log: Log, seats: &[&str]) -> Log {
    log.run(Command::Pause {
        seats: seats.iter().map(|s| seat(s)).collect(),
        at: StopAt::Claim,
        actor: Actor::Person,
    })
}

fn resume(log: Log, seats: &[&str]) -> Log {
    log.run(Command::Resume {
        seats: seats.iter().map(|s| seat(s)).collect(),
        actor: Actor::Person,
    })
}

/// The unsticking steps counted in each phase, none where there are none.
fn unsticking(log: &Log) -> Vec<(PhaseId, u64)> {
    count(&log.events)
        .into_iter()
        .map(|(p, c)| (p, c.steps.get(&StepKind::Unsticking).copied().unwrap_or(0)))
        .collect()
}

#[test]
fn a_close_as_the_quickstart_closes_a_phase_and_the_next_ris_up_are_not_unsticking() {
    let log = Log::new();
    let log = open(log, "one");
    // `ris down`, `ris phase close`, the next phase, its first `ris up`.
    let log = pause(log, &["rook", "wren"]);
    let log = log.run(Command::PhaseClose);
    let log = open(log, "two");
    let log = resume(log, &["rook", "wren"]);
    assert_eq!(unsticking(&log), vec![(PhaseId(1), 0), (PhaseId(2), 0)]);
}

#[test]
fn a_seat_paused_and_resumed_inside_a_phase_is_two_steps() {
    let log = Log::new();
    let log = open(log, "one");
    let log = pause(log, &["rook"]);
    let log = resume(log, &["rook"]);
    let log = log.run(Command::PhaseClose);
    assert_eq!(unsticking(&log), vec![(PhaseId(1), 2)]);
}

#[test]
fn a_pause_before_a_close_counts_where_one_of_its_seats_is_resumed_before_the_close() {
    let log = Log::new();
    let log = open(log, "one");
    // One command pauses both; heron is resumed before the close, so
    // its pause was a step, and the command that took it counts.
    let log = pause(log, &["rook", "heron"]);
    let log = resume(log, &["heron"]);
    let log = log.run(Command::PhaseClose);
    let log = open(log, "two");
    // rook was paused across the close: its resume is not a step.
    let log = resume(log, &["rook"]);
    assert_eq!(unsticking(&log), vec![(PhaseId(1), 2), (PhaseId(2), 0)]);
}

#[test]
fn a_pause_whose_time_is_unknown_counts_for_each_seat() {
    // Events upgraded from format version 1 carry `at` 0: nothing says
    // which command wrote them, so each counts.
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let log = log.run(Command::Pause {
        seats: vec![seat("rook"), seat("heron")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    let events: Vec<Event> = log
        .events
        .into_iter()
        .map(|e| Event { at: 0, ..e })
        .collect();
    let steps = &count(&events)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Unsticking], 2);
}

#[test]
fn a_supersede_is_a_correction_and_a_binding_changed_is_unsticking() {
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let log = log.run(add("first", Tag::Open));
    let log = log.run(add("its replacement", Tag::Open));
    let log = log.run(Command::Supersede {
        item: ItemId(1),
        by: ItemId(2),
        actor: Actor::Person,
    });
    let log = log.run(Command::ConfigChange {
        command: ConfigCommand::SeatSet,
        actor: Actor::Person,
    });
    let steps = &count(&log.events)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Correction], 1);
    assert_eq!(steps[&StepKind::Unsticking], 1);
    // The event names the command and nothing from the configuration.
    let changed = log.events.last().unwrap();
    assert_eq!(
        serde_json::to_value(&changed.structure).unwrap(),
        serde_json::json!({"event": "config_changed", "command": "seat_set"})
    );
    assert!(changed.text.as_ref().is_none_or(|t| t.is_empty()));
}

#[test]
fn a_seat_may_not_record_a_change_to_the_configuration() {
    let log = Log::new();
    let command = Command::ConfigChange {
        command: ConfigCommand::SeatAdd,
        actor: Actor::Agent(seat("rook")),
    };
    assert!(apply(&log.state, &command).is_err());
    log.run(Command::ConfigChange {
        command: ConfigCommand::SeatAdd,
        actor: Actor::Person,
    });
}

#[test]
fn an_item_moved_between_phases_by_the_advisor_is_not_the_persons() {
    let log = Log::new();
    let log = log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let log = log.run(add("for later", Tag::None));
    let log = log.run(add("also for later", Tag::None));
    let log = log.run(Command::Tag {
        item: ItemId(1),
        phase: Some(PhaseId(2)),
        actor: Actor::Agent(seat("kite")),
    });
    let log = log.run(Command::Tag {
        item: ItemId(2),
        phase: Some(PhaseId(2)),
        actor: Actor::Person,
    });
    // A tag written with an item, by the harness, is no one's step.
    let log = log.run(add("tagged as added", Tag::Phase(PhaseId(2))));
    let steps = &count(&log.events)[&PhaseId(1)].steps;
    assert_eq!(steps[&StepKind::Correction], 1, "the person's tag alone");
}

#[test]
fn an_event_written_before_it_named_its_cause_is_not_counted() {
    // A release or tag from an older log names no cause: not counted.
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
        "written before it named its cause"
    );
    let by = |actor: Actor| Structure::RunStarted {
        seat: seat("rook"),
        by: Some(actor),
        holding: vec![],
        process: None,
    };
    assert_eq!(step(&by(Actor::Person), false), Some(StepKind::Process));
    assert_eq!(step(&by(Actor::Person), true), Some(StepKind::Unsticking));
    assert_eq!(step(&by(Actor::Agent(seat("kite"))), false), None);
    // The core writes who started it.
    let log = Log::new();
    let log = log.run(start("rook"));
    assert_eq!(
        serde_json::to_value(&log.events[0].structure).unwrap(),
        serde_json::json!({"event": "run_started", "seat": "rook", "by": {"kind": "person"}})
    );
}
