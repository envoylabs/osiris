//! `ris eli5`: a decision's full case on demand, while the inbox and
//! the summary stay terse. Who may explain a decision, and when, is the
//! core's and is tested there; reading the points as they are typed is
//! the shell's (`cmd::decision`).

use ris_core::command::Command;
use ris_core::fact::{Check, Fact, Facts};
use ris_core::ids::{Actor, DecisionId};
use ris_core::primitives::DecisionClass;

use super::{Held, eli5, inbox, show, summary};
use crate::config::Role;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{after, agent, decide, loaded, never_run, open, raise, text};

/// heron's substantive decision D-1, about no item, in an open phase.
fn raised() -> Loaded {
    loaded([
        open("eli5"),
        raise(
            agent("heron"),
            None,
            DecisionClass::Substantive,
            "Which engine?",
            &["sqlite", "rocksdb"],
        ),
    ])
}

/// D-1 explained by heron, with points for and against each option.
fn explained() -> Loaded {
    let points = |list: &[(usize, &str)]| list.iter().map(|&(n, t)| (n, text(t))).collect();
    after(
        raised(),
        [Command::Explain {
            decision: DecisionId(1),
            by: agent("heron"),
            summary: text("Where the log lives today"),
            pros: points(&[
                (0, "bundled, nothing to install"),
                (0, "one file"),
                (1, "fast appends"),
            ]),
            cons: points(&[(0, "one writer at a time"), (1, "a native build")]),
            why: text("Nothing to install, and one file to back up"),
            facts: Facts::Listed(vec![
                Fact {
                    fact: text("the log is one file today"),
                    how: text("event 1"),
                    check: Check::Event(1),
                },
                Fact {
                    fact: text("rocksdb needs a native build"),
                    how: text("its build is not run here"),
                    check: Check::Unchecked,
                },
            ]),
        }],
    )
}

/// D-1 explained by heron as [`explained`] does, saying why it rests on
/// no fact.
fn explained_on_none() -> Loaded {
    after(
        raised(),
        [Command::Explain {
            decision: DecisionId(1),
            by: agent("heron"),
            summary: text("Where the log lives today"),
            pros: vec![(0, text("one file"))],
            cons: vec![(1, text("a native build"))],
            why: text("one file to back up"),
            facts: Facts::NoneBecause(text("it asks which the person prefers")),
        }],
    )
}

#[test]
fn eli5_lists_the_facts_under_the_summary_and_marks_those_not_checked() {
    let out = case(&explained());
    let want = "Where the log lives today\n\
                \n\
                facts it rests on:\n  \
                - the log is one file today (checked: event 1)\n  \
                - rocksdb needs a native build (not checked: its build is not run here)\n\
                \n\
                0: sqlite";
    assert!(out.text.contains(want), "{}", out.text);
    assert_eq!(
        out.json["explanation"]["facts"],
        serde_json::json!([
            {"fact": "the log is one file today", "checked": true, "how": "event 1"},
            {"fact": "rocksdb needs a native build", "checked": false,
             "how": "its build is not run here"},
        ])
    );
    assert!(out.json["explanation"].get("no_facts").is_none());

    let none = case(&explained_on_none());
    assert!(
        none.text.contains(
            "Where the log lives today\n\nfacts it rests on: none listed; \
             it asks which the person prefers\n\n0: sqlite"
        ),
        "{}",
        none.text
    );
    assert_eq!(
        none.json["explanation"]["no_facts"],
        "it asks which the person prefers"
    );
    assert_eq!(none.json["explanation"]["facts"], serde_json::json!([]));
}

/// `ris eli5 D-1` in `l`.
fn case(l: &Loaded) -> super::Output {
    eli5(l, &l.state.decisions[&DecisionId(1)], Styling::PLAIN)
}

#[test]
fn before_an_explanation_eli5_says_so_and_names_who_can_give_one() {
    let bare = case(&raised()).text;
    assert!(
        bare.contains("no explanation recorded") && bare.contains("ask heron"),
        "{bare}"
    );
}

#[test]
fn eli5_gives_the_whole_case_in_words_and_in_its_data() {
    let l = explained();
    let out = case(&l);
    for want in [
        "Where the log lives today",
        "0: sqlite  * recommended",
        "   + bundled, nothing to install",
        "   + one file",
        "   - one writer at a time",
        "1: rocksdb",
        "   + fast appends",
        "   - a native build",
        "why 0: Nothing to install, and one file to back up",
        "explained by agent heron",
        "ris decide D-1 --choose",
    ] {
        assert!(
            out.text.contains(want),
            "missing {want:?} in:\n{}",
            out.text
        );
    }
    let v = out.json;
    assert_eq!(
        v["explanation"]["options"][0]["pros"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(v["explanation"]["options"][1]["cons"][0], "a native build");
    assert_eq!(v["decision"]["explained"], true);

    // Taken, it can still be read.
    let taken = after(l, [decide(1, 0, "agreed")]);
    assert!(case(&taken).text.contains("taken by the person"));
}

/// The inbox stays terse and points at the drilldown; the summary
/// counts the decision, which is about no item, and points at the
/// walk-through.
#[test]
fn the_inbox_and_the_summary_point_at_the_case_and_do_not_give_it() {
    let l = explained();
    let person = Actor::Person;
    let queue = inbox(
        &l,
        &person,
        false,
        Vec::new(),
        &Held::default(),
        Styling::PLAIN,
    )
    .text;
    assert!(queue.contains("the full case: ris eli5 D-1"), "{queue}");
    assert!(!queue.contains("fast appends"), "no pros and cons: {queue}");

    let seats = never_run(&l, &[("heron", Role::Lead), ("wren", Role::Auditor)]);
    let text = summary(&l, &person, false, Vec::new(), seats, Styling::PLAIN).text;
    assert!(text.contains("1 open decision(s) in all"), "{text}");
    assert!(
        text.contains(
            "`ris decide` walks them; answer each with one of its options or with your own"
        ),
        "{text}"
    );
    assert!(
        !text.contains("fast appends"),
        "no pros and cons on the summary"
    );
}

/// A phase is shown under its id whichever way it was typed; that each
/// kind of id takes the hyphen as optional is the core's
/// (`ids::tests::the_hyphen_is_optional_on_input_and_always_shown`).
#[test]
fn a_phase_is_shown_by_its_id_typed_with_or_without_the_hyphen() {
    let l = raised();
    for typed in ["P1", "p-1", "P-1"] {
        let shown = show(&l, typed, &Actor::Person, Styling::PLAIN)
            .unwrap()
            .text;
        assert!(shown.starts_with("P-1"), "{typed}: {shown}");
    }
}
