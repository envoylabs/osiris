//! The progress page's script, run: the page `embed` writes is taken
//! apart into its markup, its document and its script, and the script
//! runs in a JavaScript engine against the stand-in for the browser
//! (`crate::page_stand_in`) with the page's own helpers
//! (`progress_page.js`). Each test gives it one document and then a
//! changed one, through the function a window would call. The script
//! that asks the window for documents (`crate::follow`) is tested on its
//! own; here, only that the page carries it and hands it that function.

use serde_json::{Value, json};

use super::*;
use crate::page_stand_in::{Page, parts, set, with};
use crate::progress::STALE_AFTER;
use crate::render::work::SHARED;
use crate::written::{at_checks, running_test};

/// The progress page's helpers for the stand-in.
const HELPERS: &str = include_str!("progress_page.js");

/// The id of the element that holds the first document.
const DATA: &str = "progress-data";

/// The page with `doc` as its first document, its script replaced by
/// `change` of it. The stand-in runs only the page's last script, so
/// what the views share, which the page carries in a script of its own
/// (`the_page_carries_what_the_views_share`), is loaded before it.
fn run_with(doc: &Value, change: &dyn Fn(&str) -> String) -> Result<Page, String> {
    let html = embed(doc);
    let (_, _, script) = parts(&html, DATA);
    Page::run(&html, DATA, &format!("{SHARED}{HELPERS}"), &change(script))
}

/// The page written on its own carries what the views share, once, in a
/// script element of its own.
#[test]
fn the_page_carries_what_the_views_share() {
    let html = embed(&first());
    assert_eq!(html.matches(SHARED).count(), 1);
    assert!(html.contains(&format!("<script>{SHARED}</script>")));
}

/// The page with `doc` as its first document.
fn run(doc: &Value) -> Page {
    run_with(doc, &str::to_owned).unwrap_or_else(|e| panic!("the script threw: {e}"))
}

/// Give the page a later document, as a window does.
fn show(page: &Page, doc: &Value) {
    page.act(&format!("window.showProgress({doc})"));
}

/// A time in the log: a fixed one, so nothing here reads the clock.
const AT: u64 = 1_765_000_000_000;

fn evidence(n: u8) -> String {
    format!("E-{}", format!("{n:02x}").repeat(32))
}

fn seat(name: &str) -> Value {
    json!({"kind": "agent", "seat": name})
}

/// rook's decision D-1 about I-2, open.
fn d1() -> Value {
    json!({"id": "D-1", "class": "substantive", "by": seat("rook"), "about": "I-2",
           "question": "which store?", "options": ["a", "b"], "recommended": 0,
           "state": "open", "sent_back": null, "explained": false, "taken_by": null,
           "chosen": null, "rationale": null, "other": null})
}

/// heron's handoff M-4 to rook about I-2, over two lines.
fn m4() -> Value {
    json!({"id": "M-4", "from": seat("heron"), "to": "rook", "kind": "handoff", "about": "I-2",
           "body": "Resume once I-3 merges.\nIts store is the one D-1 picks."})
}

/// A phase with four items: one merged, one set aside on a decision,
/// one claimed whose check fails, and one waiting on it; two seats, one
/// running and one stopped; the latest three events.
fn first() -> Value {
    json!({
        "phase": {"id": "P-2", "goal": "show the progress", "state": "open", "branch": null},
        "phase_state": {
            "phase": "P-2",
            "line": "1 of 4 items merged; 1 in progress (heron on I-3); 1 set aside; 1 not started",
            "items": 4, "merged": 1,
            "in_progress": [{"item": "I-3", "seat": "heron"}],
            "set_aside": ["I-2"], "not_started": 1,
            "open_decisions": ["D-1"], "retire_requests": [], "sent_back": [], "follow_ups": 0,
            "faults": [], "running": ["heron"],
            "ready_to_close": false, "reviewed": false, "reviews": [],
            "spot_check": {"state": "missing"}, "after_merge": []
        },
        "next_phase": null,
        "items": [
            {"id": "I-1", "goal_start": "The work.", "state": "merged", "seat": "heron",
             "waits_on": [], "audited_by": ["wren"], "decisions": [], "messages": []},
            {"id": "I-2", "goal_start": "Set aside on a decision.", "state": "blocked",
             "seat": null, "waits_on": ["D-1"], "audited_by": [],
             "decisions": [d1()], "messages": [m4()]},
            {"id": "I-3", "goal_start": "Cannot pass.", "state": "claimed", "seat": "heron",
             "waits_on": [], "audited_by": [], "decisions": [], "messages": []},
            {"id": "I-4", "goal_start": "After I-1 and I-3.", "state": "waiting", "seat": null,
             "waits_on": ["I-3"], "audited_by": [], "decisions": [], "messages": []}
        ],
        "graph": {
            "nodes": [
                {"id": "D-1", "state": "open"},
                {"id": "I-1", "state": "merged", "phase": "P-2"},
                {"id": "I-2", "state": "blocked", "phase": "P-2"},
                {"id": "I-3", "state": "claimed", "phase": "P-2"},
                {"id": "I-4", "state": "waiting", "phase": "P-2"}
            ],
            "edges": [
                {"from": "D-1", "to": "I-2", "kind": "blocks"},
                {"from": "I-1", "to": "I-4", "kind": "met"},
                {"from": "I-3", "to": "I-4", "kind": "blocks"}
            ],
            "unlinked": 0
        },
        "seats": [
            {"seat": "heron", "role": "lead", "running": true, "claim": "I-3",
             "claim_state": "claimed",
             "activity": {"last": "Bash: cargo test", "quiet_seconds": 125, "stuck": false},
             "stopped": null, "stop_said": null, "attended": false, "next": null,
             "next_said": null,
             "merge_line": {"ahead": 1, "merging": "I-9", "merging_seat": "kite",
                            "merging_seconds": 240},
             "work": [], "in_hand": ["I-3"], "waits": [], "faults": [],
             "run": {"started_at": AT - 600_000, "ended_at": null, "closing": null}},
            {"seat": "wren", "role": "auditor", "running": false, "claim": null,
             "claim_state": null, "activity": null, "stopped": {"reason": "nothing_left", "words": "nothing left to claim", "resets": null, "said_at": null, "restarts_at": null, "ready": [], "waits_on": [], "held_back": null, "last": null},
             "stop_said": "stopped: nothing left to claim",
             "attended": false, "next": "ris up wren",
             "next_said": "nothing starts it again by itself: `ris up wren` once there is more for it",
             "merge_line": null, "work": [], "in_hand": [], "waits": [], "faults": [],
             "run": null}
        ],
        "decisions": [d1()],
        "failed_checks": [
            {"item": "I-3", "check": "bad", "evidence": evidence(1), "at": AT,
             "passed_since": false},
            {"item": "I-1", "check": "fixed", "evidence": evidence(2), "at": AT - 60_000,
             "passed_since": true}
        ],
        "events": [
            {"seq": 12, "at": AT, "kind": "merge", "by": seat("heron"), "item": "I-1",
             "decision": null, "line": "heron merged I-1"},
            {"seq": 9, "at": AT - 60_000, "kind": "decision_raised", "by": seat("rook"),
             "item": "I-2", "decision": "D-1", "line": "rook raised D-1 (substantive) about I-2"},
            {"seq": 3, "at": AT - 120_000, "kind": "claim", "by": seat("heron"), "item": "I-1",
             "decision": null, "line": "heron claimed I-1"}
        ],
        "built_at": AT,
        "stale_after_seconds": STALE_AFTER.as_secs(),
        "look_error": null,
        "supervisor": {"state": "up", "line": "supervisor: running; it starts the seats"},
        "config_unreadable": false
    })
}

/// The same phase later: I-3 has merged, and rook has claimed I-4.
fn later() -> Value {
    let doc = set_each(
        &first(),
        [
            (
                "/phase_state/line",
                json!("2 of 4 items merged; 1 in progress (rook on I-4); 1 set aside"),
            ),
            ("/items/2/state", json!("merged")),
            ("/failed_checks/0/passed_since", json!(true)),
            (
                "/items/3",
                json!({"id": "I-4", "goal_start": "After I-1 and I-3.", "state": "claimed",
                       "seat": "rook", "waits_on": [], "audited_by": [],
                       "decisions": [], "messages": []}),
            ),
            ("/graph/nodes/3/state", json!("merged")),
            ("/graph/nodes/4/state", json!("claimed")),
            ("/graph/edges/2/kind", json!("met")),
        ],
    );
    let events: Vec<Value> = [
        json!({"seq": 15, "at": AT + 60_000, "kind": "claim", "by": seat("rook"), "item": "I-4",
               "decision": null, "line": "rook claimed I-4"}),
        json!({"seq": 14, "at": AT + 30_000, "kind": "merge", "by": seat("heron"), "item": "I-3",
               "decision": null, "line": "heron merged I-3"}),
    ]
    .into_iter()
    .chain(doc["events"].as_array().unwrap().iter().cloned())
    .collect();
    with(&doc, "events", Value::Array(events))
}

/// No phase open, and one item tagged for the next.
fn between_phases() -> Value {
    json!({
        "phase": null, "phase_state": null,
        "next_phase": {"phase": "P-3", "items": [
            {"id": "I-5", "phase": "P-3", "goal": "the first work", "state": "ready",
             "checks": [], "depends_on": [], "audited_by": []}
        ]},
        "items": [],
        "graph": {"nodes": [], "edges": [], "unlinked": 0},
        "seats": [],
        "decisions": [],
        "failed_checks": [],
        "events": [],
        "built_at": AT,
        "stale_after_seconds": STALE_AFTER.as_secs(),
        "look_error": null,
        "supervisor": {"state": "up", "line": "supervisor: running; it starts the seats"},
        "config_unreadable": false
    })
}

/// The first document with a third seat, a builder whose run finished
/// holding nothing while the phase had work it could claim.
fn work_ready() -> Value {
    let doc = first();
    let seats: Vec<Value> = doc["seats"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .chain([json!({
            "seat": "rook", "role": "builder", "running": false, "claim": null,
            "claim_state": null, "activity": null,
            "stopped": {"reason": "work_ready", "words": "work ready for it: I-6, I-7", "resets": null, "said_at": null, "restarts_at": null, "ready": ["I-6", "I-7"], "waits_on": [], "held_back": null, "last": null},
            "stop_said": "stopped: work ready for it: I-6, I-7",
            "attended": false, "next": "ris up rook",
            "next_said": "nothing starts it again by itself: `ris logs rook` shows why it stopped, \
                          `ris up rook` starts it again",
            "merge_line": null, "work": [], "in_hand": [], "waits": [], "faults": [],
            "run": null
        })])
        .collect();
    with(&doc, "seats", Value::Array(seats))
}

/// heron's handed-over work of I-3, at its checks, running `check`.
fn heron_work(check: crate::schema::RunningCheck) -> crate::schema::SeatWork {
    at_checks(3, Some(check))
}

/// `doc` with each of `changes`, a pointer and its value, set in turn.
fn set_each<'a>(doc: &Value, changes: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    changes
        .into_iter()
        .fold(doc.clone(), |doc, (pointer, value)| {
            set(&doc, pointer, value)
        })
}

/// The first document with heron's quiet marked and its handed-over
/// work running `check`, with no merge line.
fn checking(check: crate::schema::RunningCheck) -> Value {
    let doc = first();
    let heron = with(
        &with(
            &with(&doc["seats"][0], "merge_line", Value::Null),
            "work",
            json!([heron_work(check)]),
        ),
        "activity",
        json!({"last": "Bash: ris done I-3", "quiet_seconds": 1500, "stuck": true}),
    );
    let seats: Vec<Value> = std::iter::once(heron)
        .chain(doc["seats"].as_array().unwrap().iter().skip(1).cloned())
        .collect();
    with(&doc, "seats", Value::Array(seats))
}

/// `checking(check)` with heron's session ended after `ris done`, as the
/// rules have a seat do: not running, no activity, stopped holding I-3
/// done and not merged, while its handed-over work runs `check`.
fn stopped_checking(check: crate::schema::RunningCheck) -> Value {
    let doc = checking(check);
    let heron = [
        ("running", json!(false)),
        ("activity", Value::Null),
        ("claim_state", json!("done")),
        (
            "stopped",
            json!({"reason": "holding", "words": "finished with an item in hand", "resets": null, "said_at": null, "restarts_at": null, "ready": [], "waits_on": [], "held_back": null, "last": {"text": "→ Bash ris done I-3", "own_words": false}}),
        ),
        ("stop_said", json!("stopped: finished with an item in hand")),
    ]
    .into_iter()
    .fold(doc["seats"][0].clone(), |seat, (key, value)| {
        with(&seat, key, value)
    });
    let seats: Vec<Value> = std::iter::once(heron)
        .chain(doc["seats"].as_array().unwrap().iter().skip(1).cloned())
        .collect();
    with(&doc, "seats", Value::Array(seats))
}

fn ids(state: &Value) -> Vec<String> {
    state["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn marked(state: &Value, list: &str, flag: &str) -> Vec<bool> {
    state[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l[flag].as_bool().unwrap())
        .collect()
}

/// The documents the tests give the page are documents the schema
/// allows, so a test cannot pass on a shape `progress` never builds.
#[test]
fn the_test_documents_fit_the_schema() {
    let schema = crate::schema::document();
    let def = json!({
        "$schema": schema["$schema"],
        "$ref": "#/$defs/page.progress",
        "$defs": schema["$defs"],
    });
    let validator = jsonschema::validator_for(&def).expect("the schema compiles");
    for doc in [
        first(),
        later(),
        between_phases(),
        work_ready(),
        checking(running_test(true)),
        stopped_checking(running_test(true)),
    ] {
        let errors: Vec<String> = validator.iter_errors(&doc).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[test]
fn the_page_draws_the_phase_the_tree_the_seats_the_decisions_the_checks_and_the_events() {
    let s = run(&first()).state();
    assert_eq!(s["title"], "P-2: show the progress");
    assert_eq!(
        s["state"],
        "1 of 4 items merged; 1 in progress (heron on I-3); 1 set aside; 1 not started"
    );
    assert_eq!(s["branch"], "");
    assert_eq!(
        s["sections"],
        json!(["items", "seats", "decisions", "failed", "events"])
    );
    // The summary's tree: each root in the graph's order with what waits
    // on it beneath, and a node with two parents drawn once in full.
    assert_eq!(ids(&s), ["D-1", "I-2", "I-1", "I-4", "I-3", "I-4"]);
    let lines: Vec<String> = s["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["text"].as_str().unwrap().trim().to_owned())
        .collect();
    assert_eq!(
        lines,
        [
            "D-1  open  which store?",
            "└── I-2  blocked  Set aside on a decision.",
            "I-1  merged (heron)  The work.",
            "└── I-4  waiting  After I-1 and I-3.",
            "I-3  claimed (heron)  Cannot pass.",
            "└── I-4  (above)",
        ]
    );
    assert_eq!(marked(&s, "lines", "marked"), [false; 6]);
    assert_eq!(
        s["seats"],
        json!([
            "heron lead running, on I-3; it waits its turn to merge: I-9 (kite) is being \
             merged, for 4m, and 1 merge is ahead of itlast 2m ago: Bash: cargo test",
            "wren auditor stopped: nothing left to claim, idle; nothing starts it again by \
             itself: `ris up wren` once there is more for it"
        ])
    );
    assert_eq!(s["decisions"], json!(["D-1 about I-2  which store?"]));

    // A seat that stopped with work ready for it says so, citing it.
    let ready = run(&work_ready()).state();
    assert_eq!(
        ready["seats"][2],
        "rook builder stopped: work ready for it: I-6, I-7, idle; nothing starts it again by \
         itself: `ris logs rook` shows why it stopped, `ris up rook` starts it again"
    );
    // The words drawn for a stop, and for what brings the seat back, are
    // the summary's own, as its JSON gives them, for a run cut off, one
    // that failed and one that finished with an item in hand, which read
    // apart; and for a wait, which says the seat starts again by itself.
    use crate::status::{StopReason, Stopped};
    for reason in [
        StopReason::NoResult,
        StopReason::Error,
        StopReason::Holding,
        StopReason::Waiting,
    ] {
        let st = Stopped::new(reason, None, Vec::new(), Vec::new(), None);
        let back = crate::status::back_said("rook", Some(&st), Some("ris up rook")).unwrap();
        let shown = crate::status::stop_said(&st, crate::config::Role::Builder);
        let doc = set_each(
            &work_ready(),
            [
                ("/seats/2/stopped", serde_json::to_value(&st).unwrap()),
                ("/seats/2/stop_said", json!(shown)),
                ("/seats/2/next_said", json!(back)),
            ],
        );
        assert_eq!(
            run(&doc).state()["seats"][2],
            format!("rook builder {shown}, idle; {back}"),
            "{reason:?}"
        );
    }

    let failed = s["failed"].as_array().unwrap();
    assert!(
        failed[0]["text"]
            .as_str()
            .unwrap()
            .contains("I-3 bad failed (")
    );
    assert!(
        failed[1]["text"]
            .as_str()
            .unwrap()
            .contains("I-1 fixed failed, passed since")
    );
    assert_eq!(marked(&s, "failed", "passed"), [false, true]);
    let events: Vec<&str> = s["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect();
    assert_eq!(events.len(), 3);
    for (text, line) in events.iter().zip([
        "heron merged I-1",
        "rook raised D-1 (substantive) about I-2",
        "heron claimed I-1",
    ]) {
        assert!(text.ends_with(line), "{text}");
    }
    assert_eq!(marked(&s, "events", "fresh"), [false; 3]);
}

/// A seat whose handed-over work runs a check gives it on its row in the
/// words of `ris status`, and is marked possibly stuck from the check and
/// not from its quiet: not while the check is within its usual time,
/// and as `ris status` says it once it is past it.
#[test]
fn a_seat_row_names_the_check_its_work_runs_and_marks_it_from_the_check() {
    let row = |check: crate::schema::RunningCheck| {
        run(&checking(check)).state()["seats"][0]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let named = format!(
        "I-3 handed over: its checks run{}",
        crate::status::check_said(&running_test(false))
    );
    assert_eq!(
        row(running_test(false)),
        format!("heron lead running, on I-3last 25m ago: Bash: ris done I-3{named}")
    );
    let stuck = crate::status::stuck_said(None, &[heron_work(running_test(true))]).unwrap();
    assert_eq!(
        row(running_test(true)),
        format!("heron lead running, on I-3; {stuck}last 25m ago: Bash: ris done I-3{named}")
    );
}

/// A seat whose session has ended after `ris done`, the usual seat whose
/// checks run, gives the check on its row and is marked from it, as
/// `ris status` does whatever the seat's running flag says.
#[test]
fn a_stopped_seat_row_names_the_check_its_work_runs_and_marks_it_from_the_check() {
    let row = |check: crate::schema::RunningCheck| {
        run(&stopped_checking(check)).state()["seats"][0]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let named = format!(
        "I-3 handed over: its checks run{}",
        crate::status::check_said(&running_test(false))
    );
    let held = "heron lead stopped: finished with an item in hand, on I-3 (done, not merged)";
    assert_eq!(row(running_test(false)), format!("{held}{named}"));
    let stuck = crate::status::stuck_said(None, &[heron_work(running_test(true))]).unwrap();
    assert_eq!(row(running_test(true)), format!("{held}; {stuck}{named}"));
}

/// The lines of the first seat's handed-over work, and of the check it
/// runs, in `doc`: each one's words and whether it is drawn running and
/// whether pending.
fn work_rows(doc: &Value) -> Vec<(String, bool, bool)> {
    run(doc).state()["work"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["text"].as_str().unwrap().to_owned(),
                r["running"].as_bool().unwrap(),
                r["pending"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// A seat's handed-over work is drawn in the colour of its stage, as the
/// document gives it and not from its words: running, with the check it
/// runs, while its checks run and while its merge holds the merge lock;
/// pending while its merge waits its turn in the line of merges; and a
/// seat with no work handed over draws no such line.
#[test]
fn a_seats_handed_over_work_is_drawn_in_the_colour_of_its_stage() {
    use crate::schema::{SeatMergeLine, SeatMergeLock, SeatWork, WorkStage};
    use ris_core::primitives::CheckStage;
    let with_work = |work: SeatWork| {
        set(
            &stopped_checking(running_test(false)),
            "/seats/0/work",
            json!([work]),
        )
    };
    let check = crate::status::check_said(&running_test(false));

    let at_checks = heron_work(running_test(false));
    assert_eq!(
        work_rows(&with_work(at_checks.clone())),
        [
            (format!("I-3 handed over: {}", at_checks.said), true, false),
            (check.trim_start().to_owned(), true, false),
        ]
    );

    let lock = SeatMergeLock {
        holds: true,
        holder: "I-3".into(),
        holder_seat: "heron".into(),
    };
    let merge_check = crate::schema::RunningCheck {
        stage: CheckStage::Merge,
        ..running_test(false)
    };
    let merging = SeatWork {
        stage: WorkStage::Merging,
        said: crate::status::stage_said(WorkStage::Merging, None, Some(&lock)),
        merge_lock: Some(lock),
        check: Some(merge_check.clone()),
        ..at_checks.clone()
    };
    assert_eq!(
        work_rows(&with_work(merging.clone())),
        [
            (format!("I-3 handed over: {}", merging.said), true, false),
            (
                crate::status::check_said(&merge_check)
                    .trim_start()
                    .to_owned(),
                true,
                false
            ),
        ]
    );

    let line = SeatMergeLine {
        ahead: 1,
        merging: ris_core::ids::ItemId(9),
        merging_seat: "kite".into(),
        merging_seconds: 240,
    };
    let in_line = SeatWork {
        stage: WorkStage::MergeLine,
        said: crate::status::stage_said(WorkStage::MergeLine, Some(&line), None),
        merge_line: Some(line),
        check: None,
        ..at_checks
    };
    assert_eq!(
        work_rows(&with_work(in_line.clone())),
        [(format!("I-3 handed over: {}", in_line.said), false, true)]
    );

    assert_eq!(work_rows(&first()), []);
}

/// A seat that waits says what `ris summary` and `ris status` say of
/// it: with an item handed over, that it is and where it stands; that
/// it starts again by itself, with the command only as what starts it
/// now. A seat that waits with nothing handed over says the same of
/// starting, and a stopped one says that nothing starts it by itself.
#[test]
fn a_waiting_seat_says_where_its_handed_over_item_stands_and_that_it_starts_by_itself() {
    use crate::status::{StopReason, Stopped};
    let row = |reason: StopReason, work: Vec<crate::schema::SeatWork>| {
        let st = Stopped::new(reason, None, Vec::new(), Vec::new(), None);
        let back = crate::status::back_said("heron", Some(&st), Some("ris up heron"));
        let doc = stopped_checking(running_test(false));
        let doc = set_each(
            &doc,
            [
                ("/seats/0/stopped", serde_json::to_value(&st).unwrap()),
                (
                    "/seats/0/stop_said",
                    json!(crate::status::stop_said(&st, crate::config::Role::Lead)),
                ),
                ("/seats/0/next", json!("ris up heron")),
                ("/seats/0/next_said", json!(back)),
                ("/seats/0/work", json!(work)),
            ],
        );
        run(&doc).state()["seats"][0].as_str().unwrap().to_owned()
    };
    let waits = "heron lead waiting for an item to claim, a decision to follow up or one sent \
                 back to write again, on I-3 (done, not merged); it starts again by itself, or \
                 `ris up heron` starts it now";
    let handed = crate::schema::SeatWork {
        check: None,
        ..heron_work(running_test(false))
    };
    assert_eq!(
        row(StopReason::Waiting, vec![handed]),
        format!("{waits}I-3 handed over: its checks run")
    );
    assert_eq!(row(StopReason::Waiting, Vec::new()), waits);
    assert_eq!(
        row(StopReason::Paused, Vec::new()),
        "heron lead stopped: paused by the person, on I-3 (done, not merged); nothing starts it \
         again by itself: `ris up heron`"
    );
}

/// The first document is drawn by the function every later one goes
/// through: giving the page its own first document again draws the
/// same page.
#[test]
fn the_first_draw_and_a_later_one_take_the_same_path() {
    let page = run(&first());
    let drawn = page.state();
    show(&page, &first());
    assert_eq!(page.state(), drawn);
    show(&page, &later());
    let s = page.state();
    assert_eq!(
        s["state"],
        "2 of 4 items merged; 1 in progress (rook on I-4); 1 set aside"
    );
    assert!(
        s["lines"][3]["text"]
            .as_str()
            .unwrap()
            .contains("I-4  claimed (rook)")
    );
}

#[test]
fn a_redraw_keeps_the_scroll_position_and_the_items_opened_for_their_detail() {
    let page = run(&first());
    page.act("__open('I-2')");
    page.act("__press('I-3', 'Enter')");
    page.act("__scroll(240)");
    let s = page.state();
    assert_eq!(s["details"].as_array().unwrap().len(), 2);
    assert!(s["details"][0].as_str().unwrap().contains("waits on D-1"));
    assert!(s["details"][1].as_str().unwrap().contains("bad failed"));

    show(&page, &later());
    let s = page.state();
    assert_eq!(s["scroll"], 240);
    let open: Vec<&str> = s["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["open"] == true)
        .map(|l| l["id"].as_str().unwrap())
        .collect();
    assert_eq!(open, ["I-2", "I-3"]);
    // I-3's detail is drawn from the later document: it has merged.
    assert!(
        s["details"][1]
            .as_str()
            .unwrap()
            .contains("heron merged I-3")
    );

    page.act("__open('I-2')");
    assert_eq!(page.state()["details"].as_array().unwrap().len(), 1);
}

/// The test above would see a lost place: without the line that puts
/// the scroll position back, a redraw leaves the page at its top.
#[test]
fn without_putting_it_back_a_redraw_loses_the_scroll_position() {
    let page = run_with(&first(), &|script| {
        assert!(script.contains("    page.scrollTop = top;\n"));
        script.replacen("    page.scrollTop = top;\n", "", 1)
    })
    .unwrap();
    page.act("__scroll(240)");
    show(&page, &later());
    assert_eq!(page.state()["scroll"], 0);
}

/// The line that gives the focus back, as the page has it.
const FOCUS_BACK: &str =
    "    if (on !== null && focusable[on]) { focusable[on].focus({ preventScroll: true }); }\n";

#[test]
fn a_redraw_keeps_the_keyboard_focus_on_the_row_it_was_on() {
    let page = run(&first());
    assert_eq!(page.state()["focused"], Value::Null);

    // Opening a row with Enter draws the page again; the row keeps the
    // focus, so Tab goes on from it.
    page.act("__focus('I-3')");
    page.act("__press('I-3', 'Enter')");
    let s = page.state();
    assert_eq!(s["focused"], "I-3");
    assert_eq!(s["details"].as_array().unwrap().len(), 1);

    // So does every later document.
    show(&page, &later());
    assert_eq!(page.state()["focused"], "I-3");

    // An item drawn twice takes the focus back on the row that opens it,
    // not on its `(above)` line.
    page.act("__focus('I-4')");
    show(&page, &first());
    let s = page.state();
    assert_eq!(s["focused"], "I-4");
    assert_eq!(ids(&s)[3], "I-4");

    // A row no longer drawn gives the focus to nothing.
    page.act("__focus('I-3')");
    let gone = set_each(
        &first(),
        [
            (
                "/items/2",
                json!({"id": "I-5", "goal_start": "Other work.", "state": "ready",
                       "seat": null, "waits_on": [], "audited_by": [],
                       "decisions": [], "messages": []}),
            ),
            (
                "/graph/nodes/3",
                json!({"id": "I-5", "state": "ready", "phase": "P-2"}),
            ),
            ("/graph/edges/2/from", json!("I-5")),
        ],
    );
    show(&page, &gone);
    assert_eq!(page.state()["focused"], Value::Null);
}

/// The test above would see the focus lost: without the line that
/// gives it back, the row that had it is taken out and the focus goes
/// to the body.
#[test]
fn without_giving_it_back_a_redraw_loses_the_focus() {
    let page = run_with(&first(), &|script| {
        assert!(script.contains(FOCUS_BACK));
        script.replacen(FOCUS_BACK, "", 1)
    })
    .unwrap();
    page.act("__focus('I-3')");
    assert_eq!(page.state()["focused"], "I-3");
    page.act("__press('I-3', 'Enter')");
    assert_eq!(page.state()["focused"], Value::Null);
}

/// The page's clock, `ms` after the first document was built.
fn clock_at(page: &Page, ms: u64) {
    page.act(&format!("__clock({})", AT + ms));
}

#[test]
fn a_document_older_than_its_bound_is_marked_stale_and_one_within_it_is_not() {
    let bound = u64::try_from(STALE_AFTER.as_millis()).unwrap();
    let page = run(&first());
    let s = page.state();
    assert!(s["built"].as_str().unwrap().starts_with("built "), "{s}");
    assert_eq!(s["stale"], false);

    // Time passes with nothing new to draw, as when the window has
    // stopped following: the timer looks at the document's age.
    clock_at(&page, bound);
    page.act("__tick()");
    assert_eq!(page.state()["stale"], false);
    clock_at(&page, bound + 1);
    page.act("__tick()");
    let s = page.state();
    assert_eq!(s["stale"], true);
    let said = s["built"].as_str().unwrap();
    assert!(said.starts_with("stale: built "), "{said}");
    assert!(said.contains("close it and run ris ui again"), "{said}");

    // A newer document is not stale, and one drawn already old is.
    let newer = with(&first(), "built_at", json!(AT + bound));
    show(&page, &newer);
    assert_eq!(page.state()["stale"], false);
    clock_at(&page, 3 * bound);
    show(&page, &first());
    assert_eq!(page.state()["stale"], true);
}

#[test]
fn a_configuration_that_could_not_be_read_is_named_on_the_page() {
    let doc = with(&first(), "config_unreadable", json!(true));
    let page = run(&first());
    show(&page, &doc);
    let s = page.state();
    assert_eq!(s["look_failed"], true);
    assert!(
        s["built"]
            .as_str()
            .unwrap()
            .ends_with("; the configuration could not be read, so the seats are as it last read them: fix .osiris/config.toml or .osiris/checks.toml"),
        "{s}"
    );
}

#[test]
fn a_failed_look_is_named_on_the_page() {
    let doc = with(&first(), "look_error", json!("the store is busy"));
    let page = run(&first());
    assert_eq!(page.state()["look_failed"], false);
    show(&page, &doc);
    let s = page.state();
    assert_eq!(s["look_failed"], true);
    assert_eq!(s["stale"], false);
    assert!(
        s["built"]
            .as_str()
            .unwrap()
            .ends_with("; the latest look at the work failed: the store is busy"),
        "{s}"
    );
}

#[test]
fn an_item_audited_while_the_reader_looked_away_is_marked() {
    let unaudited = set(&first(), "/items/0/audited_by", json!([]));
    let page = run(&unaudited);
    page.act("__windowEvent('blur')");
    show(&page, &first());
    // I-1, the third line, is the one wren audited.
    let s = page.state();
    assert_eq!(ids(&s)[2], "I-1");
    assert_eq!(
        marked(&s, "lines", "marked"),
        [false, false, true, false, false, false]
    );
}

#[test]
fn what_changed_while_the_reader_looked_away_is_marked_until_they_look_away_again() {
    let page = run(&first());
    page.act("__windowEvent('blur')");
    show(&page, &later());
    let s = page.state();
    // I-3 has merged and I-4 is claimed; the second I-4 line is the
    // `(above)` one, which carries no mark.
    assert_eq!(
        marked(&s, "lines", "marked"),
        [false, false, false, true, true, false]
    );
    assert_eq!(
        marked(&s, "events", "fresh"),
        [true, true, false, false, false]
    );
    // Back again, the marks stay, so the reader sees them.
    page.act("__windowEvent('focus')");
    assert_eq!(page.state(), s);
    // Looking away again takes what is shown as seen.
    page.act("__windowEvent('blur')");
    let s = page.state();
    assert_eq!(marked(&s, "lines", "marked"), [false; 6]);
    assert_eq!(marked(&s, "events", "fresh"), [false; 5]);
}

/// A page hidden (minimised, behind another) is looked away from, as a
/// window that loses focus is.
#[test]
fn a_hidden_page_counts_as_looked_away_from() {
    let page = run(&first());
    page.act("__visibility(true)");
    show(&page, &later());
    page.act("__visibility(false)");
    let s = page.state();
    assert_eq!(
        marked(&s, "lines", "marked"),
        [false, false, false, true, true, false]
    );
}

/// How the phases grew is a measurement, read on the Metrics view: the
/// Progress view has no section for it and opens on the items, with a
/// phase open and with none.
#[test]
fn the_page_opens_on_its_items_and_has_no_growth_section() {
    for doc in [first(), between_phases()] {
        let s = run(&doc).state();
        let sections: Vec<&str> = s["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(sections.first(), Some(&"items"), "{sections:?}");
        assert!(!sections.contains(&"growth"), "{sections:?}");
    }
}

#[test]
fn with_no_phase_open_the_page_says_so_and_lists_what_is_tagged_for_the_next() {
    let s = run(&between_phases()).state();
    assert_eq!(s["title"], "no phase is open");
    assert_eq!(
        s["state"],
        "1 item(s) tagged for P-3, which has them when it opens"
    );
    assert_eq!(s["lines"].as_array().unwrap().len(), 1);
    assert_eq!(s["lines"][0]["text"], "I-5 ready the first work");
    assert_eq!(s["decisions"], json!([]));
}

/// Text in the document is drawn as text: a goal that closes the
/// script element and opens markup neither ends the page's data nor
/// becomes an element.
#[test]
fn text_that_looks_like_markup_is_drawn_as_text() {
    let goal = "</script><script>window.bad = true</script>";
    let doc = set(&first(), "/items/0/goal_start", json!(goal));
    let page = run(&doc);
    assert_eq!(page.eval("String(window.bad)").unwrap(), "undefined");
    assert!(
        page.state()["lines"][2]["text"]
            .as_str()
            .unwrap()
            .ends_with(goal)
    );
}

/// The page carries the script that asks the window for each later
/// document, in an element of its own ahead of the page's script, and a
/// document holding the script's placeholder does not take its place.
#[test]
fn the_page_carries_the_script_that_asks_for_each_later_document() {
    let doc = set(&first(), "/items/0/goal_start", json!("/*FOLLOW*/"));
    let html = embed(&doc);
    let follows = html
        .find(&format!("<script>{}</script>", crate::follow::SCRIPT))
        .expect("the following script, in an element of its own");
    let (_, data, script) = parts(&html, DATA);
    assert!(html.find(script).unwrap() > follows);
    assert!(data.contains("/*FOLLOW*/"));
}

/// The page on its own holds the states' colours once, in an element of
/// its own, and a document holding their placeholder does not take
/// their place.
#[test]
fn the_page_carries_the_colours_of_the_states() {
    let stated = format!("<style>{}</style>", crate::render::state_style::STATES);
    let plain = embed(&first());
    assert_eq!(plain.matches(&stated).count(), 1);
    assert!(!plain.contains("/*STATES*/"));
    let html = embed(&json!({"line": "/*STATES*/"}));
    assert_eq!(html.matches(&stated).count(), 1);
    let (_, data, _) = parts(&html, DATA);
    assert!(data.contains("/*STATES*/"));
}

/// Where the following script is there, as in the window, the page
/// hands it the one function every document goes through; where it is
/// not, the page draws its first document and asks for nothing.
#[test]
fn the_page_hands_its_one_function_to_the_following_script() {
    let html = embed(&first());
    let (_, _, script) = parts(&html, DATA);
    let stub = "var __followed = null;\n\
                function follow(asks, draw, every) {\n\
                  __followed = { asks: asks, draw: draw, every: every };\n\
                }\n";
    let page = Page::run(&html, DATA, &format!("{SHARED}{HELPERS}{stub}"), script)
        .unwrap_or_else(|e| panic!("the script threw: {e}"));
    assert_eq!(
        page.eval("String(__followed.draw === window.showProgress)")
            .unwrap(),
        "true"
    );
    assert_eq!(page.eval("String(__followed.every)").unwrap(), "1000");
    // It asks where `ris ui` has the window serve the document.
    assert_eq!(
        page.eval("String(__followed.asks)").unwrap(),
        crate::progress::ASKS
    );
    // Without it, the first document is drawn all the same.
    assert_eq!(run(&first()).state()["title"], "P-2: show the progress");
}

/// rook's closing message, over two lines.
const CLOSING: &str = "I-4 waits on I-3, which has not merged.\nIts changes are put aside.";

/// The first document with wren's place taken by rook, a builder that
/// stopped holding I-4, which waits on heron's I-3, with a setup fault
/// and a closing message.
fn stopped_holding() -> Value {
    let rook = json!({
        "seat": "rook", "role": "builder", "running": false, "claim": "I-4",
        "claim_state": "claimed", "activity": null,
        "stopped": {"reason": "holding", "words": "finished with an item in hand", "resets": null, "said_at": null, "restarts_at": null, "ready": [], "waits_on": [], "held_back": null, "last": {"text": "I-4 waits on I-3, which has not merged.", "own_words": true}},
        "stop_said": "stopped: finished with an item in hand",
        "attended": false, "next": "ris up rook",
        "next_said": "nothing starts it again by itself: `ris up rook` starts it again to finish what it holds",
        "merge_line": null, "work": [], "in_hand": ["I-4"],
        "waits": [{"item": "I-4", "on": "I-3", "state": "claimed by heron",
                   "said": "I-4 waits on I-3 (claimed by heron)"}],
        "faults": ["cannot write the build cache"],
        "run": {"started_at": AT - 120_000, "ended_at": AT - 60_000, "closing": CLOSING}
    });
    set(&first(), "/seats/1", rook)
}

/// The texts of the details drawn in the seats' section.
fn seat_details(page: &Page) -> Vec<String> {
    serde_json::from_str(&page.eval("__seatDetails()").unwrap()).unwrap()
}

/// With nothing opened, a seat's line says what its item in hand waits
/// on and that thing's state, in the words `ris status` gives.
#[test]
fn a_seat_s_line_names_what_its_item_waits_on() {
    let s = run(&stopped_holding()).state();
    assert!(
        s["seats"][1]
            .as_str()
            .unwrap()
            .contains("; I-4 waits on I-3 (claimed by heron)"),
        "{}",
        s["seats"][1]
    );
}

/// A seat's row opens by a click and closes by another, and opens from
/// the keyboard as well, on why it stopped and what starts it again, its
/// latest run, its whole closing message marked as its own words, and
/// its setup faults.
#[test]
fn a_seat_s_row_opens_on_its_stop_its_run_its_closing_message_and_its_faults() {
    let page = run(&stopped_holding());
    assert!(seat_details(&page).is_empty());
    page.act("__clickOpens('seat:rook')");
    let details = seat_details(&page);
    assert_eq!(details.len(), 1, "{details:?}");
    let d = &details[0];
    for said in [
        "stopped: finished with an item in hand",
        "nothing starts it again by itself: `ris up rook` starts it again to finish what it holds",
        "its latest run began ",
        " and ended ",
        "its closing message, in its own words:",
        CLOSING,
        "setup fault: cannot write the build cache",
    ] {
        assert!(d.contains(said), "{said:?} in {d}");
    }
    page.act("__clickOpens('seat:rook')");
    assert!(seat_details(&page).is_empty());
    page.act("__pressOpens('seat:rook', 'Enter')");
    assert_eq!(seat_details(&page).len(), 1);
    page.act("__pressOpens('seat:rook', ' ')");
    assert!(seat_details(&page).is_empty());
    // A seat that has not run says so.
    let never = run(&set(&first(), "/seats/0/run", Value::Null));
    never.act("__clickOpens('seat:heron')");
    assert!(seat_details(&never)[0].contains("it has not run"));
}

/// In a seat's detail, its item in hand and the item that waits on are
/// rows that open on their own detail, each by itself.
#[test]
fn a_seat_s_items_open_in_its_detail() {
    let page = run(&stopped_holding());
    page.act("__clickOpens('seat:rook')");
    assert!(seat_details(&page)[0].contains("I-4  waiting"));
    page.act("__clickOpens('seat:rook/I-4')");
    let details = seat_details(&page);
    // The seat's detail and, inside it, I-4's.
    assert_eq!(details.len(), 2, "{details:?}");
    assert!(details[1].contains("After I-1 and I-3."), "{}", details[1]);
    page.act("__clickOpens('seat:rook/I-4/I-3')");
    let details = seat_details(&page);
    assert_eq!(details.len(), 3, "{details:?}");
    assert!(details[2].contains("bad failed"), "{}", details[2]);
    // Closing the seat's row closes what is inside it from view.
    page.act("__clickOpens('seat:rook')");
    assert!(seat_details(&page).is_empty());
}

/// An item's detail lists the decisions and the messages about it, each
/// a row that opens: a decision on its options, and once taken on its
/// answer and rationale; a message on its text in full.
#[test]
fn an_item_s_detail_holds_the_decisions_and_messages_about_it() {
    let taken = set_each(
        &first(),
        [
            ("/items/1/decisions/0/state", json!("taken")),
            ("/items/1/decisions/0/taken_by", json!({"kind": "person"})),
            ("/items/1/decisions/0/chosen", json!(1)),
            (
                "/items/1/decisions/0/rationale",
                json!("b keeps the log whole"),
            ),
        ],
    );
    let page = run(&taken);
    page.act("__open('I-2')");
    let s = page.state();
    let detail = s["details"][0].as_str().unwrap();
    assert!(detail.contains("D-1 taken which store?"), "{detail}");
    assert!(
        detail.contains("M-4 handoff from heron: Resume once I-3 merges."),
        "{detail}"
    );
    page.act("__clickOpens('I-2/D-1')");
    let opened = page.state()["details"][1].as_str().unwrap().to_owned();
    for said in [
        "raised by rook (substantive)",
        "0: a (recommended)",
        "1: b",
        "taken by the person, option 1: b",
        "rationale: b keeps the log whole",
    ] {
        assert!(opened.contains(said), "{said:?} in {opened}");
    }
    page.act("__clickOpens('I-2/M-4')");
    let s = page.state();
    let message = s["details"].as_array().unwrap().last().unwrap();
    assert_eq!(
        message.as_str().unwrap(),
        "Resume once I-3 merges.\nIts store is the one D-1 picks."
    );
    // Each closes by itself.
    page.act("__clickOpens('I-2/D-1')");
    page.act("__clickOpens('I-2/M-4')");
    assert_eq!(page.state()["details"].as_array().unwrap().len(), 1);
}
