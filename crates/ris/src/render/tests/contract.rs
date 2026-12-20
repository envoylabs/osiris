//! The `--json` data of each command a function here builds from the
//! loaded log, on a log the test writes through the core
//! (`crate::written`), with no store and no process: each held to the
//! committed schema with its objects closed, and the top-level keys of
//! the data a client reads most pinned, so that changing them is a
//! deliberate format change. Which commands these are is stated once,
//! in `crate::built_from_a_log`; the schema's process test
//! (`tests/schema.rs`) runs every other command of the schema.

use std::collections::BTreeSet;

use ris_core::command::{Choice, Command, Tag};
use ris_core::ids::{ActionId, Actor, CommitHash, DecisionId, EvidenceId, Hash, ItemId, PhaseId};
use ris_core::primitives::{DecisionClass, MessageKind, PushSource};
use serde_json::{Value, json};

use super::{Held, Scope, audit_queue, eli5, follow_ups, inbox, metrics, ready, report, show};
use crate::built_from_a_log::COMMANDS;
use crate::config::Role;
use crate::page_schema::validate_data;
use crate::project::Loaded;
use crate::written::{
    add, after, agent, claim, depending, done, loaded, never_run, open, raise, retire, seat,
    supersede, text,
};

/// The seats of the project the log is written for, none of which has
/// run.
const SEATS: &[(&str, Role)] = &[
    ("heron", Role::Lead),
    ("rook", Role::Builder),
    ("wren", Role::Auditor),
];

/// One command's data, as the schema names the command.
type Data = (&'static str, Value);

/// `ris show <id>` as the person reads it.
fn shown(l: &Loaded, id: &str) -> Value {
    show(l, id, &Actor::Person)
        .unwrap_or_else(|e| panic!("ris show {id}: {e}"))
        .json
}

/// `ris inbox` as `actor` reads it.
fn inbox_of(l: &Loaded, actor: &Actor) -> Value {
    inbox(l, actor, false, Vec::new(), &Held::default()).json
}

/// `ris eli5 D-<n>`.
fn eli5_of(l: &Loaded, n: u32) -> Value {
    eli5(l, &l.state.decisions[&DecisionId(n)]).json
}

/// `ris summary` as `actor`, with `--all` where `all`.
fn summary_of(l: &Loaded, actor: &Actor, all: bool) -> Value {
    super::summary(l, actor, all, Vec::new(), never_run(l, SEATS)).json
}

/// heron's `ris release I-<item>`.
fn release(item: u32) -> Command {
    Command::Release {
        item: ItemId(item),
        by: agent("heron"),
    }
}

/// heron's `ris decision explain D-<n>`, for and against its two
/// options.
fn explain(n: u32) -> Command {
    Command::Explain {
        decision: DecisionId(n),
        by: agent("heron"),
        summary: text("Where it lives today"),
        pros: vec![(0, text("small")), (1, text("fast"))],
        cons: vec![(0, text("slow"))],
        why: text("Speed matters here"),
    }
}

/// heron's `ris decision rewrite D-<n>`, after it was sent back.
fn rewrite(n: u32) -> Command {
    Command::Rewrite {
        decision: DecisionId(n),
        by: agent("heron"),
        question: text("Which store keeps the log?"),
        options: vec![text("a file"), text("sqlite")],
        recommended: 1,
        summary: text("Where the log lives today"),
        pros: vec![(0, text("small")), (1, text("fast"))],
        cons: Vec::new(),
        why: text("Speed matters here"),
    }
}

/// The person's `ris action raise <what> --done-when <when>`, holding up
/// `blocks` and shaping `informs`.
fn action(what: &str, when: &str, blocks: &[u32], informs: &[u32]) -> Command {
    Command::RaiseAction {
        by: Actor::Person,
        what: text(what),
        done_when: text(when),
        blocks: blocks.iter().copied().map(ItemId).collect(),
        informs: informs.iter().copied().map(ItemId).collect(),
    }
}

/// The person's `ris action done A-<n>`, with a note or with the
/// evidence of the check that closed it.
fn action_done(n: u32, note: Option<&str>) -> Command {
    Command::ActionDone {
        action: ActionId(n),
        by: Actor::Person,
        evidence: match note {
            Some(_) => Vec::new(),
            None => vec![EvidenceId(Hash::ZERO)],
        },
        note: note.map(text),
    }
}

/// The person's `ris item phase I-<item> <phase>`.
fn tag(item: u32, phase: Option<u32>) -> Command {
    Command::Tag {
        item: ItemId(item),
        phase: phase.map(PhaseId),
        actor: Actor::Person,
    }
}

/// The log of a phase that goes through every kind of record a view
/// shows, and the next phase after it, with what each view gives along
/// the way, as the schema's process test once ran each command. Each
/// stage's views are taken before the next stage is written.
fn every_view() -> Vec<Data> {
    let person = Actor::Person;
    let heron = agent("heron");
    let claimed = loaded([
        open("fit the schema"),
        add("the work", Tag::Open),
        add("to be replaced", Tag::Open),
        add("the replacement", Tag::Open),
        add("cannot pass", Tag::Open),
        depending("waits", Tag::Open, &[1]),
        supersede(2, 3),
        claim(1, "heron"),
        release(1),
        claim(1, "heron"),
    ]);
    let first: Vec<Data> = vec![
        ("report", report(&claimed).json),
        ("ready", ready(&claimed, &person).json),
        ("ready", ready(&claimed, &heron).json),
    ];

    // One decision taken as it is raised, one for the person with its
    // case, sent back as unclear.
    let sent_back = after(
        claimed,
        [
            raise(
                heron.clone(),
                Some(1),
                DecisionClass::Mechanical,
                "Which shape?",
                &["a", "b"],
            ),
            raise(
                heron.clone(),
                Some(1),
                DecisionClass::Substantive,
                "Which engine?",
                &["one", "two"],
            ),
            explain(2),
            Command::SendBack {
                decision: DecisionId(2),
                by: Actor::Person,
                why: text("What is an engine here?"),
            },
        ],
    );
    let heron_inbox = inbox_of(&sent_back, &heron);
    assert_eq!(
        heron_inbox["sent_back"][0]["id"], "D-2",
        "a decision sent back is in its raiser's inbox: {heron_inbox}"
    );
    let second: Vec<Data> = vec![
        ("eli5", eli5_of(&sent_back, 2)),
        ("eli5", eli5_of(&sent_back, 1)),
        ("inbox", heron_inbox),
    ];

    // Written again it is back in the person's queue, and its item is
    // set aside on it.
    let rewritten = after(sent_back, [rewrite(2)]);
    let queue = crate::decide::queue_output(&rewritten).json;
    assert_eq!(
        queue["queue"][0]["decision"]["id"], "D-2",
        "written again, it is in the person's queue: {queue}"
    );
    let aside = shown(&rewritten, "I-1");
    assert_eq!(aside["blocked_on"][0]["kind"], "decision", "{aside}");
    let third: Vec<Data> = vec![
        ("decide", queue),
        (
            "metrics",
            metrics::item(&rewritten, &rewritten.state.items[&ItemId(1)]).json,
        ),
        ("metrics", metrics::phase(&rewritten, PhaseId(1)).json),
        ("show", aside),
    ];

    // Answered outside its options, D-2 waits for a follow-up.
    let answered = after(
        rewritten,
        [Command::Decide {
            decision: DecisionId(2),
            by: Actor::Person,
            chosen: Choice::Other(text("a third")),
            rationale: text("neither"),
        }],
    );
    let queued = follow_ups(&answered).json;
    assert_eq!(queued["follow_ups"][0]["id"], "D-2", "{queued}");
    let fourth: Vec<Data> = vec![("decision follow-ups", queued)];

    // Followed up with nothing to build, I-1 is taken again; then two
    // person actions, one that shapes I-1 and one that holds I-3 up.
    let with_actions = after(
        answered,
        [
            Command::FollowUpTake {
                decision: DecisionId(2),
                by: heron.clone(),
            },
            Command::FollowUpReturn {
                decision: DecisionId(2),
                by: heron.clone(),
            },
            Command::FollowUpRecord {
                decision: DecisionId(2),
                by: heron.clone(),
                items: Vec::new(),
                why: Some(text("I-1 carries it")),
            },
            claim(1, "heron"),
            action("look at it", "looked", &[], &[1]),
            action("grant access", "granted", &[3], &[]),
        ],
    );
    let fifth: Vec<Data> = vec![
        ("inbox", inbox_of(&with_actions, &person)),
        ("show", shown(&with_actions, "A-2")),
    ];

    // One action closed by its check, one done by hand; then a message.
    let messaged = after(
        with_actions,
        [
            Command::SetActionCheck {
                action: ActionId(1),
                by: Actor::Person,
                check: text("true"),
            },
            action_done(1, None),
            action_done(2, Some("granted")),
            Command::MessageSend {
                from: heron.clone(),
                to: seat("wren"),
                kind: MessageKind::Question,
                about: Some(ItemId(1)),
                body: text("settled?"),
            },
        ],
    );
    let sixth: Vec<Data> = vec![
        ("show", shown(&messaged, "A-1")),
        ("show", shown(&messaged, "A-2")),
        ("inbox", inbox_of(&messaged, &heron)),
        ("inbox", inbox_of(&messaged, &agent("wren"))),
        ("inbox", inbox_of(&messaged, &person)),
        ("show", shown(&messaged, "M-1")),
    ];

    // I-1 done and merged, for the auditor's queue.
    let merged = after(
        messaged,
        [
            done(1, "heron"),
            Command::Merge {
                item: ItemId(1),
                commit: CommitHash("c1".to_owned()),
            },
        ],
    );
    let audit = audit_queue(&merged, &agent("wren"), Scope::Open(Some(PhaseId(1))), None).json;
    assert_eq!(audit["queue"][0]["id"], "I-1", "{audit}");
    let seventh: Vec<Data> = vec![
        ("audit", audit),
        ("show", shown(&merged, "I-1")),
        ("show", shown(&merged, "D-1")),
        ("show", shown(&merged, "D-2")),
        ("show", shown(&merged, "P-1")),
    ];

    // Reviewed; then the phase closed and pushed.
    let audited = after(
        merged,
        [Command::Audit {
            item: ItemId(1),
            by: seat("wren"),
        }],
    );
    let eighth: Vec<Data> = vec![
        ("summary", summary_of(&audited, &person, false)),
        ("summary", summary_of(&audited, &person, true)),
        ("summary", summary_of(&audited, &heron, false)),
        ("report", report(&audited).json),
    ];
    let closed = after(
        audited,
        [
            Command::PhaseReview {
                by: Actor::Person,
                tip: None,
            },
            Command::PhaseClose,
            Command::PhasePushed {
                phase: PhaseId(1),
                pushed_at: 1_893_456_000,
                source: PushSource::ByHand,
            },
        ],
    );
    let ninth: Vec<Data> = vec![("report", report(&closed).json)];

    // A next phase, and an item from the backlog brought into it, tagged
    // for a later phase and for none, then retired.
    let next = after(closed, [open("the next")]);
    let backlog = ready(&next, &person).json;
    assert_eq!(backlog["ready"][0]["id"], "I-3", "{backlog}");
    let tagged = after(
        next,
        [
            Command::BringIn {
                item: ItemId(3),
                actor: Actor::Person,
            },
            tag(3, Some(9)),
            tag(3, None),
            add("for a later phase", Tag::Phase(PhaseId(9))),
        ],
    );
    let tenth: Vec<Data> = vec![("ready", backlog), ("show", shown(&tagged, "I-3"))];
    let retired = after(tagged, [retire(3, "not wanted")]);
    let gone = shown(&retired, "I-3");
    assert_eq!(gone["retired_reason"], "not wanted", "{gone}");
    let last: Vec<Data> = vec![("show", gone), ("report", report(&retired).json)];

    [
        first, second, third, fourth, fifth, sixth, seventh, eighth, ninth, tenth, last,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Every view of the log fits the committed schema, and every command
/// whose data is built from the log is among them.
#[test]
fn the_data_each_view_builds_from_the_log_fits_the_committed_schema() {
    let views = every_view();
    for (command, data) in &views {
        validate_data(command, data);
    }
    let validated: BTreeSet<&str> = views.iter().map(|(command, _)| *command).collect();
    assert_eq!(validated, COMMANDS.iter().copied().collect::<BTreeSet<_>>());
}

/// The top-level keys of a JSON object, in order.
fn keys(v: &Value) -> Vec<&str> {
    v.as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

/// The top-level keys of the data a client reads most, on a phase whose
/// one item is set aside on a decision for the person; and actors are
/// typed, not prose.
#[test]
fn the_keys_of_the_data_a_client_reads_most_are_pinned() {
    let person = Actor::Person;
    let l = loaded([
        open("contract"),
        add("a task", Tag::Open),
        claim(1, "heron"),
        raise(
            agent("heron"),
            Some(1),
            DecisionClass::Substantive,
            "q",
            &["a", "b"],
        ),
    ]);
    let pinned: [(&str, Value, &[&str]); 7] = [
        ("ready", ready(&l, &person).json, &["ready"]),
        (
            "inbox",
            inbox_of(&l, &person),
            &["actions", "checks", "decisions"],
        ),
        (
            "summary",
            summary_of(&l, &person, false),
            &[
                "all",
                "carried_over",
                "checks",
                "graph",
                "inbox",
                "next_phase",
                "phase_state",
                "ready",
                "report",
                "seats",
                "supervisor",
            ],
        ),
        (
            "report",
            report(&l).json,
            &[
                "answered_outside_options",
                "items",
                "log",
                "mechanical",
                "merged_ahead",
                "messages",
                "phase",
                "previous_report",
                "report",
                "retired",
                "substantive",
                "tally",
            ],
        ),
        (
            // I-1 is blocked on D-1 here, so it carries what blocks it.
            "show I-1",
            shown(&l, "I-1"),
            &[
                "audited_by",
                "blocked_on",
                "check_runs",
                "checks",
                "decisions",
                "depends_on",
                "goal",
                "id",
                "messages",
                "metrics",
                "phase",
                "reworked_by",
                "state",
                "tokens",
            ],
        ),
        (
            "show D-1",
            shown(&l, "D-1"),
            &[
                "about",
                "by",
                "class",
                "explained",
                "id",
                "options",
                "question",
                "raised_at_event",
                "recommended",
                "state",
            ],
        ),
        ("eli5 D-1", eli5_of(&l, 1), &["decision", "explanation"]),
    ];
    for (command, data, want) in &pinned {
        assert_eq!(keys(data), *want, "ris --json {command}");
    }
    assert_eq!(
        shown(&l, "D-1")["by"],
        json!({ "kind": "agent", "seat": "heron" })
    );
    let taken = after(l, [crate::written::decide(1, 0, "ok")]);
    assert_eq!(
        shown(&taken, "D-1")["taken_by"],
        json!({ "kind": "person" })
    );
}
