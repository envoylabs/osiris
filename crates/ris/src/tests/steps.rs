use ris_core::command::{Choice, Command, Tag, apply, seal};
use ris_core::event::Salt;
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{ConfigCommand, DecisionClass};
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

    fn run(&mut self, command: Command) {
        let effects = apply(&self.state, &command).expect("the command applies");
        let sealed = seal(&self.state, effects, 1, || Salt([0; 16]));
        self.events.extend(sealed);
        self.state = State::fold(&self.events).expect("the log folds");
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
        reworks: None,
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
fn each_class_of_answer_is_counted_an_answer_of_the_persons_own_among_them() {
    let mut log = Log::new();
    log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let advisor = Actor::Agent(seat("kite"));
    for _ in 0..4 {
        log.run(raise(advisor.clone()));
    }
    log.run(decide(1, Choice::Option(1)));
    log.run(decide(2, Choice::Option(1)));
    log.run(decide(3, Choice::Option(2)));
    log.run(decide(4, Choice::Other(t("neither: do it this way"))));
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
    let mut log = Log::new();
    log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    log.run(start("rook"));
    log.run(stop("rook"));
    log.run(start("rook"));
    log.run(stop("rook"));
    log.run(Command::PhaseClose);
    // In the next phase the seat's first start is the process again.
    log.run(Command::PhaseOpen {
        goal: t("two"),
        move_on: false,
        branch: None,
    });
    log.run(start("rook"));
    let counts = count(&log.events);
    let first = &counts[&PhaseId(1)].steps;
    assert_eq!(first[&StepKind::Process], 3, "open, first start, close");
    assert_eq!(first[&StepKind::Unsticking], 1, "the second start");
    let second = &counts[&PhaseId(2)].steps;
    assert_eq!(second[&StepKind::Process], 2, "open, first start");
    assert!(!second.contains_key(&StepKind::Unsticking));
}

#[test]
fn a_supersede_is_a_correction_and_a_binding_changed_is_unsticking() {
    let mut log = Log::new();
    log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    log.run(add("first", Tag::Open));
    log.run(add("its replacement", Tag::Open));
    log.run(Command::Supersede {
        item: ItemId(1),
        by: ItemId(2),
        actor: Actor::Person,
    });
    log.run(Command::ConfigChange {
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
    let mut log = Log::new();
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
    let mut log = Log::new();
    log.run(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    log.run(add("for later", Tag::None));
    log.run(add("also for later", Tag::None));
    log.run(Command::Tag {
        item: ItemId(1),
        phase: Some(PhaseId(2)),
        actor: Actor::Agent(seat("kite")),
    });
    log.run(Command::Tag {
        item: ItemId(2),
        phase: Some(PhaseId(2)),
        actor: Actor::Person,
    });
    // A tag written with an item, by the harness, is no one's step.
    log.run(add("tagged as added", Tag::Phase(PhaseId(2))));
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
