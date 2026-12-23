//! What a view prints in colour is what it prints plain, with colour
//! around some of its words: the choice of [`Styling`] changes no word,
//! no space and no line, and leaves the JSON as it is.

use ris_core::command::Tag;
use ris_core::ids::Actor;
use ris_core::primitives::DecisionClass;

use super::{Held, inbox, ready, report, show, summary};
use crate::config::Role;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, agent, claim, decide, done, loaded, merge, never_run, open, raise,
};

/// P-1 with an item merged, one set aside on a substantive decision
/// open about it, one ready, one claimed, and a second substantive
/// decision taken: every kind of word a view colours is printed
/// somewhere.
fn every_colour() -> Loaded {
    let l = loaded([
        open("colours"),
        add("first", Tag::Open),
        add("needs a judgement", Tag::Open),
        add("left ready", Tag::Open),
        add("in hand", Tag::Open),
        claim(1, "heron"),
        done(1, "heron"),
        merge(1),
        claim(4, "heron"),
        claim(2, "heron"),
        raise(
            agent("heron"),
            Some(2),
            DecisionClass::Substantive,
            "which way?",
            &["a", "b"],
        ),
        raise(
            agent("heron"),
            None,
            DecisionClass::Substantive,
            "and this?",
            &["c", "d"],
        ),
    ]);
    after(l, [decide(2, 1, "d it is")])
}

/// `s` with each ANSI escape sequence taken out: the escape, the `[`,
/// its parameters and its final byte.
fn without_escapes(s: &str) -> String {
    s.split('\x1b')
        .enumerate()
        .map(|(n, part)| {
            if n == 0 {
                part
            } else {
                let end = part
                    .char_indices()
                    .skip(1)
                    .find(|(_, c)| ('@'..='~').contains(c))
                    .map_or(part.len(), |(at, c)| at + c.len_utf8());
                &part[end..]
            }
        })
        .collect()
}

/// Whether `before` ends in an escape sequence that sets a style
/// (`ESC [ <digits and semicolons> m`), so that what follows it is
/// styled.
fn after_an_escape(before: &str) -> bool {
    before.strip_suffix('m').is_some_and(|rest| {
        rest.rfind("\x1b[").is_some_and(|at| {
            rest[at + 2..]
                .chars()
                .all(|c| c == ';' || c.is_ascii_digit())
        })
    })
}

/// Each view, as (name, coloured, plain): its text and its JSON.
fn views(l: &Loaded) -> Vec<(&'static str, super::Output, super::Output)> {
    let person = Actor::Person;
    let seats = || never_run(l, &[("heron", Role::Lead)]);
    let both = |f: &dyn Fn(Styling) -> super::Output| (f(Styling::COLOURED), f(Styling::PLAIN));
    [
        ("ready", both(&|s| ready(l, &person, s))),
        ("report", both(&|s| report(l, s))),
        ("show", both(&|s| show(l, "D-1", &person, s).unwrap())),
        (
            "inbox",
            both(&|s| inbox(l, &person, false, Vec::new(), &Held::default(), s)),
        ),
        (
            "seat's inbox",
            both(&|s| inbox(l, &agent("heron"), false, Vec::new(), &Held::default(), s)),
        ),
        (
            "summary",
            both(&|s| summary(l, &person, false, Vec::new(), seats(), s)),
        ),
        (
            "summary --all",
            both(&|s| summary(l, &person, true, Vec::new(), seats(), s)),
        ),
    ]
    .into_iter()
    .map(|(name, (coloured, plain))| (name, coloured, plain))
    .collect()
}

#[test]
fn a_view_in_colour_is_the_plain_view_with_colour_around_its_words() {
    let l = every_colour();
    for (name, coloured, plain) in views(&l) {
        assert!(
            !plain.text.contains('\x1b'),
            "{name}: plain has an escape:\n{}",
            plain.text
        );
        assert_eq!(
            without_escapes(&coloured.text),
            plain.text,
            "{name}: the coloured text, its escapes taken out"
        );
        assert_eq!(coloured.json, plain.json, "{name}: the JSON");
    }
}

/// The views that print a coloured word print it coloured: the state
/// word of an item, the heading of a section, the mark on a
/// recommendation and the footer.
#[test]
fn the_coloured_view_colours_its_words() {
    let l = every_colour();
    let coloured: Vec<(&str, String)> = views(&l)
        .into_iter()
        .map(|(name, coloured, _)| (name, coloured.text))
        .collect();
    let of = |name: &str| {
        coloured
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| t.clone())
            .unwrap()
    };
    for (name, word) in [
        ("ready", "ready"),
        ("report", "merged"),
        ("report", "substantive decisions"),
        ("show", "*"),
        ("inbox", "1 decision(s) waiting"),
        ("seat's inbox", "claimed"),
        ("summary --all", "== report =="),
    ] {
        let text = of(name);
        assert!(
            text.match_indices(word)
                .any(|(at, _)| after_an_escape(&text[..at])),
            "{name}: {word:?} is not coloured in:\n{text}"
        );
    }
    let summary = of("summary");
    assert!(
        summary.contains("\x1b[2m--\n"),
        "the summary's footer is dimmed:\n{summary}"
    );
}

#[test]
fn escapes_are_taken_out_and_nothing_else() {
    assert_eq!(without_escapes("plain"), "plain");
    assert_eq!(without_escapes(&Styling::COLOURED.state("ready")), "ready");
    assert_eq!(without_escapes("a\x1b[1;32mb\x1b[0mc"), "abc");
}
