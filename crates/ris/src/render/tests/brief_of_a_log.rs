//! The brief of an item in a log the test writes, whole: its order,
//! the decisions and messages it carries, and its size. How the parts
//! are fitted under the cap is tested beside this (`brief.rs`).

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId};
use ris_core::primitives::{DecisionClass, MessageKind};

use super::{BRIEF_MAX, Rules, brief};
use crate::project::Loaded;
use crate::written::{add, loaded, open, raise_action, seat, text};

/// A project's rules file, as the brief names one.
const RULES: Rules = Rules {
    path: Some("OSIRIS.md"),
    content: "the rules",
};

fn heron() -> Actor {
    Actor::Agent(seat("heron"))
}

/// `ris claim I-<item>` as heron.
fn claim(item: u32) -> Command {
    Command::Claim {
        item: ItemId(item),
        agent: seat("heron"),
    }
}

/// heron claims `item`, takes a mechanical decision about it for each
/// of `questions` (its second option, b, because b) and releases it.
fn decided(item: u32, questions: &[String]) -> Vec<Command> {
    let raise = |question: &String| Command::DecisionRaise {
        by: heron(),
        about: Some(ItemId(item)),
        class: DecisionClass::Mechanical,
        question: text(question),
        options: vec![text("a"), text("b")],
        recommended: 1,
        rationale: text("because b"),
    };
    std::iter::once(claim(item))
        .chain(questions.iter().map(raise))
        .chain(std::iter::once(Command::Release {
            item: ItemId(item),
            by: heron(),
        }))
        .collect()
}

/// [`decided`] for one question.
fn decided_once(item: u32, question: &str) -> Vec<Command> {
    decided(item, &[question.to_owned()])
}

/// The log of `commands` with heron's claim of `item` after them, as
/// `ris claim` leaves it when it prints the brief.
fn claimed(commands: Vec<Command>, item: u32) -> Loaded {
    loaded(commands.into_iter().chain(std::iter::once(claim(item))))
}

/// The text of the brief of `item` for heron, the lead, in `l`.
fn said(l: &Loaded, item: u32) -> String {
    brief(l, ItemId(item), &heron(), "lead", &RULES).0
}

#[test]
fn the_brief_puts_what_never_changes_first_and_carries_the_decisions_that_touch_the_item() {
    let commands: Vec<Command> = [
        open("the phase goal"),
        add("the base", Tag::Open),
        add("unrelated", Tag::Open),
    ]
    .into_iter()
    .chain(decided_once(1, "a choice in the base"))
    .chain(decided_once(2, "a choice elsewhere"))
    .collect();
    let l = claimed(commands, 1);

    let brief_text = said(&l, 1);
    let at = |s: &str| {
        brief_text
            .find(s)
            .unwrap_or_else(|| panic!("{s:?} in:\n{brief_text}"))
    };
    assert!(at("rules:") < at("project: P-1 the phase goal"));
    assert!(at("project:") < at("item:    I-1 the base"));
    assert!(brief_text.contains("you are lead"));
    assert!(brief_text.contains("D-1 a choice in the base → b (because b)"));
    assert!(!brief_text.contains("a choice elsewhere"), "{brief_text}");

    // With no rules file, the brief names the built-in rules rather than
    // a file that is not there.
    let none = Rules {
        path: None,
        content: RULES.content,
    };
    let without = brief(&l, ItemId(1), &heron(), "lead", &none).0;
    assert!(without.contains("rules:   `ris rules`"), "{without}");
    assert!(!without.contains("OSIRIS.md"), "{without}");
}

#[test]
fn the_brief_has_a_fixed_size_and_says_what_it_left_out() {
    let long = "a question long enough that sixty of them overflow the brief ".repeat(2);
    let questions: Vec<String> = (0..60).map(|n| format!("{n}: {long}")).collect();
    let commands: Vec<Command> = [open("the phase goal"), add("a busy item", Tag::Open)]
        .into_iter()
        .chain(decided(1, &questions))
        .collect();
    let l = claimed(commands, 1);

    let (body, data) = brief(&l, ItemId(1), &heron(), "lead", &RULES);
    assert!(body.len() <= BRIEF_MAX, "{} bytes", body.len());
    assert!(body.contains("older decision(s): ris show I-1"), "{body}");
    // Newest first: the last decision raised is kept, the first is cut.
    assert!(body.contains("D-60 59:"), "{body}");
    assert!(!body.contains("D-1 0:"), "{body}");

    let data = serde_json::to_value(&data).unwrap();
    let kept = data["decisions"].as_array().unwrap().len();
    let left = data["decisions_left_out"].as_u64().unwrap() as usize;
    assert_eq!(kept + left, 60);
    assert!(left > 0);
    assert_eq!(data["rules"]["path"], "OSIRIS.md");
    assert_eq!(data["project"]["role"], "lead");
}

/// An item whose goal comes near the cap on its own still shows the
/// claiming seat the messages about it and where to read its decisions.
#[test]
fn a_long_goal_leaves_the_messages_and_the_decisions_pointer_in_the_brief() {
    let goal = format!("A long goal. {}", "every word of it is needed ".repeat(150));
    let questions: Vec<String> = (0..4)
        .map(|n| format!("{n}: a choice made while building"))
        .collect();
    let commands: Vec<Command> = [open("the phase goal"), add(&goal, Tag::Open)]
        .into_iter()
        .chain(decided(1, &questions))
        .chain(std::iter::once(Command::MessageSend {
            from: Actor::Agent(seat("wren")),
            to: seat("heron"),
            kind: MessageKind::Handoff,
            about: Some(ItemId(1)),
            body: text("the facts the item is built to"),
        }))
        .collect();
    let l = claimed(commands, 1);

    let body = said(&l, 1);
    assert!(body.len() <= BRIEF_MAX, "{} bytes", body.len());
    assert!(
        body.contains("M-1 Handoff from agent wren: the facts the item is built to"),
        "{body}"
    );
    assert!(body.contains("older decision(s): ris show I-1"), "{body}");
}

#[test]
fn a_decision_about_a_superseded_item_is_in_its_replacements_brief() {
    let supersede = |item: u32, by: u32| Command::Supersede {
        item: ItemId(item),
        by: ItemId(by),
        actor: Actor::Person,
    };
    let commands: Vec<Command> = [
        open("the phase goal"),
        add("the old pause", Tag::Open),
        add("the old base", Tag::Open),
    ]
    .into_iter()
    .chain(decided_once(1, "what does pause act on"))
    .chain(decided_once(2, "how is the base shaped"))
    .chain([
        add("the new pause", Tag::Open),
        add("the new base", Tag::Open),
        Command::ItemAdd {
            tag: Tag::Open,
            goal: text("on the old base"),
            checks: vec![],
            depends_on: vec![ItemId(2)],
            carries: vec![],
            reworks: ris_core::command::Rework::Unstated,
        },
        supersede(1, 3),
        supersede(2, 4),
    ])
    .collect();

    let pause = said(&claimed(commands.clone(), 3), 3);
    assert!(pause.contains("D-1 what does pause act on"), "{pause}");
    assert!(!pause.contains("how is the base shaped"), "{pause}");

    // I-5 depends on I-2, which I-4 replaced: it waits on I-4, and the
    // brief for I-4 carries I-2's decision.
    let base = said(&claimed(commands, 4), 4);
    assert!(base.contains("D-2 how is the base shaped"), "{base}");
    assert!(!base.contains("what does pause act on"), "{base}");
}

#[test]
fn a_carried_over_items_brief_names_the_open_phase() {
    let commands = vec![
        open("the phase goal"),
        add("left for later", Tag::Open),
        Command::PhaseClose,
        open("the next goal"),
        Command::BringIn {
            item: ItemId(1),
            actor: Actor::Person,
        },
    ];
    let body = said(&claimed(commands, 1), 1);
    assert!(body.contains("project: P-2 the next goal"), "{body}");
}

/// The brief of an item a person action informs names the action, that
/// it informs, and that it is still open.
#[test]
fn a_brief_names_the_person_action_that_informs_the_item() {
    let commands = vec![
        open("actions"),
        add("the runner", Tag::Open),
        add("go", Tag::Open),
        raise_action("add a builder seat", "ris status lists it", &[1], &[2]),
    ];
    let body = said(&claimed(commands, 2), 2);
    assert!(
        body.contains("A-1 (informs) add a builder seat → open"),
        "{body}"
    );
}
