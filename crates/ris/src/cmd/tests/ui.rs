//! Who may open a window, on the commands' own functions against a
//! project of the test's own (`cmd::own`). The refusal is decided by
//! `ris::ui::may_start` and tested there; here each command that opens
//! or holds a window is shown to ask it first, so a seat is refused
//! before anything is opened. No test opens a window: only a seat is
//! asked here, and a seat is refused.
//!
//! What the window's process does for a page is its own function,
//! `act`, called here as the window calls it, on what a page sends.

use std::path::Path;

use ris::project::{CliError, Project};
use ris::ui::View;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, DecisionId};
use ris_core::primitives::{DecisionClass, DecisionState};
use serde_json::{Value, json};

use super::{act, hold, ui};
use crate::cmd::decision::decide;
use crate::cmd::map::window;
use crate::cmd::own;

/// A project of the test's own with a phase open and one decision
/// waiting for the person, D-1, raised by heron with two options.
fn with_a_decision(name: &str) -> Project {
    let p = own::project(name);
    own::open(&p, "decide");
    own::run(
        &p,
        &Command::DecisionRaise {
            by: own::seat("heron"),
            about: None,
            class: DecisionClass::Substantive,
            question: p.text("question", "Which engine?").unwrap(),
            options: vec![
                p.text("option.0", "first").unwrap(),
                p.text("option.1", "second").unwrap(),
            ],
            recommended: 0,
            rationale: p.text("rationale", "").unwrap(),
        },
    );
    p
}

/// What a page that takes D-1 as its second option sends.
const TAKE_THE_SECOND: &str = r#"{"act":"decide","decision":"D-1","option":1}"#;

/// The answer the window gives a page that sent `asked`, acting as
/// `actor` in `p`.
fn answered(p: &Project, actor: &Actor, asked: &str) -> Value {
    serde_json::from_str(&act(&p.root, actor, asked)).expect("the answer is JSON")
}

/// The state of D-1 in `p`.
fn state_of_the_decision(p: &Project) -> DecisionState {
    p.load().unwrap().state.decisions[&DecisionId(1)]
        .state
        .clone()
}

/// A decision a page asks the window to take is taken as `ris decide`
/// takes it: by the actor who opened the window, as the option asked
/// for, and the page is answered with the words the command says, which
/// are those it says in a project where the command itself is run.
#[test]
fn the_window_takes_a_decision_as_the_command_does() {
    let by_command = with_a_decision("act-by-command");
    let said = decide(
        &by_command,
        &Actor::Person,
        DecisionId(1),
        Some(1),
        None,
        "",
    )
    .unwrap()
    .text;
    assert!(said.starts_with("D-1 taken: option 1"), "{said}");

    let p = with_a_decision("act-by-window");
    assert_eq!(
        answered(&p, &Actor::Person, TAKE_THE_SECOND),
        json!({"ok": true, "said": said})
    );
    assert!(
        matches!(
            state_of_the_decision(&p),
            DecisionState::Taken {
                by: Actor::Person,
                chosen: 1,
                ..
            }
        ),
        "{:?}",
        state_of_the_decision(&p)
    );
    for p in [by_command, p] {
        std::fs::remove_dir_all(&p.root).unwrap();
    }
}

/// The ids of the decisions the next document of the Decisions view
/// lists as waiting and as taken, in `p`.
fn listed(p: &Project) -> (Vec<String>, Vec<String>) {
    let doc = serde_json::to_value(ris::render::decisions(&p.load().unwrap(), 0)).unwrap();
    let ids = |list: &str| {
        doc[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["decision"]["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    (ids("waiting"), ids("decisions"))
}

/// A decision taken in the window by an option with a reason, or by an
/// answer of the person's own with one, is taken as `ris decide --choose
/// --reason` or `--other --reason` takes it, as the person, with the
/// words the command says, recording the reason and the person's own
/// answer as the command records them; and the next document of the Decisions view
/// lists it as taken and not as waiting.
#[test]
fn the_window_takes_an_answer_with_a_reason_as_the_command_does() {
    for (name, asked, choose, other) in [
        (
            "act-reason",
            r#"{"act":"decide","decision":"D-1","option":1,"reason":"it lasts"}"#,
            Some(1),
            None,
        ),
        (
            "act-other",
            r#"{"act":"decide_other","decision":"D-1","other":"neither","reason":"it lasts"}"#,
            None,
            Some("neither"),
        ),
    ] {
        let by_command = with_a_decision(&format!("{name}-by-command"));
        let said = decide(
            &by_command,
            &Actor::Person,
            DecisionId(1),
            choose,
            other,
            "it lasts",
        )
        .unwrap()
        .text;
        let p = with_a_decision(name);
        assert_eq!(listed(&p), (vec!["D-1".to_owned()], vec![]));
        assert_eq!(
            answered(&p, &Actor::Person, asked),
            json!({"ok": true, "said": said})
        );
        let l = p.load().unwrap();
        let d = &l.state.decisions[&DecisionId(1)];
        assert!(
            matches!(
                d.state,
                DecisionState::Taken {
                    by: Actor::Person,
                    ..
                }
            ),
            "{name}: {:?}",
            d.state
        );
        let taken_by_command = &by_command.load().unwrap().state.decisions[&DecisionId(1)];
        assert_eq!(d.state, taken_by_command.state, "{name}");
        // The reason and an answer of the person's own are in the taking
        // event's text, which the state does not hold: the record `ris
        // show` gives holds them, and is the command's.
        let record = own::shown(&p, "D-1");
        assert_eq!(record["rationale"], "it lasts", "{name}: {record}");
        assert_eq!(record["options"], json!(["first", "second"]), "{name}");
        assert_eq!(record["other"], json!(other), "{name}: {record}");
        assert_eq!(record, own::shown(&by_command, "D-1"), "{name}");
        assert_eq!(listed(&p), (vec![], vec!["D-1".to_owned()]), "{name}");
        for p in [by_command, p] {
            std::fs::remove_dir_all(&p.root).unwrap();
        }
    }
}

/// The window refuses what the command refuses, in the command's words,
/// and changes nothing: an actor who is not the person, whatever opened
/// the window; an option the decision does not have; a decision already
/// taken.
#[test]
fn the_window_refuses_what_the_command_refuses_in_its_words() {
    let p = with_a_decision("act-refused");
    let heron = own::seat("heron");
    let refusal = |actor: &Actor, option: usize| {
        own::error(decide(&p, actor, DecisionId(1), Some(option), None, "")).to_string()
    };
    for (actor, option) in [(&heron, 1), (&Actor::Person, 7)] {
        let words = refusal(actor, option);
        let asked = json!({"act": "decide", "decision": "D-1", "option": option}).to_string();
        assert_eq!(
            answered(&p, actor, &asked),
            json!({"ok": false, "said": words}),
            "{actor} {option}"
        );
        assert_eq!(state_of_the_decision(&p), DecisionState::Open);
    }

    assert_eq!(answered(&p, &Actor::Person, TAKE_THE_SECOND)["ok"], true);
    let taken = state_of_the_decision(&p);
    let again = refusal(&Actor::Person, 0);
    assert_eq!(
        answered(
            &p,
            &Actor::Person,
            r#"{"act":"decide","decision":"D-1","option":0}"#
        ),
        json!({"ok": false, "said": again})
    );
    let mine = own::error(decide(
        &p,
        &Actor::Person,
        DecisionId(1),
        None,
        Some("neither"),
        "why",
    ))
    .to_string();
    assert_eq!(
        answered(
            &p,
            &Actor::Person,
            r#"{"act":"decide_other","decision":"D-1","other":"neither","reason":"why"}"#
        ),
        json!({"ok": false, "said": mine})
    );
    assert_eq!(state_of_the_decision(&p), taken);
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// Nothing but one of the window's acts is done: a page that sends
/// anything else is refused in words and the log is as it was. Who acts
/// is never read from what a page sends, so a request that says who is
/// refused as one that carries a key the window does not know.
#[test]
fn the_window_does_nothing_for_what_is_not_one_of_its_acts() {
    let p = with_a_decision("act-unknown");
    let before = p.load().unwrap().log.len();
    for asked in [
        "",
        "ris decide D-1 --choose 1",
        "{}",
        r#"{"act":"release","item":"I-1"}"#,
        r#"{"act":"decide","decision":"D-1"}"#,
        r#"{"act":"decide","decision":"D-1","option":"1"}"#,
        r#"{"act":"decide","decision":"I-1","option":1}"#,
        r#"{"act":"decide","decision":"D-1","option":1,"by":{"kind":"person"}}"#,
        r#"[{"act":"decide","decision":"D-1","option":1}]"#,
    ] {
        let answer = answered(&p, &Actor::Person, asked);
        assert_eq!(answer["ok"], false, "{asked}");
        let said = answer["said"].as_str().unwrap();
        assert!(
            said.starts_with("refused: the window takes no such act from a page: "),
            "{asked}: {said}"
        );
    }
    assert_eq!(p.load().unwrap().log.len(), before);
    assert_eq!(state_of_the_decision(&p), DecisionState::Open);
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// The first line of a refusal in words.
fn first_line(result: Result<ris::render::Output, CliError>) -> String {
    match result {
        Err(CliError::Other(why)) => why.lines().next().unwrap_or("").to_owned(),
        Err(other) => panic!("expected a refusal in words, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

/// Every seat, whatever its role, is refused the window on the work in
/// the words `ris window` refuses it with: to start one, on either
/// view, and to be the process that holds one.
#[test]
fn a_seat_is_refused_the_window_on_the_work_as_any_window() {
    let p = own::project("ui-seat");
    for name in ["heron", "rook", "wren"] {
        let seat = Actor::Agent(AgentName(name.to_owned()));
        let refused = first_line(window(&seat, Path::new("page.html")));
        assert_eq!(
            refused, "refused: a window is the person's; a seat never opens one",
            "{name}"
        );
        for (asked, said) in [
            ("ui", first_line(ui(&p, &seat, View::Progress))),
            ("ui --view map", first_line(ui(&p, &seat, View::Map))),
            ("ui --hold", first_line(hold(&p, &seat, View::Progress))),
        ] {
            assert_eq!(said, refused, "{name}: {asked}");
        }
    }
}

/// A ris built without a window says so to the person, and how to build
/// one; nothing is shown, so no window opens here.
#[cfg(not(feature = "window"))]
#[test]
fn a_ris_built_without_a_window_says_so_and_how_to_build_one() {
    let said = match window(&Actor::Person, Path::new("page.html")) {
        Err(CliError::Other(why)) => why,
        other => panic!(
            "expected a refusal in words, got {:?}",
            other.map(|o| o.text)
        ),
    };
    assert!(said.contains("built without a window"), "{said}");
    assert!(said.contains("--features window"), "{said}");
}
