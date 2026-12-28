//! `ris summary` on logs the test writes. It opens with the open
//! phase's state in one line, which `--json` carries as `phase_state`;
//! it covers the open phase by default, counting the work carried over
//! from earlier phases with how to see it, and `--all` shows
//! everything; and its graph draws every edge of the work in motion
//! once, with an item waiting on another in one state wherever the
//! person reads it. What the summary is given of each seat beside the
//! log is `status::summary_seats`'s, tested in `tests/status.rs`.

use std::collections::BTreeSet;

use crate::written::{before_retirement, linked_action, set_aside};
use itertools::Itertools;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, CommitHash, ItemId};
use serde_json::{Value, json};

use super::{Output, phase_state, ready, report, show, summary};
use crate::config::{Role, SpotScope};
use crate::page_schema::validate_data;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, agent, claim, decide, depending, done, loaded_with, never_run, open, retire_all,
    retire_refuse, retire_request, reworking, seat, send_back, supersede,
};

/// The seats of a project made with the template.
const TEMPLATE_SEATS: &[(&str, Role)] = &[("heron", Role::Lead), ("wren", Role::Auditor)];

/// The seats of a project whose configuration names heron alone.
const HERON: &[(&str, Role)] = &[("heron", Role::Lead)];

/// What the summary says when no seat runs.
const NO_SEAT: &str = "no seat is running: start them with `ris up`";

/// `commands` written to a project whose spot check is on, as the
/// template leaves it.
fn written(commands: impl IntoIterator<Item = Command>) -> Loaded {
    loaded_with(SpotScope::Codebase, commands)
}

/// The person's `ris summary`, with `--all` where `all`, for a project
/// with `seats`, none of which has run; its data held to the schema.
fn summary_of(l: &Loaded, seats: &[(&str, Role)], all: bool) -> Output {
    let out = summary(
        l,
        &Actor::Person,
        all,
        Vec::new(),
        never_run(l, seats),
        Styling::PLAIN,
    );
    validate_data("summary", &out.json);
    out
}

/// The summary's first line, and its `phase_state`, which must agree.
fn state(l: &Loaded) -> (String, Value) {
    let out = summary_of(l, HERON, false);
    let line = out.text.lines().next().unwrap().to_owned();
    let v = out.json["phase_state"].clone();
    assert_eq!(v["line"], line, "the text and the JSON say the same");
    (line, v)
}

/// heron's hand-over of `item` landed: done and merged.
fn landed(item: u32) -> [Command; 2] {
    [
        done(item, "heron"),
        Command::Merge {
            item: ItemId(item),
            commit: CommitHash(format!("c{item}")),
            lines: None,
        },
    ]
}

/// heron claims `item` and its hand-over lands.
fn worked(item: u32) -> Vec<Command> {
    std::iter::once(claim(item, "heron"))
        .chain(landed(item))
        .collect()
}

/// The ids of a list of records.
fn ids(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect()
}

/// The drawing in the summary: what lies between the phase's heading
/// lines and the footer.
fn picture(text: &str) -> &str {
    text.split_once("\n\n")
        .unwrap()
        .1
        .split("\n--\n")
        .next()
        .unwrap()
}

/// An open request to retire an item is counted in the line apart from
/// the decisions, and listed in the footer with its item, seat and
/// reason; a refusal takes it off both.
#[test]
fn a_retire_request_is_counted_and_listed_apart_from_the_decisions() {
    let asked = written([
        open("retire"),
        add("fix the scan", Tag::Open),
        add("other work", Tag::Open),
        retire_request(1, "heron", "852664e already fixed it"),
    ]);
    let (line, v) = state(&asked);
    assert_eq!(
        line,
        format!(
            "0 of 2 items merged; 1 set aside; 1 not started; \
             1 retire request(s) wait on you, apart from the decisions: `ris status`; {NO_SEAT}"
        )
    );
    assert_eq!(v["open_decisions"], json!([]));
    assert_eq!(v["retire_requests"][0]["item"], "I-1");
    assert_eq!(v["retire_requests"][0]["seat"], "heron");
    let text = summary_of(&asked, HERON, false).text;
    let foot = text.split("\n--\n").nth(1).unwrap();
    assert!(
        foot.starts_with(
            "1 retire request(s) wait on you, apart from the decisions\n  \
             heron asks to retire I-1: 852664e already fixed it\n  next: "
        ),
        "{foot}"
    );
    let refused = after(asked, [retire_refuse(1, "the second case is not tested")]);
    let (line, v) = state(&refused);
    assert_eq!(
        line,
        format!("0 of 2 items merged; 2 not started; {NO_SEAT}")
    );
    assert_eq!(v["retire_requests"], json!([]));
}

#[test]
fn summary_opens_with_the_phases_state_in_one_line() {
    // No phase open: no line, and no state.
    let none = written([]);
    let out = summary_of(&none, HERON, false);
    assert!(out.text.starts_with("no phase is open"), "{}", out.text);
    assert_eq!(out.json["phase_state"], Value::Null);
    assert!(phase_state(&none, &[], false, false, &[]).is_none());

    // An open phase with nothing in it says so and how to add work.
    let l = written([open("one line")]);
    let (line, v) = state(&l);
    assert_eq!(line, "no items yet: add one with `ris item add \"<goal>\"`");
    assert_eq!(v["items"], 0);
    assert_eq!(v["ready_to_close"], false);

    // Nothing started, and nobody to start it. A superseded item is not
    // one of the phase's N.
    let l = after(
        l,
        ["first", "second", "third", "replaced"]
            .into_iter()
            .map(|goal| add(goal, Tag::Open))
            .chain([supersede(4, 3)]),
    );
    let (line, v) = state(&l);
    assert_eq!(
        line,
        format!("0 of 3 items merged; 3 not started; {NO_SEAT}")
    );
    assert_eq!(v["phase"], "P-1");
    assert_eq!(v["running"], json!([]));

    // The header and the item list follow the line, as they were.
    let text = summary_of(&l, HERON, false).text;
    let rest = text.split_once('\n').unwrap().1;
    assert!(
        rest.starts_with(
            "  heron      not started, idle; `ris up heron`\n\
             P-1 open: one line\nitems: 3 ready, 1 superseded\n\
             reviews: code review: not done; simplify pass: not done; \
             security review: not done\nspot check: missing\n\n"
        ),
        "{text}"
    );

    // Claimed: in progress, with the seat.
    let l = after(l, [claim(1, "heron")]);
    let (line, v) = state(&l);
    assert_eq!(
        line,
        format!("0 of 3 items merged; 1 in progress (heron on I-1); 2 not started; {NO_SEAT}")
    );
    assert_eq!(
        v["in_progress"],
        json!([{ "item": "I-1", "seat": "heron" }])
    );

    // Set aside on a substantive decision, which waits on the person.
    let l = after(l, [set_aside(1, "which way?")]);
    let (line, v) = state(&l);
    assert_eq!(
        line,
        format!(
            "0 of 3 items merged; 1 set aside; 2 not started; \
             1 open decision(s) wait on you: `ris decide`; {NO_SEAT}"
        )
    );
    assert_eq!(v["set_aside"], json!(["I-1"]));
    assert_eq!(v["open_decisions"], json!(["D-1"]));

    // Claimed and not yet merged is in progress, with its author.
    let l = after(l, [claim(2, "heron")]);
    let (line, _) = state(&l);
    assert!(
        line.starts_with(
            "0 of 3 items merged; 1 in progress (heron on I-2); 1 set aside; 1 not started; "
        ),
        "{line}"
    );
    let l = after(l, landed(2));
    let (line, v) = state(&l);
    assert!(
        line.starts_with("1 of 3 items merged; 1 set aside; 1 not started; "),
        "{line}"
    );
    // The four counts add up to the items.
    let n = |k: &str| v[k].as_u64().unwrap();
    let len = |k: &str| v[k].as_array().unwrap().len() as u64;
    assert_eq!(
        n("merged") + len("in_progress") + len("set_aside") + n("not_started"),
        n("items")
    );

    // The decision taken, nothing waits on the person any more.
    let l = after(l, [decide(1, 0, "agreed")]);
    let (line, v) = state(&l);
    assert_eq!(
        line,
        format!("1 of 3 items merged; 2 not started; {NO_SEAT}")
    );
    assert_eq!(v["open_decisions"], json!([]));

    // A setup fault waits on the person, with what deals with it.
    let l = after(
        l,
        [Command::SetupFault {
            seat: seat("heron"),
            what: crate::written::text("cannot reach the registry"),
            about: None,
        }],
    );
    let (line, v) = state(&l);
    assert!(
        line.contains(
            "a setup fault on heron waits on you: `ris status` says what, then `ris up heron`"
        ),
        "{line}"
    );
    assert_eq!(v["faults"], json!(["heron"]));

    // Everything merged: the auditor's reviews of the phase come before
    // the person's review and the close, and there is no call for
    // `ris up`.
    let l = after(l, worked(1).into_iter().chain(worked(3)));
    let (line, v) = state(&l);
    assert!(
        line.starts_with(
            "all 3 items merged: the auditor's code review, simplify pass, security review, spot check \
             of the phase not done yet, and `ris phase close` asks for each or its skip flag"
        ),
        "{line}"
    );
    assert_eq!(
        v["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["kind"].as_str().unwrap(), r["done"].as_bool().unwrap()))
            .collect::<Vec<_>>(),
        vec![("code", false), ("simplify", false), ("security", false)]
    );
    assert!(
        !line.contains("ris up`;") && !line.contains(NO_SEAT),
        "{line}"
    );
    assert_eq!(v["ready_to_close"], true);
    assert_eq!(v["merged"], 3);

    // `--all` carries the same state; its text is the long view, as
    // it was, without the line.
    let all = summary_of(&l, HERON, true);
    assert_eq!(all.json["phase_state"], v);
    assert!(all.text.starts_with("== decisions =="), "{}", all.text);
}

/// Every item merged and the auditor's reviews done: the line asks for
/// the person's review until it stands at the tip of the phase's work,
/// and then for the close.
#[test]
fn with_the_auditors_reviews_done_the_line_asks_for_the_review_then_the_close() {
    use ris_core::primitives::ReviewKind;
    let l = loaded_with(
        SpotScope::Off,
        [
            open("review it"),
            add("first", Tag::Open),
            add("second", Tag::Open),
        ]
        .into_iter()
        .chain(worked(1))
        .chain(worked(2))
        .chain(ReviewKind::ALL.map(|kind| Command::RecordReview {
            by: seat("wren"),
            kind,
            tip: None,
            raised: Vec::new(),
        })),
    );
    let line = |reviewed| {
        let state = phase_state(&l, &[], false, reviewed, &[]).expect("a phase is open");
        (state.line, state.reviewed)
    };
    assert_eq!(
        line(false),
        (
            "all 2 items merged: ready to review with `ris phase review`".to_owned(),
            false
        )
    );
    assert_eq!(
        line(true),
        (
            "all 2 items merged and reviewed: ready to close with `ris phase close`".to_owned(),
            true
        )
    );
}

/// A phase opened on a branch of its own name has the summary and the
/// report give it, in text and as data, and keeps it once closed; a
/// phase on the default branch has neither spell it out.
#[test]
fn a_phase_on_a_branch_of_its_own_name_is_named_by_the_summary_and_the_report() {
    let named = loaded_with(
        SpotScope::Off,
        [Command::PhaseOpen {
            goal: crate::written::text("the work"),
            move_on: false,
            branch: Some(crate::written::text("release/first")),
        }],
    );
    let summary = summary_of(&named, HERON, false);
    assert!(
        summary.text.contains("\nbranch: release/first\n"),
        "{}",
        summary.text
    );
    assert_eq!(
        summary.json["report"]["phase"]["branch"],
        json!("release/first")
    );
    let shown = report(&named, Styling::PLAIN);
    assert!(
        shown.text.contains("\nbranch: release/first\n"),
        "{}",
        shown.text
    );
    assert_eq!(shown.json["phase"]["branch"], json!("release/first"));
    let closed = after(named, [Command::PhaseClose]);
    assert_eq!(
        report(&closed, Styling::PLAIN).json["phase"]["branch"],
        json!("release/first"),
        "the closed phase keeps the name it ran under"
    );

    let next = after(closed, [open("the next")]);
    assert!(!summary_of(&next, HERON, false).text.contains("branch:"));
    let shown = report(&next, Styling::PLAIN);
    assert!(!shown.text.contains("branch:"), "{}", shown.text);
    assert_eq!(shown.json["phase"]["branch"], Value::Null);
}

/// P-1 leaves an item unstarted and one set aside on a decision, and
/// closes.
fn carried_over() -> Loaded {
    written([
        open("first"),
        add("left over", Tag::Open),
        add("set aside", Tag::Open),
        claim(2, "heron"),
        set_aside(2, "an old question"),
        Command::PhaseClose,
    ])
}

#[test]
fn with_no_phase_open_the_summary_says_so_and_names_the_next_step() {
    let l = carried_over();
    let out = summary_of(&l, TEMPLATE_SEATS, false);
    let text = &out.text;
    assert!(text.starts_with("no phase is open"), "{text}");
    assert!(text.contains("ris phase open"), "{text}");
    assert!(text.contains("nothing is tagged for P-2"), "{text}");
    assert!(
        text.contains("2 item(s) and 1 open decision(s) outside the next phase are not shown"),
        "{text}"
    );
    assert!(text.contains("ris summary --all"), "{text}");
    let v = &out.json;
    assert!(ids(&v["ready"]["ready"]).is_empty(), "{v}");
    assert!(ids(&v["inbox"]["decisions"]).is_empty(), "{v}");
    assert_eq!(v["next_phase"]["phase"], "P-2");
    assert!(ids(&v["next_phase"]["items"]).is_empty(), "{v}");

    // No empty sections stand in for a phase that is not there.
    assert!(!text.contains("=="), "{text}");
    assert_eq!(text.lines().count(), 6, "{text}");

    // P-2 with no item yet says so and how to add one.
    let text = summary_of(&after(l, [open("second")]), TEMPLATE_SEATS, false).text;
    assert!(text.contains("\nP-2 open: second\n"), "{text}");
    assert!(text.contains("no items in this phase yet"), "{text}");
}

/// Before the first phase opens, the summary lists the items tagged for
/// it, and counts the rest, an item tagged for a later phase among them.
#[test]
fn with_no_phase_open_the_summary_lists_what_the_next_phase_opens_with() {
    use ris_core::ids::PhaseId;
    let l = written([
        add("someday", Tag::None),
        add("first", Tag::Phase(PhaseId(1))),
        add("second", Tag::Phase(PhaseId(2))),
        add("also first", Tag::Phase(PhaseId(1))),
    ]);
    let out = summary_of(&l, TEMPLATE_SEATS, false);
    let text = &out.text;
    assert!(text.starts_with("no phase is open"), "{text}");
    assert!(
        text.contains("2 item(s) tagged for P-1, which has them when it opens:"),
        "{text}"
    );
    assert!(
        text.contains("I-2") && text.contains("I-4") && !text.contains("I-3 "),
        "{text}"
    );
    assert!(
        text.contains("2 item(s) and 0 open decision(s) outside the next phase are not shown"),
        "{text}"
    );
    assert_eq!(out.json["next_phase"]["phase"], "P-1");
    assert_eq!(ids(&out.json["next_phase"]["items"]), ["I-2", "I-4"]);
}

#[test]
fn summary_shows_the_open_phase_and_counts_the_rest() {
    // P-2 has its own item; the summary shows only it.
    let l = after(
        carried_over(),
        [open("second"), add("this phase's work", Tag::Open)],
    );
    let out = summary_of(&l, TEMPLATE_SEATS, false);
    let text = &out.text;
    assert!(!text.contains("no phase is open"), "{text}");
    assert!(!text.contains("an old question"), "{text}");
    assert!(!text.contains("left over"), "{text}");
    assert!(
        text.split_once('\n').unwrap().1.starts_with(
            "  heron      not started, idle; `ris up heron`\n  \
             wren       not started, idle; `ris up wren`\n\
             P-2 open: second\nitems: 1 ready\n\
             reviews: code review: not done; simplify pass: not done; \
             security review: not done\nspot check: missing\n\nI-3  ready  this phase's work\n--\n"
        ),
        "{text}"
    );
    // The footer counts what is left out and says where it is.
    assert!(text.contains("1 open decision(s) in all"), "{text}");
    assert!(text.contains("`ris decide`"), "{text}");
    assert!(
        text.contains("2 item(s) and 1 open decision(s) outside the open phase are not shown"),
        "{text}"
    );
    assert!(text.contains("`ris report`"), "{text}");
    let v = &out.json;
    assert_eq!(v["all"], false);
    assert!(v["next_phase"].is_null(), "{v}");
    assert_eq!(v["carried_over"]["items"], 2);
    assert_eq!(v["carried_over"]["decisions"], 1);
    assert_eq!(ids(&v["ready"]["ready"]), ["I-3"]);
    assert_eq!(ids(&v["report"]["items"]), ["I-3"]);
    assert!(ids(&v["inbox"]["decisions"]).is_empty(), "{v}");
    assert_eq!(
        v["graph"]["nodes"],
        json!([{ "id": "I-3", "state": "ready", "phase": "P-2" }])
    );

    // An item of the phase that waits on an earlier phase's item draws
    // that item, marked as having no phase, and the open decision it is
    // set aside on, though an earlier phase raised it. The earlier
    // phase's other item stays out.
    let l = after(l, [depending("builds on the old", Tag::Open, &[2])]);
    let out = summary_of(&l, TEMPLATE_SEATS, false);
    let text = &out.text;
    assert_eq!(
        picture(text),
        "D-1  open  an old question\n\
         └── I-2  blocked [no phase]  set aside\n    \
         └── I-4  waiting  builds on the old\n\
         I-3  ready  this phase's work",
        "{text}"
    );
    assert!(text.contains("items: 1 ready, 1 waiting\n"), "{text}");
    assert!(
        text.contains("1 item(s) and 0 open decision(s) outside the open phase are not shown"),
        "{text}"
    );
    let v = &out.json;
    assert_eq!(v["carried_over"]["items"], 1);
    assert_eq!(v["carried_over"]["decisions"], 0);
    assert_eq!(
        v["graph"]["edges"],
        json!([
            { "from": "D-1", "to": "I-2", "kind": "blocks" },
            { "from": "I-2", "to": "I-4", "kind": "blocks" },
        ])
    );

    // Nothing else is on the picture: no report, no hashes, no queue of
    // decisions in full, no list of what is ready.
    for absent in [
        "==",
        "log:",
        "report:",
        "audited:",
        "messages:",
        "mechanical",
        "[substantive]",
        "answer:",
    ] {
        assert!(!text.contains(absent), "{absent:?} in:\n{text}");
    }

    // --all shows everything, as the commands on their own do.
    let out = summary_of(&l, TEMPLATE_SEATS, true);
    let text = &out.text;
    assert!(!text.contains("not shown"), "{text}");
    assert!(
        text.contains("an old question") && text.contains("left over"),
        "{text}"
    );
    let v = &out.json;
    assert_eq!(v["all"], true);
    assert_eq!(v["carried_over"]["items"], 0);
    assert_eq!(ids(&v["ready"]["ready"]), ["I-3", "I-1"]);
    assert_eq!(ids(&v["inbox"]["decisions"]), ["D-1"]);
    assert_eq!(v["report"], report(&l, Styling::PLAIN).json);
    assert_eq!(v["ready"], ready(&l, &Actor::Person, Styling::PLAIN).json);
    for section in [
        "== decisions ==",
        "== what waits on what ==",
        "== report ==",
        "== ready ==",
    ] {
        assert!(text.contains(section), "{section} in:\n{text}");
    }
}

/// A decision sent back to its raiser still holds the item it set
/// aside: the graph of every phase draws the link, and the open phase's
/// summary counts the decision among what it leaves out, apart from the
/// open ones.
#[test]
fn a_decision_sent_back_keeps_its_link_and_is_counted_where_it_is_not_shown() {
    let l = after(
        carried_over(),
        [send_back(1, "which question?"), open("second")],
    );
    let all = summary_of(&l, TEMPLATE_SEATS, true);
    assert_eq!(
        all.json["graph"]["edges"],
        json!([{ "from": "D-1", "to": "I-2", "kind": "blocks" }])
    );
    assert!(
        all.text
            .contains("D-1  sent_back  an old question\n└── I-2  blocked"),
        "{}",
        all.text
    );
    assert_eq!(all.json["carried_over"]["sent_back"], 0);

    let phase = summary_of(&l, TEMPLATE_SEATS, false);
    assert!(
        phase.text.contains(
            "2 item(s), 1 decision(s) sent back and 0 open decision(s) outside the open phase \
             are not shown"
        ),
        "{}",
        phase.text
    );
    assert_eq!(
        phase.json["carried_over"],
        json!({ "items": 2, "decisions": 0, "sent_back": 1 })
    );
}

/// The picture keeps a merged item of the phase, with its state, and
/// the link to what depended on it: `met`, since nothing waits on it
/// any more. A claimed item gives its holder.
#[test]
fn a_merged_item_stays_on_the_picture_with_its_link() {
    let l = written(
        [
            open("merged"),
            add("first", Tag::Open),
            depending("second", Tag::Open, &[1]),
        ]
        .into_iter()
        .chain(worked(1))
        .chain([claim(2, "heron")]),
    );
    let out = summary_of(&l, HERON, false);
    assert!(
        out.text.starts_with(
            "1 of 2 items merged; 1 in progress (heron on I-2); 0 not started; \
             no seat is running: start them with `ris up`\n  \
             heron      not started, on I-2; `ris up heron`\n\
             P-1 open: merged\nitems: 1 claimed, 1 merged\n\
             reviews: code review: not done; simplify pass: not done; \
             security review: not done\nspot check: missing\n\n\
             I-1  merged  first\n\
             └── I-2  claimed (heron)  second\n--\n"
        ),
        "{}",
        out.text
    );
    assert_eq!(
        out.json["graph"]["edges"],
        json!([{ "from": "I-1", "to": "I-2", "kind": "met" }])
    );
    // Every phase's graph is the work in motion: the merged item is not
    // part of it.
    let all = summary_of(&l, HERON, true);
    assert_eq!(all.json["graph"]["edges"], json!([]));
}

/// Read the drawing back into `(parent, child, kind)` edges, using the
/// indentation: a child sits four columns right of its parent, so the
/// line's parent is the last line drawn one level up.
fn edges_drawn(text: &str) -> Vec<(String, String, String)> {
    let drawn: Vec<(usize, String, char)> = picture(text)
        .lines()
        .filter_map(|line| {
            let chars: Vec<char> = line.chars().collect();
            let start = chars
                .iter()
                .position(|c| *c == 'I' || *c == 'D')
                .filter(|&p| chars.get(p + 1) == Some(&'-'))?;
            let id: String = chars[start..]
                .iter()
                .take_while(|c| !c.is_whitespace())
                .collect();
            let mark = start.checked_sub(3).map_or(' ', |at| chars[at]);
            Some((start / 4, id, mark))
        })
        .collect();
    drawn
        .iter()
        .enumerate()
        .filter(|(_, (depth, _, _))| *depth > 0)
        .map(|(at, (depth, id, mark))| {
            let parent = drawn[..at]
                .iter()
                .rev()
                .find(|(d, _, _)| *d == depth - 1)
                .map(|(_, parent, _)| parent.clone())
                .expect("a child is drawn under its parent");
            let kind = match mark {
                '╌' => "informs",
                '┈' => "reworks",
                _ => "blocks",
            };
            (parent, id.clone(), kind.to_owned())
        })
        .collect()
}

#[test]
fn every_edge_is_drawn_once_and_matches_the_json() {
    let long = "a goal long enough that its line is cut at the edge of the screen ".repeat(2);
    let l = written([
        open("graph"),
        add(&long, Tag::Open),
        depending("second", Tag::Open, &[1]),
        depending("third", Tag::Open, &[1, 2]),
        add("to be replaced", Tag::Open),
        add("the replacement", Tag::Open),
        add("alone", Tag::Open),
        // D-1 blocks I-1; D-2 blocked I-4, which I-5 replaced: it
        // informs I-5.
        claim(1, "heron"),
        set_aside(1, "which way"),
        claim(4, "heron"),
        set_aside(4, "which way"),
        supersede(4, 5),
    ]);

    let out = summary_of(&l, TEMPLATE_SEATS, false);
    let text = &out.text;
    let drawn = edges_drawn(text);
    let unique: BTreeSet<_> = drawn.iter().cloned().collect();
    assert_eq!(unique.len(), drawn.len(), "an edge drawn twice:\n{text}");
    let want: Vec<(String, String, String)> = out.json["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["from"].as_str().unwrap().to_owned(),
                e["to"].as_str().unwrap().to_owned(),
                e["kind"].as_str().unwrap().to_owned(),
            )
        })
        .sorted()
        .collect();
    assert_eq!(
        drawn.into_iter().sorted().collect::<Vec<_>>(),
        want,
        "{text}"
    );
    let s = |a: &str, b: &str, k: &str| (a.to_owned(), b.to_owned(), k.to_owned());
    assert_eq!(
        want,
        vec![
            s("D-1", "I-1", "blocks"),
            s("D-2", "I-5", "informs"),
            s("I-1", "I-2", "blocks"),
            s("I-1", "I-3", "blocks"),
            s("I-2", "I-3", "blocks"),
        ]
    );
    // I-3 has two parents: drawn once, marked under the other.
    assert!(text.contains("I-3  (above)"), "{text}");
    assert_eq!(out.json["graph"]["unlinked"], 1, "I-6 has no links");
    // The phase's picture draws an item with no links as well, and
    // leaves out the item that was replaced.
    let section = picture(text);
    assert!(section.lines().any(|l| l == "I-6  ready  alone"), "{text}");
    assert!(!section.contains("I-4"), "{text}");
    assert_eq!(
        ids(&out.json["graph"]["nodes"]),
        ["D-1", "D-2", "I-1", "I-2", "I-3", "I-5", "I-6"]
    );
    // Every phase's graph counts the unlinked instead of drawing them.
    let all = summary_of(&l, TEMPLATE_SEATS, true).text;
    assert!(all.contains("1 open decision(s) and unmerged item(s) have no links"));
    assert!(!all.contains("I-6  ready  alone"), "{all}");
    for line in section.lines() {
        assert!(
            line.chars().count() <= crate::graph::WIDTH,
            "too wide: {line}"
        );
    }
    assert!(text.contains('…'), "the long goal is cut");
}

/// With a supersede that would close a cycle refused
/// (`ris_core::command::tests::a_supersede_that_closes_a_cycle_through_the_dependencies_is_refused`),
/// a replacement outside the chain takes the item's place, and what
/// waited on the replaced item still waits.
#[test]
fn a_replacement_outside_the_chain_is_ready_and_what_waited_still_waits() {
    let l = written([
        open("cycles"),
        add("first", Tag::Open),
        depending("second", Tag::Open, &[1]),
        depending("third", Tag::Open, &[2]),
        add("unrelated", Tag::Open),
        supersede(1, 4),
    ]);
    let shown = ready(&l, &agent("heron"), Styling::PLAIN).text;
    assert!(shown.contains("I-4"), "{shown}");
    let text = summary_of(&l, TEMPLATE_SEATS, false).text;
    assert!(text.contains("I-2  waiting"), "{text}");
}

/// An item with an unmerged dependency is `waiting` everywhere the
/// person reads it: the graph, the report's lines and counts, and
/// `ris show`, matching `ris ready`, which leaves it out. The JSON
/// keeps its stored state and adds the dependencies it waits on.
#[test]
fn a_waiting_item_has_one_state_on_every_screen() {
    let l = written([
        open("waiting"),
        add("first", Tag::Open),
        depending("second", Tag::Open, &[1]),
    ]);

    let shown = ready(&l, &agent("heron"), Styling::PLAIN).text;
    assert!(!shown.contains("I-2"), "{shown}");
    let text = summary_of(&l, TEMPLATE_SEATS, false).text;
    assert!(text.contains("items: 1 ready, 1 waiting"), "{text}");
    assert!(picture(&text).contains("I-2  waiting"), "{text}");
    let out = report(&l, Styling::PLAIN);
    assert!(
        out.text.contains("items: 1 ready, 1 waiting"),
        "{}",
        out.text
    );
    let line = out.text.lines().find(|l| l.contains("I-2")).unwrap();
    assert!(line.contains("waiting"), "{}", out.text);
    assert!(!line.contains("ready"), "{}", out.text);
    let all = summary_of(&l, TEMPLATE_SEATS, true).text;
    let line = all
        .split("== report ==")
        .nth(1)
        .unwrap()
        .lines()
        .find(|l| l.contains("I-2"))
        .unwrap();
    assert!(line.contains("waiting"), "{all}");
    assert!(
        show(&l, "I-2", &Actor::Person, Styling::PLAIN)
            .unwrap()
            .text
            .starts_with("I-2 waiting")
    );

    let item = out.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "I-2")
        .unwrap()
        .clone();
    assert_eq!(item["state"], "ready", "the stored state is unchanged");
    assert_eq!(item["waiting_on"], json!(["I-1"]));
}

/// Every phase's summary leaves retired items out, though they sit in
/// the backlog beside an item still wanted, which it shows; its report
/// counts them.
#[test]
fn every_phase_s_summary_leaves_retired_items_out_and_counts_them() {
    let l = after(
        written(before_retirement()),
        [
            retire_all(&[1, 2, 3], "not needed"),
            Command::PhaseClose,
            open("second"),
        ],
    );
    let all = summary_of(&l, HERON, true).text;
    for goal in ["done never merged", "set aside", "never started"] {
        assert!(!all.contains(goal), "{goal} is in summary --all: {all}");
    }
    assert!(all.contains("still wanted"), "{all}");
    assert!(all.contains("retired: 3 items"), "{all}");
}

/// A rework is an edge of its own kind, from the merged item to the
/// item that reworks it, drawn with its own line.
#[test]
fn a_rework_is_an_edge_of_its_own_kind() {
    let l = written(
        [open("rework"), add("first", Tag::Open)]
            .into_iter()
            .chain(worked(1))
            .chain([reworking("fix first", 1)]),
    );
    let out = summary_of(&l, HERON, false);
    assert_eq!(
        out.json["graph"]["edges"],
        json!([{ "from": "I-1", "to": "I-2", "kind": "reworks" }])
    );
    assert!(out.text.contains("└┈┈ I-2"), "{}", out.text);
}

/// A person action is drawn as an edge to each item it links: one that
/// blocks to the item that waits for it, one that informs to the item
/// that goes ahead.
#[test]
fn a_person_action_is_drawn_to_what_it_blocks_and_what_it_informs() {
    let l = written(linked_action());
    assert_eq!(
        summary_of(&l, HERON, false).json["graph"]["edges"],
        json!([
            { "from": "A-1", "to": "I-1", "kind": "blocks" },
            { "from": "A-1", "to": "I-2", "kind": "informs" },
        ])
    );
}

/// What the person's action checks did, as the shell hands it over, is
/// the summary's first lines.
#[test]
fn the_summary_opens_with_what_the_action_checks_did() {
    let l = written([open("checks"), add("needs the seat", Tag::Open)]);
    let closed = vec!["A-1 closed itself: its check passed".to_owned()];
    let out = summary(
        &l,
        &Actor::Person,
        false,
        closed,
        never_run(&l, HERON),
        Styling::PLAIN,
    );
    assert!(
        out.text
            .starts_with("A-1 closed itself: its check passed\n"),
        "{}",
        out.text
    );
}
