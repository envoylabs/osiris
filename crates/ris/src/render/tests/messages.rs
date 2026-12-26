//! Where a seat reads its messages, on a log the test writes. `ris
//! inbox` shows by default only those about an item not yet merged,
//! retired or superseded and those sent since the open phase opened,
//! newest first, and counts the rest in one line naming `--all`. An
//! item's brief, as `ris claim` prints it, and `ris show` name the
//! messages about the item that the reader did not send.

use itertools::Itertools;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId};
use ris_core::primitives::{DecisionClass, MessageKind};
use ris_core::standard::ReaderPoint;
use serde_json::Value;

use super::brief::{BRIEF_MAX, BRIEF_MESSAGES, Rules, brief};
use super::{Held, MESSAGE_START, Output, inbox, show};
use crate::page_schema::validate_data;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, agent, claim, decide, explain, loaded, open, raise, read, retire, seat, send, text,
};

/// The built-in rules, as the brief names them in a project with no
/// rules file.
const RULES: Rules = Rules {
    path: None,
    content: "the rules",
};

/// The message ids in an array of messages, or of their ids.
fn ids(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().or_else(|| m["id"].as_str()).unwrap())
        .collect()
}

/// `ris inbox` as the seat `name`, with `--all` where `every`, for a
/// seat whose hand has nothing git is asked about.
fn inbox_of(l: &Loaded, name: &str, every: bool) -> Output {
    inbox(
        l,
        &agent(name),
        every,
        Vec::new(),
        &Held::default(),
        Styling::PLAIN,
    )
}

/// `ris show <id>` as `reader`.
fn shown(l: &Loaded, id: &str, reader: &Actor) -> Output {
    show(l, id, reader, Styling::PLAIN).unwrap()
}

/// heron is sent many messages in P-1, about an item that is then
/// retired, about one left over, and about no item; P-1 closes and
/// P-2 opens; one new message about P-2's ready item follows, and one
/// heron sends about it.
fn many_old_and_one_new() -> Loaded {
    let wren = || agent("wren");
    loaded(
        [
            open("first"),
            add("dropped work", Tag::Open),
            add("left over", Tag::Open),
        ]
        .into_iter()
        .chain((1..=5).map(|n| send(wren(), "heron", Some(1), &format!("old note {n}"))))
        .chain([
            send(wren(), "heron", None, "an old note about nothing"),
            send(wren(), "heron", Some(2), "a note on the left-over item"),
            retire(1, "not needed"),
            Command::PhaseClose,
            open("second"),
            add("this phase's work", Tag::Open),
            send(wren(), "heron", Some(3), "the interface is settled"),
            send(agent("heron"), "wren", Some(3), "heron's own note"),
        ]),
    )
}

#[test]
fn the_inbox_shows_the_new_message_first_and_counts_the_old() {
    let l = many_old_and_one_new();

    // M-1..M-5 are about a retired item and M-6 about none, all sent
    // before P-2 opened: earlier. M-7 is about I-2, which is not
    // settled, and M-8 was sent in P-2: current, newest first.
    let text = inbox_of(&l, "heron", false).text;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "holding nothing; see `ris ready`", "{text}");
    assert!(
        lines[1].starts_with("M-8 Handoff from agent wren about I-3: the interface is settled"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("M-7 Handoff from agent wren about I-2:"),
        "{text}"
    );
    assert_eq!(
        lines[3],
        "6 earlier message(s), about no open item and sent before P-2 opened: \
         `ris inbox --all` shows them",
        "{text}"
    );
    assert_eq!(lines.len(), 4, "{text}");
    assert!(!text.contains("old note"), "{text}");

    // --all shows them after the current ones, newest first.
    let text = inbox_of(&l, "heron", true).text;
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in:\n{text}"));
    assert!(at("M-8 ") < at("M-7 "));
    assert!(at("M-7 ") < at("earlier, about no open item and sent before P-2 opened:"));
    assert!(at("earlier, ") < at("M-6 "));
    assert!(at("M-6 ") < at("M-5 "));
    assert!(at("M-2 ") < at("M-1 "));
    assert!(!text.contains("`ris inbox --all` shows them"), "{text}");

    // The JSON keeps every message, oldest first, and carries the split
    // as added keys, the same with or without --all.
    for every in [false, true] {
        let v = inbox_of(&l, "heron", every).json;
        assert_eq!(
            ids(&v["messages"]),
            ["M-1", "M-2", "M-3", "M-4", "M-5", "M-6", "M-7", "M-8"],
            "{v}"
        );
        assert_eq!(ids(&v["current"]), ["M-8", "M-7"], "{v}");
        assert_eq!(v["earlier"], 6, "{v}");
    }
}

#[test]
fn a_seat_with_nothing_current_is_told_so_and_where_the_rest_are() {
    let l = loaded([
        open("first"),
        send(agent("wren"), "heron", None, "a note about nothing"),
        Command::PhaseClose,
    ]);

    // No phase is open, so only what is about open work is current.
    assert_eq!(
        inbox_of(&l, "heron", false).text.trim_end(),
        "holding nothing; see `ris ready`\nno current messages\n\
         1 earlier message(s), about no open item: `ris inbox --all` shows them"
    );
    assert_eq!(
        inbox_of(&l, "wren", false).text.trim_end(),
        "holding nothing; see `ris ready`\nno messages"
    );
}

#[test]
fn the_brief_names_the_messages_about_the_item_the_reader_did_not_send() {
    let l = after(many_old_and_one_new(), [claim(3, "heron")]);

    let (text, data) = brief(&l, ItemId(3), &agent("heron"), "lead", &RULES);
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in:\n{text}"));
    assert!(at("item:    I-3 this phase's work") < at("  messages, newest first"));
    assert!(text.contains("`ris show M-n` gives one in full"), "{text}");
    assert!(
        text.lines()
            .any(|l| l == "  M-8 Handoff from agent wren: the interface is settled"),
        "{text}"
    );
    // heron sent M-9; a seat is not told what it said itself.
    assert!(!text.contains("M-9"), "{text}");
    assert!(!text.contains("old note"), "{text}");
    let v = serde_json::to_value(&data).unwrap();
    assert_eq!(ids(&v["messages"]), ["M-8"], "{v}");
    assert_eq!(v["messages"][0]["kind"], "handoff");
    assert_eq!(v["messages_left_out"], 0);

    // ris show names them too, as the one who runs it reads them: wren
    // sent M-8 and sees heron's M-9; the person sees both.
    let text = shown(&l, "I-3", &agent("wren")).text;
    assert!(
        text.contains("M-9 Handoff from agent heron: heron's own note"),
        "{text}"
    );
    assert!(!text.contains("M-8"), "{text}");
    let v = shown(&l, "I-3", &Actor::Person).json;
    assert_eq!(ids(&v["messages"]), ["M-9", "M-8"], "{v}");
    assert_eq!(v["messages"][1]["body"], "the interface is settled");

    // A message of several lines is one line of the list; the JSON
    // keeps its text as it was sent.
    let l = after(
        l,
        [send(
            agent("wren"),
            "heron",
            Some(3),
            "first line\nsecond line",
        )],
    );
    let text = shown(&l, "I-3", &agent("heron")).text;
    assert!(
        text.contains("\n    M-10 Handoff from agent wren: first line second line\n"),
        "{text}"
    );
    let v = shown(&l, "I-3", &agent("heron")).json;
    assert_eq!(v["messages"][0]["body"], "first line\nsecond line");
}

/// The JSON of `ris inbox`, of `ris show` and of a claim's brief gives
/// each kind of message by the name the log holds for it.
#[test]
fn a_message_s_kind_in_json_is_its_name_in_the_log() {
    let kinds = [
        MessageKind::Handoff,
        MessageKind::InterfaceChanged,
        MessageKind::Question,
        MessageKind::Finding,
    ];
    let l = loaded(
        [open("first"), add("the work", Tag::Open)]
            .into_iter()
            .chain(kinds.map(|kind| Command::MessageSend {
                from: agent("wren"),
                to: seat("heron"),
                kind,
                about: Some(ItemId(1)),
                body: text("a note"),
            }))
            .chain([claim(1, "heron")]),
    );
    // Each message's id with its kind as the log names it: M-1 to M-4,
    // in the order they were sent.
    let logged: Vec<(String, Value)> = kinds
        .iter()
        .zip(1..)
        .map(|(kind, n)| (format!("M-{n}"), serde_json::to_value(kind).unwrap()))
        .collect();
    assert_eq!(logged[1].1, "interface_changed");
    // The views differ in the order they list messages in, which is not
    // what is checked here, so each list is read in the order of its ids.
    let kinds_of = |messages: &Value| -> Vec<(String, Value)> {
        messages
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (m["id"].as_str().unwrap().to_owned(), m["kind"].clone()))
            .sorted_by(|a, b| a.0.cmp(&b.0))
            .collect()
    };

    let inbox = inbox_of(&l, "heron", false).json;
    assert_eq!(kinds_of(&inbox["messages"]), logged, "{inbox}");
    let item = shown(&l, "I-1", &agent("heron")).json;
    assert_eq!(kinds_of(&item["messages"]), logged, "{item}");
    let message = shown(&l, "M-2", &agent("heron")).json;
    assert_eq!(message["kind"], "interface_changed", "{message}");
    let (_, data) = brief(&l, ItemId(1), &agent("heron"), "lead", &RULES);
    let data = serde_json::to_value(&data).unwrap();
    assert_eq!(kinds_of(&data["messages"]), logged, "{data}");
}

#[test]
fn the_brief_lists_the_newest_messages_and_counts_the_rest() {
    let long = "a note long enough that its start is all the brief shows ".repeat(4);
    let l = loaded(
        [open("first"), add("a busy item", Tag::Open)]
            .into_iter()
            .chain((1..=20).map(|n| send(agent("wren"), "heron", Some(1), &format!("{n}: {long}"))))
            .chain([claim(1, "heron")]),
    );

    let (text, data) = brief(&l, ItemId(1), &agent("heron"), "lead", &RULES);
    assert!(text.len() <= BRIEF_MAX, "{} bytes", text.len());
    let listed: Vec<&str> = text.lines().filter(|l| l.starts_with("  M-")).collect();
    assert_eq!(listed.len(), BRIEF_MESSAGES, "{text}");
    // Newest first, each cut to the start of its text.
    assert!(
        listed[0].starts_with("  M-20 Handoff from agent wren: 20: a note"),
        "{text}"
    );
    assert!(listed.iter().all(|l| l.ends_with('…')), "{text}");
    assert!(
        listed
            .iter()
            .all(|l| l.split_once(": ").unwrap().1.chars().count() == MESSAGE_START),
        "{text}"
    );
    let older = format!(
        "  and {} older message(s): ris show I-1",
        20 - BRIEF_MESSAGES
    );
    assert!(text.lines().any(|l| l == older), "{text}");
    let v = serde_json::to_value(&data).unwrap();
    assert_eq!(v["messages"].as_array().unwrap().len(), BRIEF_MESSAGES);
    assert_eq!(v["messages_left_out"], 20 - BRIEF_MESSAGES);
    // ris show lists every one.
    let v = shown(&l, "I-1", &agent("heron")).json;
    assert_eq!(v["messages"].as_array().unwrap().len(), 20);
}

/// The schema states the brief's limit in words, for a reader with no
/// access to the code: it is the limit the brief is built with.
#[test]
fn the_schema_states_how_many_messages_a_brief_lists() {
    let doc = crate::schema::document();
    let said = doc["$defs"]["Brief"]["properties"]["messages"]["description"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        said.ends_with(&format!("at most {BRIEF_MESSAGES}.")),
        "{said}"
    );
}

/// heron's inbox where wren's finding M-1 carried a failed reading of
/// heron's D-1, once `then` has happened after the reading.
fn inbox_after_the_reading(then: &[Command]) -> Output {
    let raised = raise(
        agent("heron"),
        None,
        DecisionClass::Substantive,
        "Does the merge wait for the person?",
        &["It waits, as it does now", "It goes on"],
    );
    let l = loaded(
        [
            open("measure the decisions"),
            raised,
            explain(1, agent("heron")),
            read(1, "wren", &[ReaderPoint::OneThing]),
        ]
        .into_iter()
        .chain(then.iter().cloned()),
    );
    inbox_of(&l, "heron", false)
}

/// What heron's inbox says under wren's finding M-1, a failed reading
/// of heron's D-1, once `then` has happened after the reading: the
/// lines after the finding's one line of text.
fn under_the_finding(then: &[Command]) -> String {
    let text = inbox_after_the_reading(then).text;
    let at = text
        .find("M-1 Finding from agent wren: ")
        .unwrap_or_else(|| panic!("the finding in:\n{text}"));
    text[at..].lines().skip(1).join("\n")
}

/// The finding of a failed reading asks its raiser to attach the case
/// again while the decision is in the person's queue and has no case
/// since the reading, and asks nothing once the case is attached again
/// or the person has taken the decision, when `explain` is refused.
#[test]
fn a_findings_next_line_follows_the_decisions_state() {
    let next = "next: attach its case again with `ris decision explain D-1`, opening with the \
                question and each option restated in plain words; it is read again then";
    assert_eq!(under_the_finding(&[]), next);
    assert_eq!(under_the_finding(&[explain(1, agent("heron"))]), "");
    assert_eq!(under_the_finding(&[decide(1, 0, "it waits")]), "");
}

/// The JSON of the inbox gives the same step as the text, under
/// `case_again`, in the same three states: the decision, the finding's
/// message and the words, while the case is to be attached again; the
/// key left out once it is attached again or the decision is taken.
#[test]
fn the_inbox_json_gives_a_findings_next_step_as_the_text_does() {
    let waiting = inbox_after_the_reading(&[]).json;
    validate_data("inbox", &waiting);
    assert_eq!(
        waiting["case_again"],
        serde_json::json!([{
            "decision": "D-1",
            "finding": "M-1",
            "next": "attach its case again with `ris decision explain D-1`, opening with the \
                     question and each option restated in plain words; it is read again then",
        }]),
        "{waiting}"
    );
    for then in [explain(1, agent("heron")), decide(1, 0, "it waits")] {
        let v = inbox_after_the_reading(&[then]).json;
        validate_data("inbox", &v);
        assert!(v.get("case_again").is_none(), "{v}");
    }
}
