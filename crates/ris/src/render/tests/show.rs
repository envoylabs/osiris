use super::*;
use crate::written;

fn row(shared: ModelTokens) -> TokensRow<'static> {
    TokensRow {
        seat: AgentName("rook".to_owned()),
        model: None,
        exact: None,
        shared: vec![(vec![ItemId(1), ItemId(2)], shared)],
    }
}

/// An item no run gave tokens exactly has none of a kind the tool
/// reports, and nothing known of a kind it does not: a tool that gives
/// no spend shows none, never a spend of zero.
#[test]
fn an_item_with_no_exact_share_has_no_value_where_the_tool_reports_none() {
    // The OpenAI CLI reports output and no spend.
    let codex = row(ModelTokens {
        input: 9,
        output: Some(2),
        ..ModelTokens::default()
    })
    .into_json();
    assert_eq!(codex.exact.output, Some(0));
    assert_eq!(codex.exact.spend_nano_usd, None);
    assert_eq!(codex.exact.reasoning_output, None);

    // Claude Code reports a spend.
    let claude = row(ModelTokens {
        input: 9,
        output: Some(2),
        spend_nano_usd: Some(5),
        ..ModelTokens::default()
    })
    .into_json();
    assert_eq!(claude.exact.spend_nano_usd, Some(0));
    assert_eq!(claude.exact.input, 0);
}

/// `ris show <id>` as the person reads it.
fn shown(l: &Loaded, id: &str) -> Output {
    show(l, id, &Actor::Person, crate::style::Styling::PLAIN).unwrap()
}

/// Two items retired in one command each show the one reason, in the
/// text and as data, and the state retired.
#[test]
fn a_retired_item_shows_its_reason_and_its_state() {
    let l = written::loaded([
        written::open("retire"),
        written::add("base", ris_core::command::Tag::Open),
        written::depending("built on base", ris_core::command::Tag::Open, &[1]),
        written::retire_all(&[1, 2, 1], "the client dropped it"),
    ]);
    for item in ["I-1", "I-2"] {
        let out = shown(&l, item);
        assert!(
            out.text.contains("\n  retired: the client dropped it\n"),
            "{}",
            out.text
        );
        assert_eq!(out.json["state"], "retired", "{}", out.json);
        assert_eq!(out.json["retired_reason"], "the client dropped it");
    }
}

/// An item that reworks merged work names it, the merged item names the
/// item that reworks it, and the link is no dependency: neither waits.
#[test]
fn a_rework_is_shown_at_both_ends() {
    let l = written::loaded([
        written::open("rework"),
        written::add("first", ris_core::command::Tag::Open),
        written::claim(1, "heron"),
        written::done(1, "heron"),
        written::merge(1),
        written::reworking("fix first", 1),
    ]);
    let fix = shown(&l, "I-2");
    assert!(fix.text.contains("\n  reworks: I-1\n"), "{}", fix.text);
    assert_eq!(fix.json["state"], "ready");
    assert_eq!(fix.json["reworks"], "I-1");
    assert_eq!(fix.json["depends_on"], serde_json::json!([]));
    assert_eq!(fix.json["reworked_by"], serde_json::json!([]));
    let merged = shown(&l, "I-1");
    assert!(
        merged.text.contains("\n  reworked by: I-2\n"),
        "{}",
        merged.text
    );
    assert_eq!(merged.json["reworked_by"], serde_json::json!(["I-2"]));
}

/// An item shows who added it, the person or a seat, in the text and as
/// data, and one whose adding was written before the log recorded that
/// says it is not recorded, with no key in the data.
#[test]
fn an_item_shows_who_added_it_or_that_it_is_not_recorded() {
    let l = written::loaded([
        written::open("who added"),
        written::add("by the person", ris_core::command::Tag::Open),
        written::added_by("by a seat", Actor::Agent(written::seat("heron"))),
    ]);
    let person = shown(&l, "I-1");
    assert!(
        person.text.contains("\n  added by: the person\n"),
        "{}",
        person.text
    );
    assert_eq!(
        person.json["added_by"],
        serde_json::json!({"kind": "person"})
    );
    let seat = shown(&l, "I-2");
    assert!(
        seat.text.contains("\n  added by: agent heron\n"),
        "{}",
        seat.text
    );
    assert_eq!(
        seat.json["added_by"],
        serde_json::json!({"kind": "agent", "seat": "heron"})
    );
    let older = crate::render::metrics::tests::loaded(vec![
        ris_core::event::Structure::PhaseOpened {
            phase: ris_core::ids::PhaseId(1),
        },
        crate::render::metrics::tests::added(1, 1, None),
    ]);
    let unrecorded = shown(&older, "I-1");
    assert!(
        unrecorded.text.contains("\n  added by: not recorded\n"),
        "{}",
        unrecorded.text
    );
    assert!(
        unrecorded.json.get("added_by").is_none(),
        "{}",
        unrecorded.json
    );
}

/// An item shows the phase it is tagged for, or that it has none, in
/// its first line and as data.
#[test]
fn an_item_shows_its_phase_or_none() {
    use ris_core::command::Tag;
    use ris_core::ids::PhaseId;
    let l = written::loaded([
        written::add("someday", Tag::None),
        written::add("first", Tag::Phase(PhaseId(1))),
    ]);
    let none = shown(&l, "I-1");
    assert!(
        none.text.starts_with("I-1 ready  (no phase)\n"),
        "{}",
        none.text
    );
    assert!(none.json["phase"].is_null(), "{}", none.json);
    let tagged = shown(&l, "I-2");
    assert!(
        tagged.text.starts_with("I-2 ready  (phase P-1)\n"),
        "{}",
        tagged.text
    );
    assert_eq!(tagged.json["phase"], "P-1");
}

/// An item shows the checks it is held to, in order, or none.
#[test]
fn an_item_shows_its_checks_or_none() {
    let l = written::loaded([
        written::open("checks"),
        written::checked("all of them", &["build", "test"]),
        written::checked("one", &["test"]),
        written::checked("none, done on evidence", &[]),
    ]);
    for (item, checks) in [("I-1", "build, test"), ("I-2", "test"), ("I-3", "none")] {
        let text = shown(&l, item).text;
        assert!(
            text.contains(&format!("\n  checks: {checks}\n")),
            "{item}: {text}"
        );
    }
}

/// An item set aside on a decision lists it as open, and once the person
/// sent it back, as sent back to its raiser.
#[test]
fn an_item_lists_a_decision_sent_back_as_that_and_not_as_open() {
    let raised = written::loaded([
        written::open("decisions"),
        written::add("the store", ris_core::command::Tag::Open),
        written::claim(1, "heron"),
        written::raise(
            written::agent("heron"),
            Some(1),
            ris_core::primitives::DecisionClass::Substantive,
            "which way",
            &["a", "b"],
        ),
    ]);
    let open = shown(&raised, "I-1").text;
    assert!(
        open.contains("which way  → open  (agent heron, I-1)"),
        "{open}"
    );

    let sent_back = written::after(raised, [written::send_back(1, "which ways?")]);
    let text = shown(&sent_back, "I-1").text;
    assert!(
        text.contains(
            "which way  → sent back to agent heron to be written again  (agent heron, I-1)"
        ),
        "{text}"
    );
}

/// The item a person action blocks shows it as what it is set aside on;
/// the action shows its check while open, and once done its note.
#[test]
fn a_person_action_is_shown_with_its_check_and_once_done_its_note() {
    let raised = written::loaded([
        written::open("actions"),
        written::add("the runner", ris_core::command::Tag::Open),
        written::raise_action("add a builder seat", "ris status lists it", &[1], &[]),
        written::action_check(1, "grep -q rook .osiris/config.toml"),
    ]);
    assert_eq!(
        shown(&raised, "I-1").json["blocked_on"],
        serde_json::json!([{ "kind": "action", "id": "A-1" }])
    );
    let open = shown(&raised, "A-1");
    assert!(open.text.contains("check: grep -q rook"), "{}", open.text);
    assert_eq!(open.json["state"], "open");

    let done = shown(
        &written::after(raised, [written::action_done(1, "rook added")]),
        "A-1",
    );
    assert!(done.text.contains("done: rook added"), "{}", done.text);
    assert_eq!(done.json["state"], "done");
    assert_eq!(done.json["note"], "rook added");
}
