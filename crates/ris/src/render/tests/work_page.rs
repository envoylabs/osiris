//! The page of six views, run: the page `compose` writes is taken
//! apart and its seven scripts (the progress view's, the map's, the
//! leap's, the backlog's, the decisions', the metrics' and the shell's)
//! run in a JavaScript engine
//! against the stand-in for the browser (`crate::page_stand_in`), with
//! the helpers
//! of the pages it is made of and its own (`work_page.js`), after the
//! two scripts the views share (`view.js`, `code.js`). d3 is a
//! stub there, as it is for the map page: the list, the pane and the
//! views are run, the graph's drawing is not. The script that asks the
//! window for documents (`crate::follow`) is tested on its own; here a
//! stand-in keeps what each view hands it, and the test hands each
//! later document over as that script would.

use std::collections::BTreeMap;

use itertools::Itertools;
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::RiskLevel;
use serde_json::{Value, json};

use super::*;
use crate::map::{CallGraph, Computed, Mark, Node, Risk};
use crate::page_stand_in::{Page, changed, set};

const MAP_HELPERS: &str = include_str!("../../tests/map_page.js");
const PROGRESS_HELPERS: &str = include_str!("progress_page.js");
const LEAP_HELPERS: &str = include_str!("leap_page.js");
const BACKLOG_HELPERS: &str = include_str!("backlog_page.js");
const DECISIONS_HELPERS: &str = include_str!("decisions_page.js");
const METRICS_HELPERS: &str = include_str!("metrics_page.js");
const HELPERS: &str = include_str!("work_page.js");

/// The following script's stand-in: it keeps what each view hands it,
/// by the path the view asks at, and where two parts of the page ask at
/// one path (the Progress view and the bar), a document handed over
/// there reaches both. Also a count of the map's drawings,
/// kept from when `__counted` is called.
const FOLLOW: &str = "var __follows = {};\n\
                      function follow(asks, draw, every) {\n\
                        var before = __follows[asks];\n\
                        __follows[asks] = before\n\
                          ? function (doc) { before(doc); draw(doc); }\n\
                          : draw;\n\
                      }\n\
                      var __draws = 0;\n\
                      function __counted() {\n\
                        var show = window.showMap;\n\
                        window.showMap = function (doc) { __draws += 1; show(doc); };\n\
                      }\n";

/// A time in the log: a fixed one, so nothing here reads the clock.
const AT: u64 = 1_765_000_000_000;

/// A phase's progress, with one item.
fn progress(goal: &str) -> Value {
    json!({
        "phase": {"id": "P-2", "goal": goal, "state": "open", "branch": null},
        "phase_state": {
            "phase": "P-2", "line": "0 of 1 items merged; 1 not started",
            "items": 1, "merged": 0, "in_progress": [], "set_aside": [], "not_started": 1,
            "open_decisions": [], "retire_requests": [], "sent_back": [], "follow_ups": 0,
            "faults": [], "running": [],
            "ready_to_close": false, "reviewed": false, "reviews": [],
            "spot_check": {"state": "missing"}, "after_merge": []
        },
        "next_phase": null,
        "items": [{"id": "I-1", "goal_start": "The work.", "state": "ready", "seat": null,
                   "waits_on": [], "audited_by": [], "decisions": [], "messages": []}],
        "graph": {"nodes": [{"id": "I-1", "kind": "item", "state": "ready", "phase": null}],
                  "edges": [], "unlinked": 1},
        "seats": [],
        "supervisor": {"state": "up", "line": "supervisor: running; it starts the seats"},
        "decisions": [], "failed_checks": [], "events": [],
        "built_at": AT, "stale_after_seconds": 60, "look_error": null,
        "config_unreadable": false
    })
}

/// The leap 7 of P-2, as the Leap document carries it: two functions of
/// `src/a.rs`, `one` on lines 3 to 5 and `two` on line 9, each with the
/// lines the view writes for it, and colours for the first line of
/// `one`.
fn leap() -> Value {
    let place = |n: u64, function: &str, start: u64, code: &str| {
        json!({
            "place": n, "path": "src/a.rs", "function": function, "start": start,
            "end": start + code.lines().count() as u64 - 1, "changed": false,
            "code": code, "last_changed": null, "risk": null, "dependents": 0,
            "spot_picks": []
        })
    };
    let shown = |n: u64, function: &str| {
        json!({
            "heading": format!("{n}. src/a.rs {function}"),
            "orientation": [
                format!("last changed for {function}"),
                "risk: none rated",
                "no spot check has drawn it"
            ],
            "answer": format!("ris leap --answer \"what is wrong\" --draw 7 --place {n}"),
            "nothing_wrong": format!("ris leap --nothing-wrong --draw 7 --place {n}"),
            "answered": []
        })
    };
    json!({
        "line": "leap 7 of P-2 at 1a2b3c4d5e6f: 2 place(s)",
        "leap": {
            "phase": "P-2", "draw": 7, "commit": "1a2b3c4d5e6f",
            "places": [
                place(1, "one", 3, "fn one() {\n    1\n}\n"),
                place(2, "two", 9, "fn two() {}\n")
            ]
        },
        "shown": [shown(1, "one"), shown(2, "two")],
        "colours": {"src/a.rs": {
            "old": {},
            "new": {"3": [[0, 2, "keyword"], [3, 6, "function"]]}
        }},
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    })
}

/// The Leap document with no leap to show.
fn no_leap() -> Value {
    json!({
        "line": "no leap has been drawn in P-2: `ris leap` draws one and shows it here",
        "leap": null, "shown": [], "colours": {},
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    })
}

/// The items outside the open phase P-2: I-5 tagged for P-3, whose goal
/// starts with `goal`, and in no phase I-6 and I-7, which waits on I-6.
fn backlog(goal: &str) -> Value {
    let item = |id: &str, phase: Value, start: &str, waits_on: &[&str]| {
        json!({
            "id": id, "phase": phase, "goal_start": start,
            "goal": format!("{start} And the rest of it."),
            "state": if waits_on.is_empty() { "ready" } else { "waiting" },
            "waits_on": waits_on, "depends_on": waits_on,
            "bring_in": format!("ris item bring-in {id}")
        })
    };
    json!({
        "open": "P-2",
        "line": "3 item(s) outside the open phase, P-2: \
                 1 tagged for a phase not yet open, 2 in no phase",
        "items": [
            item("I-5", json!("P-3"), goal, &[]),
            item("I-6", Value::Null, "First.", &[]),
            item("I-7", Value::Null, "After I-6.", &["I-6"])
        ],
        "groups": [
            {"phase": "P-3", "lines": [{"id": "I-5", "branch": "", "above": false}]},
            {"phase": null, "lines": [
                {"id": "I-6", "branch": "", "above": false},
                {"id": "I-7", "branch": "└── ", "above": false}
            ]}
        ],
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    })
}

/// `doc` with the list at `pointer` less its item `at`.
fn without_item(doc: &Value, pointer: &str, at: usize) -> Value {
    changed(doc, pointer, &|list| {
        let items = list.as_array().expect("a list");
        assert!(at < items.len(), "the list has no item {at}");
        items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != at)
            .map(|(_, item)| item.clone())
            .collect()
    })
}

/// `doc` with `first` put before the items of the list at `pointer`.
fn with_first(doc: &Value, pointer: &str, first: Value) -> Value {
    changed(doc, pointer, &|list| {
        std::iter::once(&first)
            .chain(list.as_array().expect("a list"))
            .cloned()
            .collect()
    })
}

/// A decision taken, as the document carries it: raised by heron and
/// taken by the person at `AT` plus `minutes`, in the open phase P-2.
fn taken(id: &str, class: &str, about: Value, chosen: usize, minutes: u64) -> Value {
    json!({
        "taken_at": AT + minutes * 60_000,
        "phase": "P-2",
        "decision": {
            "id": id, "class": class, "by": {"kind": "agent", "seat": "heron"},
            "about": about, "question": format!("Which way for {id}?"),
            "options": ["this way", "that way"], "recommended": 0,
            "state": "taken", "explained": false,
            "taken_by": {"kind": "person"}, "chosen": chosen,
            "rationale": format!("Because of {id}.")
        },
        "explanation": null
    })
}

/// D-4, heron's, which the person sent back as unclear, as the
/// Decisions document carries it.
fn sent_back() -> Value {
    json!({
        "decision": {
            "id": "D-4", "class": "substantive", "by": {"kind": "agent", "seat": "heron"},
            "about": "I-6", "question": "Which way for D-4?",
            "options": ["this way", "that way"], "recommended": 0,
            "state": "sent_back",
            "sent_back": {"by": {"kind": "person"}, "why": "What does this way change?"},
            "explained": false
        },
        "explanation": null
    })
}

/// Three decisions taken, the newest first: D-3, substantive, in P-2,
/// with a case and the second option chosen; D-2, substantive, in P-1,
/// answered outside its options; D-1, mechanical, taken by heron with
/// no phase open. The person took the other two.
fn decisions() -> Value {
    let d3 = set(
        &taken("D-3", "substantive", json!("I-7"), 1, 30),
        "/decision/explained",
        json!(true),
    );
    let d3 = set(
        &d3,
        "/explanation",
        json!({
            "by": {"kind": "agent", "seat": "heron"},
            "summary": "Which way the work goes.",
            "options": [
                {"option": 0, "text": "this way", "pros": ["short"], "cons": []},
                {"option": 1, "text": "that way", "pros": [], "cons": ["long"]}
            ],
            "why": "It is short.",
            "facts": [{"fact": "the item asks for it", "checked": true, "how": "I-6"}]
        }),
    );
    let d2 = set(
        &taken("D-2", "substantive", Value::Null, 2, 20),
        "/decision/other",
        json!("neither way"),
    );
    let d2 = set(&d2, "/phase", json!("P-1"));
    let d1 = set(
        &taken("D-1", "mechanical", json!("I-5"), 0, 10),
        "/phase",
        Value::Null,
    );
    let d1 = set(
        &d1,
        "/decision/taken_by",
        json!({"kind": "agent", "seat": "heron"}),
    );
    let phase = |id: &str, goal: &str, state: &str| json!({"id": id, "goal": goal, "state": state, "branch": null});
    json!({
        "line": "3 decision(s) taken, the newest first: 2 substantive, 1 mechanical",
        "waiting": [],
        "follow_ups": 0,
        "decisions": [d3, d2, d1],
        "sent_back": [sent_back()],
        "retire_requests": [{
            "item": "I-8", "seat": "heron", "reason": "I-6 already does it",
            "said": "heron asks to retire I-8: I-6 already does it"
        }],
        "retire_line": "1 retire request(s) wait on you, apart from the decisions",
        "retire_answers": crate::render::retire::answers_to_any(),
        "phases": [
            phase("P-2", "show the work", "open"),
            phase("P-1", "the first work", "closed")
        ],
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    })
}

/// The measurements of most tests, as the Metrics view's document has
/// them for the log of two phases the metrics tests write
/// (`super::super::metrics::tests::two_phases`): P-2 open, with I-3,
/// and P-1 closed, with I-1 merged and I-2 not.
fn metrics() -> Value {
    let l = super::super::metrics::tests::two_phases();
    serde_json::to_value(super::super::metrics::view(&l, AT)).unwrap()
}

/// A changed file with one marked line, so its row can be expanded.
fn node(path: &str) -> Node {
    let low = Computed {
        level: RiskLevel::Low,
        signals: Vec::new(),
    };
    Node {
        path: path.to_owned(),
        language: Some("rust"),
        status: "modified",
        added: 2,
        removed: 1,
        external: vec!["network"],
        contract: false,
        weight: 3.0,
        dependents: 0,
        risk: Some(Risk {
            level: RiskLevel::Low,
            computed: low,
            judged: None,
        }),
        functions: Some(Vec::new()),
        marks: Some(vec![Mark {
            line: 2,
            kind: "network",
            function: None,
            risk: None,
        }]),
    }
}

/// The document that holds no map, built and looked at at `at`.
fn no_map(at: u64) -> schema::MapLive {
    schema::MapLive {
        open: false,
        map: None,
        tip_item: None,
        tip_merged_at: None,
        judged_at: None,
        built_at: at,
        looked_at: at,
        stale_after_seconds: 60,
        look_error: None,
    }
}

/// The open phase's map of the files at `paths`, each changed, at the
/// commit `tip`, which the merge of `item` put there; built at `at`.
fn map(tip: &str, item: u32, at: u64, paths: &[&str]) -> schema::MapLive {
    let named = |p: &&str| (*p).to_owned();
    schema::MapLive {
        open: true,
        map: Some(schema::Map {
            phase: Some(PhaseId(2)),
            base: Some("0".repeat(40)),
            tip: tip.to_owned(),
            tip_ref: "phase/P-2".to_owned(),
            totals: schema::MapTotals {
                files: paths.len(),
                changed: paths.len(),
                added: 2,
                removed: 1,
                outside: paths.len(),
                tests: schema::MapTests::default(),
            },
            nodes: paths.iter().map(|p| node(p)).collect(),
            ranked: paths.iter().map(named).collect(),
            edges: Vec::new(),
            diffs: paths
                .iter()
                .map(|p| (named(p), "@@ -1,1 +1,2 @@\n-was\n+now\n+more\n".to_owned()))
                .collect(),
            call_graph: CallGraph::default(),
            colours: BTreeMap::new(),
        }),
        tip_item: Some(ItemId(item)),
        tip_merged_at: Some(at),
        judged_at: None,
        ..no_map(at)
    }
}

fn value(doc: &schema::MapLive) -> Value {
    serde_json::to_value(doc).unwrap()
}

/// The page's address when it shows the view `name`.
fn at(name: &str) -> String {
    format!("#view={name}")
}

/// The first map document of most tests: two files, at a commit I-251's
/// merge put there.
fn first_map() -> Value {
    value(&map("1a2b3c4d5e6f", 251, AT, &["src/a.rs", "src/b.rs"]))
}

/// The nonce the tests' page is written with.
const NONCE: &str = "9f8e7d6c5b4a3210";

/// How a script element of the tests' page that is run opens.
fn run_tag() -> String {
    format!("<script nonce=\"{NONCE}\">")
}

/// The showing the tests' page is written for: the person's window.
const SHOWING: Showing = Showing {
    nonce: NONCE,
    acts_as: &Actor::Person,
};

/// The page's own scripts, in the order they run: the progress view's,
/// the map's, the leap's, the backlog's, the decisions', the metrics'
/// and the shell's, which are its last seven script elements.
fn scripts(html: &str) -> Vec<&str> {
    let tag = run_tag();
    let last: Vec<&str> = html
        .rsplit(tag.as_str())
        .take(7)
        .map(|s| &s[..s.find("</script>").expect("a closed script")])
        .collect();
    last.into_iter().rev().collect()
}

impl Docs {
    /// `progress` and `map`, with the leap, the backlog, the decisions
    /// and the metrics of most tests.
    fn of(progress: &Value, map: &Value) -> Self {
        Self {
            progress: progress.clone(),
            map: map.clone(),
            leap: leap(),
            backlog: backlog("Later work."),
            decisions: decisions(),
            metrics: metrics(),
            records: records(),
        }
    }

    /// The page with these documents written in, as `compose` writes it
    /// for the person's window.
    fn page(&self, view: View) -> String {
        compose(self, view, &SHOWING)
    }
}

/// The page with `progress` and `map` as its first documents, and the
/// backlog and decisions of most tests, opened at the address `address`
/// (what follows `#`, with it, or nothing), at the time `AT`, after its
/// scripts have run.
fn open(progress: &Value, map: &Value, address: &str) -> Page {
    open_on(progress, map, address, View::Progress)
}

/// As `open`, for a page written to open on `view`.
fn open_on(progress: &Value, map: &Value, address: &str, view: View) -> Page {
    open_all(&Docs::of(progress, map), address, view)
}

/// As `open_on`, with `docs` as the views' first documents.
fn open_all(docs: &Docs, address: &str, view: View) -> Page {
    open_as(docs, address, view, Some(&Actor::Person))
}

/// The acting script's stand-in: it keeps what each view asks the
/// window to do, with what the view does with the answer, for the test
/// to answer as the window would (`answer`).
const ACT: &str = "var __acts = [];\n\
                   function act(asked, done) { __acts.push({ asked: asked, done: done }); }\n";

/// As `open_all`, in a window that acts as `acts_as`; with none, as the
/// page is where nothing acts for it, with no script to ask with.
fn open_as(docs: &Docs, address: &str, view: View, acts_as: Option<&Actor>) -> Page {
    let html = docs.page(view);
    let page = Page::run(&html, "work-map-data", MAP_HELPERS, "")
        .unwrap_or_else(|e| panic!("the stand-in: {e}"));
    if let Some(actor) = acts_as {
        page.act(ACT);
        page.act(&format!(
            "document.getElementById('work-acts-as').textContent = {};",
            Value::String(serde_json::to_string(actor).unwrap())
        ));
    }
    page.act("var __mapState = __state;");
    page.act(PROGRESS_HELPERS);
    page.act("var __progressState = __state;");
    page.act(LEAP_HELPERS);
    page.act(BACKLOG_HELPERS);
    page.act(DECISIONS_HELPERS);
    page.act(METRICS_HELPERS);
    page.act(HELPERS);
    page.act(FOLLOW);
    // What the views share is the page's own, run as it is.
    page.act(SHARED);
    page.act(crate::map::CODE_ROW);
    // The stand-in fills one element with its document; the others are
    // filled here.
    for (id, doc) in [
        ("progress-data", &docs.progress),
        ("leap-data", &docs.leap),
        ("backlog-data", &docs.backlog),
        ("decisions-data", &docs.decisions),
        ("metrics-data", &docs.metrics),
        ("records-data", &docs.records),
    ] {
        page.act(&format!(
            "document.getElementById('{id}').textContent = {};",
            Value::String(doc.to_string())
        ));
    }
    // The records' pane is the shell's, run as it is, asking the stand-in
    // for each record.
    page.act(&record_stand_in());
    page.act(crate::records::SCRIPT);
    page.act(&format!(
        "window.location.hash = {};",
        Value::String(address.to_owned())
    ));
    page.act(&format!("__clock({AT});"));
    // The map's drawings are counted from before the shell runs, which
    // is what first has the map drawn.
    let [
        progress_view,
        map_view,
        leap_view,
        backlog_view,
        decisions_view,
        metrics_view,
        shell,
    ] = scripts(&html)[..]
    else {
        panic!("the page has its seven scripts");
    };
    page.act(progress_view);
    page.act(map_view);
    page.act(leap_view);
    page.act(backlog_view);
    page.act(decisions_view);
    page.act(metrics_view);
    page.act("__counted();");
    page.act(shell);
    page
}

fn work(page: &Page) -> Value {
    read(page, "__work()")
}

fn read(page: &Page, code: &str) -> Value {
    serde_json::from_str(&page.eval(code).expect("the page reads back")).unwrap()
}

/// Hand the view that asks at `asks` a later document, as the script
/// that follows the window does.
fn hand(page: &Page, asks: &str, doc: &Value) {
    page.act(&format!("__follows[{asks:?}]({doc});"));
}

/// How many times the map has been drawn, the first time included.
fn draws(page: &Page) -> u64 {
    page.eval("String(__draws)").unwrap().parse().unwrap()
}

/// A time as the page's clock shows it, which is the reader's own: the
/// page's engine says what that is here, so no test gives a time zone.
fn clock(page: &Page, ms: u64) -> String {
    page.eval(&format!(
        "(function () {{ var d = new Date({ms}); \
         var pad = function (n) {{ return (n < 10 ? '0' : '') + n; }}; \
         return pad(d.getHours()) + ':' + pad(d.getMinutes()); }}())"
    ))
    .unwrap()
}

#[test]
fn the_parts_of_a_page_are_its_style_its_markup_and_its_last_script() {
    let page = "<html><head><style>a { b: c }</style></head>\n\
                <body class=\"x\">\n<p id=\"p\"></p>\n\
                <script id=\"d\" type=\"application/json\">{}</script>\n\
                <script>one();</script>\n<script>two();</script>\n</body></html>";
    let found = parts(page);
    assert_eq!(found.style, "a { b: c }");
    assert_eq!(found.body, "\n<p id=\"p\"></p>\n");
    assert_eq!(found.script, "two();");
}

/// Text written into the page is never taken for a place to write
/// something else, whichever is written first.
#[test]
fn only_the_template_s_own_places_are_filled() {
    assert_eq!(
        fill(
            "a /*ONE*/ b /*TWO*/ c",
            &[("/*ONE*/", "/*TWO*/"), ("/*TWO*/", "/*ONE*/")]
        ),
        "a /*TWO*/ b /*ONE*/ c"
    );
    // A document that holds a place's marker is still one document.
    let decided = set(
        &decisions(),
        "/line",
        json!("/*DECISIONS_DATA*/ <!--DECISIONS_BODY-->"),
    );
    let measured = set(
        &metrics(),
        "/line",
        json!("/*METRICS_DATA*/ <!--METRICS_BODY-->"),
    );
    let html = Docs {
        backlog: backlog("/*BACKLOG_DATA*/ <!--BACKLOG_BODY-->"),
        decisions: decided,
        metrics: measured,
        ..Docs::of(&progress("/*MAP_DATA*/ <!--MAP_BODY-->"), &first_map())
    }
    .page(View::Progress);
    assert_eq!(html.matches("id=\"work-map-data\"").count(), 1);
    assert_eq!(html.matches("id=\"map-head\"").count(), 1);
    assert_eq!(html.matches("id=\"backlog-head\"").count(), 1);
    assert_eq!(html.matches("id=\"decisions-head\"").count(), 1);
    assert_eq!(html.matches("id=\"metrics-head\"").count(), 1);
    for marker in [
        "/*PROGRESS_STYLE*/",
        "/*MAP_STYLE*/",
        "/*LEAP_STYLE*/",
        "/*LEAP_SCRIPT*/",
        "/*SHARED*/",
        "/*CODE*/",
        "/*BACKLOG_STYLE*/",
        "/*BACKLOG_SCRIPT*/",
        "/*DECISIONS_STYLE*/",
        "/*DECISIONS_SCRIPT*/",
        "/*METRICS_STYLE*/",
        "/*METRICS_SCRIPT*/",
        "/*STATES_STYLE*/",
        "/*STATES*/",
        "/*D3*/",
        "/*FOLLOW*/",
        "/*RECORDS*/",
        "/*RECORDS_DATA*/",
    ] {
        assert!(!html.contains(marker), "{marker} is filled");
    }
}

/// The page holds each of the five pages' parts once, the script that
/// asks the window for documents, and no element of the map page that
/// would have the map drawn before its view is shown.
#[test]
fn the_page_is_made_of_the_five_pages_parts() {
    let html = Docs::of(&progress("show the work"), &first_map()).page(View::Progress);
    for id in [
        "progress-head",
        "page",
        "map-head",
        "list-rows",
        "pane-body",
        "leap-head",
        "leap-place",
        "leap-code",
        "backlog-head",
        "backlog",
        "decisions-head",
        "decisions-list",
        "decisions-detail",
        "metrics-head",
        "metrics-phases",
        "metrics-detail",
        "record",
        "record-body",
        "records-data",
    ] {
        assert_eq!(html.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
    }
    assert!(html.contains(crate::follow::SCRIPT));
    assert_eq!(html.matches(crate::records::SCRIPT).count(), 1);
    // The states' colours are stated once for the views that draw one.
    assert_eq!(html.matches(crate::render::state_style::STATES).count(), 1);
    assert!(html.contains("var drawMap = function (doc, open) {"));
    assert!(html.contains("window.showProgress = function (doc) {"));
    assert!(html.contains("window.showLeap = function (doc) {"));
    // What the views share is written once.
    assert_eq!(html.matches(SHARED).count(), 1);
    assert_eq!(html.matches(crate::map::CODE_ROW).count(), 1);
    assert!(html.contains("window.showBacklog = function (doc) {"));
    assert!(html.contains("window.showDecisions = function (doc) {"));
    assert!(html.contains("window.showMetrics = function (doc) {"));
    assert!(!html.contains("id=\"map-data\""));
    // An id is one element's, across the pages' markup and the shell's.
    let (markup, _, _) = crate::page_stand_in::parts(&html, "work-map-data");
    let ids: Vec<String> = crate::page_stand_in::elements(markup)
        .iter()
        .filter_map(|e| e["attrs"]["id"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        ids.iter().unique().count(),
        ids.len(),
        "an id is given twice"
    );
}

/// The documents the tests give the page are documents the schema
/// allows, so a test cannot pass on a shape nothing builds.
#[test]
fn the_test_documents_fit_the_schema() {
    let schema = crate::schema::document();
    let fits = |page: &str, doc: &Value| {
        let def = json!({
            "$schema": schema["$schema"],
            "$ref": format!("#/$defs/page.{page}"),
            "$defs": schema["$defs"],
        });
        let validator = jsonschema::validator_for(&def).expect("the schema compiles");
        let errors: Vec<String> = validator.iter_errors(doc).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{page}: {errors:?}");
    };
    fits("progress", &progress("show the work"));
    fits("map", &first_map());
    fits("map", &value(&no_map(AT)));
    fits("leap", &leap());
    fits("leap", &no_leap());
    fits("backlog", &backlog("Later work."));
    fits("decisions", &decisions());
    fits("metrics", &metrics());
    fits("records", &records());
}

/// The progress document with the supervisor in `state`, said of as
/// `line`.
fn supervised(state: &str, line: &str) -> Value {
    set(
        &progress("show the work"),
        "/supervisor",
        json!({"state": state, "line": line}),
    )
}

/// The bar marks where the supervisor stands, as the progress document
/// gives it: the state as the mark's class, which colours it, a shape
/// and a label of the state's own, and as its title the line `ris
/// status` prints, with the next step where it is down. The mark is in
/// the bar, so it is drawn with the Map view open as with Progress, and
/// a later document changes it whichever view is shown.
#[test]
fn the_bar_marks_where_the_supervisor_stands_in_every_view() {
    const UP: &str = "supervisor: running; it starts the seats";
    const DOWN: &str = "supervisor: not running; `ris up` starts it\n  \
                        last recorded exit: nothing left to do";
    const FAULT: &str = "supervisor: not running, so no seat will be started or started again\n  \
                         next: `ris up` brings it back\n  \
                         supervisor ended with no record";
    let marked = |class: &str, shape: &str, label: &str, title: &str| {
        json!({
            "hidden": false, "class": class, "shape": shape,
            "label": label, "title": title
        })
    };
    // The mark is the bar's own, outside every view: the stand-in keeps
    // no element inside another, so the markup is read for it.
    let bar = between(SHELL, "<nav id=\"bar\"", "</nav>");
    assert!(bar.contains("<span id=\"supervisor\" role=\"img\"></span>"));
    let up = marked("up", "\u{25CF}", "supervisor: up", UP);
    let down = marked(
        "down",
        "\u{25CB}",
        "supervisor: down, with nothing for it to do",
        DOWN,
    );
    let fault = marked("fault", "\u{25B2}", "supervisor: down, at fault", FAULT);
    let mark = |page: &Page| read(page, "__supervisor()");

    // The first document's state, on the view the page opens on.
    let page = open(&supervised("up", UP), &first_map(), "");
    assert_eq!(work(&page)["selected"], json!(["progress"]));
    assert_eq!(mark(&page), up);
    // A later document changes the mark.
    hand(&page, "progress", &supervised("fault", FAULT));
    assert_eq!(mark(&page), fault);

    // With the Map view open, the mark is drawn as before, and follows
    // the progress document as it did.
    page.act("__tabClick('map');");
    assert_eq!(work(&page)["selected"], json!(["map"]));
    assert_eq!(work(&page)["hidden"]["progress"], true);
    assert_eq!(mark(&page), fault);
    hand(&page, "progress", &supervised("down", DOWN));
    assert_eq!(mark(&page), down);
    hand(&page, "progress", &supervised("up", UP));
    assert_eq!(mark(&page), up);

    // A page opened on the Map view marks its first document's state.
    for (state, line, drawn) in [("down", DOWN, &down), ("fault", FAULT, &fault)] {
        let page = open(&supervised(state, line), &first_map(), &at("map"));
        assert_eq!(work(&page)["selected"], json!(["map"]));
        assert_eq!(mark(&page), *drawn, "{state}");
    }
}

/// Each state's mark has a colour of its own in the bar: the colour of a
/// seat that is running for up, the quiet colour for down, and the
/// colour of a seat that has stopped for a fault.
#[test]
fn each_state_of_the_supervisor_has_its_colour() {
    for (state, colour) in [
        ("up", "--added"),
        ("down", "--faint"),
        ("fault", "--deleted"),
    ] {
        let rule = format!("#bar #supervisor.{state} {{ color: var({colour}); }}");
        assert!(SHELL.contains(&rule), "{rule}");
    }
    // Those are the colours the Progress view draws a seat in.
    let progress = super::super::progress::PAGE;
    assert!(progress.contains("#page .seat .running { color: var(--added); }"));
    assert!(progress.contains("#page .seat .stopped { color: var(--deleted); }"));
    assert!(progress.contains("#page .quiet { color: var(--faint); }"));
}

/// The decisions document in each of the four ways something waits on
/// the person or does not, with how many decisions and how many retire
/// requests wait in it: nothing, decisions only, retire requests only,
/// and both.
fn waits_on_the_person() -> [(Value, u64, u64); 4] {
    let no_requests = |doc: &Value| set(doc, "/retire_requests", json!([]));
    [
        (no_requests(&decisions()), 0, 0),
        (no_requests(&decisions_with_waiting()), 2, 0),
        (decisions(), 0, 1),
        (decisions_with_waiting(), 2, 1),
    ]
}

/// What waits on the person is counted from the decisions document: its
/// queued decisions and its open retire requests, each on its own.
#[test]
fn what_waits_on_the_person_is_counted_from_the_decisions_document() {
    let page = open(&progress("show the work"), &first_map(), "");
    for (doc, decisions, retires) in waits_on_the_person() {
        assert_eq!(
            read(&page, &format!("JSON.stringify(waitsOnPerson({doc}))")),
            json!({"decisions": decisions, "retires": retires})
        );
    }
    // A document that carries neither list has nothing waiting.
    assert_eq!(
        read(&page, "JSON.stringify(waitsOnPerson({}))"),
        json!({"decisions": 0, "retires": 0})
    );
}

/// The Decisions tab carries how many things wait on the person, the
/// decisions and the retire requests together, with how many of each as
/// its title, and carries nothing where nothing waits. The count is in
/// the bar, so it is drawn whichever view is shown, from the first
/// document and from each later one.
#[test]
fn the_decisions_tab_carries_how_many_things_wait_on_the_person() {
    // The count is the tab's own, inside its button: the stand-in keeps
    // no element inside another, so the markup is read for it.
    assert!(SHELL.contains(">Decisions<span id=\"decisions-waits\" hidden></span></button>"));
    let drawn = |decisions: u64, retires: u64| match decisions + retires {
        0 => json!({"hidden": true, "count": "", "title": ""}),
        all => json!({
            "hidden": false,
            "count": all.to_string(),
            "title": format!(
                "{decisions} decision(s) and {retires} retire request(s) wait on you"
            )
        }),
    };
    let tab = |page: &Page| read(page, "__decisionsWaits()");

    // A later document changes the count, on a view that is not the
    // Decisions view.
    let page = open(&progress("show the work"), &first_map(), &at("map"));
    assert_eq!(work(&page)["selected"], json!(["map"]));
    for (doc, decisions, retires) in waits_on_the_person() {
        hand(&page, "decisions", &doc);
        assert_eq!(tab(&page), drawn(decisions, retires));
    }

    // A page's first document is counted as it opens.
    for (doc, decisions, retires) in waits_on_the_person() {
        let docs = Docs {
            decisions: doc,
            ..Docs::of(&progress("show the work"), &first_map())
        };
        let page = open_all(&docs, "", View::Progress);
        assert_eq!(tab(&page), drawn(decisions, retires));
    }
}

/// The count is in the colour the bar marks a fault of the supervisor
/// in, its colour for what needs attention.
#[test]
fn the_count_of_what_waits_has_the_bar_s_colour_for_attention() {
    assert!(SHELL.contains("#bar #decisions-waits { margin-left: 6px; color: var(--deleted); }"));
    assert!(SHELL.contains("#bar #supervisor.fault { color: var(--deleted); }"));
}

#[test]
fn each_view_draws_its_own_document_and_asks_for_it_at_its_own_path() {
    let page = open(&progress("show the work"), &first_map(), "");
    // The page opens on the progress, and its address says so.
    let w = work(&page);
    assert_eq!(w["selected"], json!(["progress"]));
    assert_eq!(w["hidden"]["progress"], false);
    assert_eq!(w["hidden"]["map"], true);
    assert_eq!(w["hidden"]["leap"], true);
    assert_eq!(w["hidden"]["backlog"], true);
    assert_eq!(w["hidden"]["decisions"], true);
    assert_eq!(w["hidden"]["metrics"], true);
    assert_eq!(w["address"], at("progress"));
    assert_eq!(
        read(&page, "__progressState()")["title"],
        "P-2: show the work"
    );
    // The map is not drawn while its view has no room.
    assert_eq!(draws(&page), 0);

    // Each view asks where `ris ui` has the window serve it.
    let asked = read(&page, "JSON.stringify(Object.keys(__follows).sort())");
    assert_eq!(
        asked,
        json!([
            crate::backlog::ASKS,
            crate::decisions::ASKS,
            crate::leap_view::ASKS,
            crate::map_live::ASKS,
            crate::metrics_view::ASKS,
            crate::progress::ASKS,
            crate::records::ASKS
        ])
    );

    // The map's view, shown: its document is drawn, once.
    page.act("__tabClick('map');");
    let w = work(&page);
    assert_eq!(w["selected"], json!(["map"]));
    assert_eq!(w["hidden"]["progress"], true);
    assert_eq!(w["hidden"]["map"], false);
    assert_eq!(w["hidden"]["drawn"], false);
    assert_eq!(w["hidden"]["none"], true);
    assert_eq!(w["address"], at("map"));
    assert_eq!(w["map_title"], "P-2: change set over the source");
    assert_eq!(draws(&page), 1);
    let paths: Vec<Value> = read(&page, "__mapState()")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].clone())
        .collect();
    assert_eq!(paths, ["src/a.rs", "src/b.rs"]);

    // Each view draws a later document of its own, shown or not.
    hand(&page, "progress", &progress("show more of the work"));
    assert_eq!(
        read(&page, "__progressState()")["title"],
        "P-2: show more of the work"
    );
    assert_eq!(draws(&page), 1, "the progress does not draw the map");
    // Back and forth draws the map no more: nothing of it has changed.
    page.act("__tabClick('progress');");
    page.act("__tabClick('map');");
    assert_eq!(draws(&page), 1);
}

#[test]
fn the_page_opens_on_the_view_its_address_names() {
    let page = open(&progress("show the work"), &first_map(), &at("map"));
    let w = work(&page);
    assert_eq!(w["selected"], json!(["map"]));
    assert_eq!(w["hidden"]["progress"], true);
    assert_eq!(w["address"], at("map"));
    assert_eq!(w["map_title"], "P-2: change set over the source");
    // An address that gives neither is the progress, and then says so.
    for elsewhere in ["#elsewhere", "#map", "#view=", &at("nothing")] {
        let page = open(&progress("show the work"), &first_map(), elsewhere);
        let w = work(&page);
        assert_eq!(w["selected"], json!(["progress"]), "{elsewhere}");
        assert_eq!(w["address"], at("progress"), "{elsewhere}");
    }

    // With no view in its address, the page opens on the one it was
    // written to open on, and its address then says which; an address
    // that gives a view is still what decides.
    let (p, m) = (progress("show the work"), first_map());
    let page = open_on(&p, &m, "", View::Map);
    let w = work(&page);
    assert_eq!(w["selected"], json!(["map"]));
    assert_eq!(w["address"], at("map"));
    assert_eq!(draws(&page), 1);
    let page = open_on(&p, &m, &at("progress"), View::Map);
    assert_eq!(work(&page)["selected"], json!(["progress"]));

    // The backlog, by its address and as the view written in.
    for (address, view) in [
        (at("backlog"), View::Progress),
        (String::new(), View::Backlog),
    ] {
        let page = open_on(&p, &m, &address, view);
        let w = work(&page);
        assert_eq!(w["selected"], json!(["backlog"]), "{address} {view:?}");
        assert_eq!(w["hidden"]["backlog"], false);
        assert_eq!(w["hidden"]["progress"], true);
        assert_eq!(w["address"], at("backlog"));
        assert_eq!(draws(&page), 0, "the map is not drawn");
    }
}

/// Set to a fragment that is an element's id, the address would move
/// the focus to that element, or to the body (HTML, "scroll to the
/// fragment"), and the reader moving between the views by the keys
/// would lose their place. So the address of each view is the id of no
/// element in the page, in its markup or drawn by its scripts.
#[test]
fn the_address_of_a_view_is_no_element_s_id() {
    let page = open(&progress("show the work"), &first_map(), "");
    for view in View::ALL {
        page.act(&format!("__tabClick('{}');", view.as_str()));
        let address = work(&page)["address"].as_str().unwrap().to_owned();
        assert_eq!(address, at(view.as_str()));
        let id = Value::String(address["#".len()..].to_owned());
        assert_eq!(
            page.eval(&format!("String(__named({id}))")).unwrap(),
            "null"
        );
    }
    // The check itself finds an element by an id in the markup and by
    // one a script drew, so a view whose address were either would fail.
    for id in ["map", "progress-view", "items", "backlog"] {
        let found = page.eval(&format!("String(__named('{id}') !== null)"));
        assert_eq!(found.unwrap(), "true", "{id}");
    }
}

/// Where the keyboard's focus can be in each view: nowhere (the reader
/// clicked where nothing takes it), on the view's control in the bar,
/// and on a row the view drew.
const PLACES: [&str; 3] = ["nowhere", "on the control", "on a row"];

/// Code that puts the keyboard's focus at `place` in the view `view`.
fn focus_in(view: &str, place: &str) -> String {
    match (place, view) {
        ("nowhere", _) => "__blur();".to_owned(),
        ("on the control", v) => format!("__tab('{v}').focus();"),
        ("on a row", "progress") => "__focus('I-1');".to_owned(),
        ("on a row", "map") => "__rows()[0].focus();".to_owned(),
        // The Leap view draws no rows to focus: its code takes the focus.
        ("on a row", "leap") => "document.getElementById('leap-code').focus();".to_owned(),
        ("on a row", "backlog") => "__backlogRow('I-6').focus();".to_owned(),
        ("on a row", "decisions") => "__decisionsRow('D-2').focus();".to_owned(),
        ("on a row", "metrics") => "__metricsRow('P-1').focus();".to_owned(),
        other => panic!("no such place: {other:?}"),
    }
}

/// Which view is shown, which control has the focus, and the address.
fn switched(page: &Page) -> (Value, Value, Value) {
    let w = work(page);
    (
        w["selected"][0].clone(),
        w["focused"].clone(),
        w["address"].clone(),
    )
}

#[test]
fn the_views_are_switched_from_the_keyboard_wherever_the_focus_is() {
    let page = open(&progress("show the work"), &first_map(), "");
    // Each arrow moves through the six views in order and round again,
    // either way, wherever the focus is in the view it leaves; the focus
    // goes along to the control of the view shown.
    let shown = |v: &str| (json!(v), json!(v), json!(at(v)));
    for place in PLACES {
        for (key, order) in [
            (
                "ArrowRight",
                ["map", "leap", "backlog", "decisions", "metrics", "progress"],
            ),
            (
                "ArrowLeft",
                ["metrics", "decisions", "backlog", "leap", "map", "progress"],
            ),
        ] {
            // Each view is left for the next: the first is the one the
            // page opens on.
            for (from, to) in std::iter::once("progress").chain(order).zip(order) {
                page.act(&focus_in(from, place));
                page.act(&format!("__key('{key}');"));
                assert_eq!(
                    switched(&page),
                    shown(to),
                    "{key} from {from}, focus {place}"
                );
            }
        }
    }
    let progress_shown = shown("progress");

    // Any other key, or an arrow with a modifier, moves nothing.
    page.act("__key('a'); __key('ArrowDown');");
    assert_eq!(switched(&page), progress_shown);
    for modifier in ["altKey", "ctrlKey", "metaKey", "shiftKey"] {
        page.act(&format!(
            "__fire(document.activeElement, 'keydown', {{ key: 'ArrowRight', {modifier}: true }});"
        ));
        assert_eq!(switched(&page), progress_shown, "{modifier}");
    }

    // A control is pressed with Enter or Space, which is a click.
    page.act("__tabClick('map');");
    let w = work(&page);
    assert_eq!(w["selected"], json!(["map"]));
    assert_eq!(w["address"], at("map"));
    // Only the view shown is reached by the Tab key.
    assert_eq!(
        page.eval("__VIEWS.map(function (v) { return __tab(v).tabIndex; }).join()")
            .unwrap(),
        "-1,0,-1,-1,-1,-1"
    );
}

/// The arrow keys are left to what takes them itself: a field that takes
/// text, and a box they scroll sideways, such as the diff pane with a
/// line longer than it is wide. Content that is cut and does not scroll
/// takes nothing.
#[test]
fn where_the_focus_is_in_what_takes_the_arrow_keys_they_are_its_own() {
    let page = open(&progress("show the work"), &first_map(), &at("map"));
    page.act("__clickRow(0);");
    assert_eq!(read(&page, "__mapState()")["pane_path"], "src/a.rs");
    // The page's style sheet lets the pane scroll sideways; the stand-in
    // reads no sheet, so the test gives the pane that rule and a line
    // longer than the pane is wide.
    page.act(
        "var pane = document.getElementById('pane-body'); \
         pane.style.overflowX = 'auto'; pane.scrollWidth = 900; pane.clientWidth = 400; \
         pane.focus();",
    );
    for key in ["ArrowLeft", "ArrowRight"] {
        page.act(&format!("__key('{key}');"));
        let w = work(&page);
        assert_eq!(w["selected"], json!(["map"]), "{key} scrolls the pane");
    }
    // Every line fits: the arrows scroll nothing, so they are the page's.
    page.act("pane.scrollWidth = 400; __key('ArrowLeft');");
    assert_eq!(work(&page)["selected"], json!(["progress"]));

    // A row of the progress whose text is cut, wider than the row but
    // never scrolled, does not keep them.
    page.act(
        "var row = __line('I-1'); \
         row.style.overflowX = 'hidden'; row.scrollWidth = 900; row.clientWidth = 400; \
         row.focus(); __key('ArrowRight');",
    );
    assert_eq!(work(&page)["selected"], json!(["map"]));

    // The page has no field today; one put in keeps its arrows, as text
    // inside one does.
    page.act(
        "var field = document.createElement('input'); field.tabIndex = 0; \
         document.getElementById('map-head').appendChild(field); \
         field.focus(); __key('ArrowLeft');",
    );
    assert_eq!(work(&page)["selected"], json!(["map"]));
}

/// The keys each view had before keep doing what they did there: Enter
/// and Space open and close a row of the progress, Enter opens a file of
/// the map in the pane, and Escape closes the pane.
#[test]
fn enter_space_and_escape_still_do_what_they_did_in_each_view() {
    let page = open(&progress("show the work"), &first_map(), "");
    let opened = |page: &Page| read(page, "__progressState()")["lines"][0]["open"].clone();
    page.act("__focus('I-1'); __key('Enter');");
    assert_eq!(opened(&page), true);
    page.act("__key(' ');");
    assert_eq!(opened(&page), false);
    assert_eq!(work(&page)["selected"], json!(["progress"]));

    page.act("__tabClick('map'); __rows()[1].focus(); __key('Enter');");
    let state = read(&page, "__mapState()");
    assert_eq!(state["pane_path"], "src/b.rs");
    assert!(state["body"].as_str().unwrap().contains("paned"), "{state}");
    page.act("__key('Escape');");
    let state = read(&page, "__mapState()");
    assert!(
        !state["body"].as_str().unwrap().contains("paned"),
        "{state}"
    );
    assert_eq!(work(&page)["selected"], json!(["map"]));
}

#[test]
fn a_changed_map_is_drawn_again_with_the_reader_s_place_kept() {
    let page = open(&progress("show the work"), &first_map(), &at("map"));
    // The reader picks a file, scrolls its diff, and expands another.
    page.act("__clickRow(0);");
    page.act("document.getElementById('pane-body').scrollTop = 120;");
    page.act("__expand('src/b.rs');");
    let before = read(&page, "__mapState()");
    assert_eq!(before["pane_path"], "src/a.rs");
    assert_eq!(work(&page)["expanded"], json!(["src/b.rs"]));

    // A merge: another commit, another file, the same two as before.
    let merged = value(&map(
        "9f8e7d6c5b4a",
        252,
        AT + 5_000,
        &["src/a.rs", "src/b.rs", "src/c.rs"],
    ));
    hand(&page, "map", &merged);
    assert_eq!(draws(&page), 2);
    let after = read(&page, "__mapState()");
    assert_eq!(after["rows"].as_array().unwrap().len(), 3);
    assert_eq!(after["pane_path"], "src/a.rs", "the file stays picked");
    assert_eq!(after["rows"][0]["picked"], true);
    assert!(after["body"].as_str().unwrap().contains("paned"), "{after}");
    assert_eq!(after["pressed"]["list"], "true");
    let w = work(&page);
    assert_eq!(w["pane_scroll"], 120, "its diff stays where it was read to");
    assert_eq!(
        w["expanded"],
        json!(["src/b.rs"]),
        "what was open stays open"
    );
    assert!(
        w["line"]
            .as_str()
            .unwrap()
            .contains("commit 9f8e7d6, I-252")
    );

    // The reader's place in another view of the map is kept too.
    page.act("__click('view-graph');");
    let again = value(&map(
        "9f8e7d6c5b4a",
        252,
        AT + 6_000,
        &["src/a.rs", "src/b.rs", "src/c.rs"],
    ));
    hand(&page, "map", &again);
    assert_eq!(read(&page, "__mapState()")["pressed"]["graph"], "true");

    // The picked file gone from the phase: its pane closes, and the rest
    // of the place is kept.
    let without = value(&map("77aa66bb55cc", 253, AT + 9_000, &["src/b.rs"]));
    hand(&page, "map", &without);
    let after = read(&page, "__mapState()");
    assert!(
        !after["body"].as_str().unwrap().contains("paned"),
        "{after}"
    );
    assert_eq!(after["rows"].as_array().unwrap().len(), 1);
    assert_eq!(after["pressed"]["graph"], "true");
    assert_eq!(work(&page)["expanded"], json!(["src/b.rs"]));

    // The controls act on the map as drawn now, once each.
    page.act("__click('view-list'); __clickRow(0);");
    assert_eq!(read(&page, "__mapState()")["pane_path"], "src/b.rs");
    page.act("__key('Escape');");
    let closed = read(&page, "__mapState()");
    assert!(!closed["body"].as_str().unwrap().contains("paned"));
}

#[test]
fn the_line_says_what_is_drawn_and_when_it_is_not_current() {
    let page = open(&progress("show the work"), &first_map(), &at("map"));
    let at = clock(&page, AT);
    let w = work(&page);
    assert_eq!(
        w["line"],
        format!("current view: commit 1a2b3c4, I-251 merged at {at}")
    );
    assert_eq!(w["line_stale"], false);
    assert_eq!(w["line_failed"], false);

    // A judgement taken in: the map is built again, and the line says
    // when the judgement was recorded.
    let judged = schema::MapLive {
        tip_merged_at: Some(AT),
        judged_at: Some(AT + 119_000),
        ..map("1a2b3c4d5e6f", 251, AT + 120_000, &["src/a.rs", "src/b.rs"])
    };
    page.act(&format!("__clock({});", AT + 120_000));
    hand(&page, "map", &value(&judged));
    let then = clock(&page, AT + 119_000);
    assert_eq!(
        work(&page)["line"],
        format!(
            "current view: commit 1a2b3c4, I-251 merged at {at}; \
             a judgement last taken in at {then}"
        )
    );
    assert_eq!(draws(&page), 2);

    // A look that failed: the last map stands, and the line says the
    // view is not current and why. Nothing is drawn again for it.
    let failed = schema::MapLive {
        look_error: Some("the store is busy".to_owned()),
        ..judged.clone()
    };
    hand(&page, "map", &value(&failed));
    let w = work(&page);
    let said = w["line"].as_str().unwrap();
    assert!(
        said.starts_with("not current: the latest look at the work failed: the store is busy; "),
        "{said}"
    );
    assert!(
        said.contains("last drawn: commit 1a2b3c4, I-251 merged at"),
        "{said}"
    );
    assert_eq!(w["line_failed"], true);
    assert_eq!(w["line_stale"], false);
    assert_eq!(draws(&page), 2);

    // Looks succeed again, and say so: current, and still not redrawn.
    let looked = schema::MapLive {
        looked_at: AT + 150_000,
        ..judged.clone()
    };
    page.act(&format!("__clock({});", AT + 150_000));
    hand(&page, "map", &value(&looked));
    let w = work(&page);
    assert!(w["line"].as_str().unwrap().starts_with("current view: "));
    assert_eq!(w["line_failed"], false);
    assert_eq!(draws(&page), 2);

    // Nothing hands the page a document for longer than its bound: the
    // page finds that out by its own clock, and says the window has
    // stopped following. Just inside the bound it does not.
    page.act(&format!("__clock({}); __tick();", AT + 150_000 + 60_000));
    assert_eq!(work(&page)["line_stale"], false);
    page.act(&format!("__clock({}); __tick();", AT + 150_000 + 60_001));
    let w = work(&page);
    assert_eq!(w["line_stale"], true);
    let said = w["line"].as_str().unwrap();
    assert!(said.starts_with("not current: this window has stopped following the work"));
    assert!(said.contains("run ris ui again"), "{said}");
    assert_eq!(draws(&page), 2);
}

#[test]
fn with_no_phase_open_the_map_view_says_so_and_draws_the_next_phase_s_map() {
    let page = open(&progress("show the work"), &value(&no_map(AT)), &at("map"));
    let w = work(&page);
    assert_eq!(w["hidden"]["drawn"], true);
    assert_eq!(w["hidden"]["none"], false);
    assert_eq!(w["none"], "no phase is open, so there is no map to draw");
    assert_eq!(draws(&page), 0);

    // A first build that failed has no map either, and says why.
    let failed = schema::MapLive {
        look_error: Some("not a git repository".to_owned()),
        ..no_map(AT)
    };
    hand(&page, "map", &value(&failed));
    let w = work(&page);
    assert_eq!(
        w["none"],
        "not current: the latest look at the work failed: not a git repository; \
         no map is drawn"
    );
    assert_eq!(w["hidden"]["none"], false);

    // A phase opens: its map is drawn, and the line is the map's.
    hand(&page, "map", &first_map());
    let w = work(&page);
    assert_eq!(w["hidden"]["drawn"], false);
    assert_eq!(w["hidden"]["none"], true);
    assert_eq!(w["map_title"], "P-2: change set over the source");
    assert_eq!(draws(&page), 1);

    // It closes: the map goes, and the view says none is open.
    hand(&page, "map", &value(&no_map(AT + 1_000)));
    let w = work(&page);
    assert_eq!(w["hidden"]["drawn"], true);
    assert_eq!(w["none"], "no phase is open, so there is no map to draw");
}

/// The page opened on its Backlog view, with `backlog` as its first
/// document.
fn on_backlog(backlog: &Value) -> Page {
    let docs = Docs {
        backlog: backlog.clone(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    open_all(&docs, &at("backlog"), View::Progress)
}

fn backlog_state(page: &Page) -> Value {
    read(page, "__backlogState()")
}

/// The text of each line the view drew, trimmed at its end.
fn texts(state: &Value) -> Vec<String> {
    state["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap().trim_end().to_owned())
        .collect()
}

#[test]
fn the_backlog_view_draws_its_document() {
    let page = on_backlog(&backlog("Later work."));
    let s = backlog_state(&page);
    assert_eq!(
        s["line"],
        "3 item(s) outside the open phase, P-2: 1 tagged for a phase not yet open, 2 in no phase"
    );
    // The phase's items first, under it, then those with none, each
    // group as the summary's tree.
    assert_eq!(s["groups"], json!(["tagged for P-3", "in no phase"]));
    assert_eq!(
        texts(&s),
        [
            "I-5  ready  Later work.",
            "I-6  ready  First.",
            "└── I-7  waiting on I-6  After I-6."
        ]
    );
    assert_eq!(s["details"], json!([]));
    assert_eq!(s["stale"], false);
    assert_eq!(s["failed"], false);

    // A document carrying the error of a failed look says so.
    let failed = set(
        &backlog("Later work."),
        "/look_error",
        json!("the store is busy"),
    );
    hand(&page, "backlog", &failed);
    let s = backlog_state(&page);
    assert_eq!(s["failed"], true);
    assert!(
        s["built"]
            .as_str()
            .unwrap()
            .contains("the latest look at the work failed: the store is busy"),
        "{s}"
    );
}

/// A row opens for its detail and closes again with a click, Enter or
/// Space: its whole goal, what it depends on, and the command that
/// brings it into the open phase, which the page gives and never runs.
#[test]
fn a_backlog_row_opens_and_closes() {
    let page = on_backlog(&backlog("Later work."));
    page.act("__fire(__backlogRow('I-7'), 'click');");
    let s = backlog_state(&page);
    assert_eq!(s["rows"][2]["open"], true);
    assert_eq!(
        s["details"],
        json!([[
            "After I-6. And the rest of it.",
            "depends on I-6",
            "brought into P-2 by: ris item bring-in I-7"
        ]])
    );
    // Enter closes it from the keyboard, and Space opens another; the
    // focus stays on the row, and the view shown stays the backlog.
    page.act("__backlogRow('I-7').focus(); __key('Enter');");
    let s = backlog_state(&page);
    assert_eq!(s["details"], json!([]));
    assert_eq!(s["focused"], "I-7");
    page.act("__backlogRow('I-5').focus(); __key(' ');");
    let s = backlog_state(&page);
    assert_eq!(s["details"][0][1], "depends on nothing");
    assert_eq!(work(&page)["selected"], json!(["backlog"]));

    // With no phase open there is none to bring an item into.
    let closed = changed(
        &set(&backlog("Later work."), "/open", Value::Null),
        "/items",
        &|items| {
            items
                .as_array()
                .unwrap()
                .iter()
                .map(|item| set(item, "/bring_in", Value::Null))
                .collect()
        },
    );
    hand(&page, "backlog", &closed);
    assert_eq!(
        backlog_state(&page)["details"][0][2],
        "no phase is open to bring it into"
    );
}

/// A later document is drawn in place of the first with the reader's
/// place kept: the rows opened, the scroll position and the row with
/// the keyboard's focus, where each is still there.
#[test]
fn a_later_backlog_is_drawn_with_the_reader_s_place_kept() {
    let page = on_backlog(&backlog("Later work."));
    page.act("__fire(__backlogRow('I-6'), 'click');");
    page.act("__backlogList().scrollTop = 80; __backlogRow('I-7').focus();");

    // I-5 is brought in and leaves; the rest stays.
    let later = set(
        &backlog("Later work."),
        "/line",
        json!(
            "2 item(s) outside the open phase, P-2: 0 tagged for a phase not yet open, 2 in no phase"
        ),
    );
    let later = without_item(&without_item(&later, "/items", 0), "/groups", 0);
    hand(&page, "backlog", &later);
    let s = backlog_state(&page);
    assert_eq!(s["line"], later["line"]);
    assert_eq!(s["groups"], json!(["in no phase"]));
    assert_eq!(s["rows"][0]["open"], true, "{s}");
    assert_eq!(s["details"][0][0], "First. And the rest of it.");
    assert_eq!(s["scroll"], 80);
    assert_eq!(s["focused"], "I-7");

    // The opened item gone too: nothing is open, and the rest is kept.
    let gone = set(
        &without_item(&later, "/items", 0),
        "/groups/0/lines",
        json!([{"id": "I-7", "branch": "", "above": false}]),
    );
    hand(&page, "backlog", &gone);
    let s = backlog_state(&page);
    assert_eq!(texts(&s), ["I-7  waiting on I-6  After I-6."]);
    assert_eq!(s["details"], json!([]));
    assert_eq!(s["focused"], "I-7");
}

/// The page opened at `address`, with the decisions of most tests.
fn on_decisions(address: &str) -> Page {
    open(&progress("show the work"), &first_map(), address)
}

fn decisions_state(page: &Page) -> Value {
    read(page, "__decisionsState()")
}

/// The lines of the decision shown, the time it was taken left out,
/// since the page shows it by the reader's own clock.
fn shown(state: &Value) -> Vec<String> {
    state["shown"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_owned())
        .filter(|t| !t.starts_with("taken by "))
        .collect()
}

#[test]
fn the_decisions_view_draws_its_document() {
    let page = on_decisions(&at("decisions"));
    let s = decisions_state(&page);
    assert_eq!(
        s["line"],
        "3 decision(s) taken, the newest first: 2 substantive, 1 mechanical"
    );
    // A decision sent back is shown as that, with what was unclear, and
    // not among those taken or as waiting on the person.
    assert_eq!(
        s["sent_back"],
        json!([
            "D-4  sent back to heron, being written again, and not waiting on you: \
             Which way for D-4?  (unclear: What does this way change?)"
        ])
    );
    // A request to retire an item is drawn apart from the decisions,
    // with its item, seat and reason, and how it is answered.
    assert_eq!(
        s["retire_requests"],
        json!([
            "1 retire request(s) wait on you, apart from the decisions",
            "heron asks to retire I-8: I-6 already does it",
            format!("answer: {}", crate::render::retire::answers_to_any())
        ])
    );
    assert_eq!(
        s["rows"],
        json!([
            "D-3  substantive  I-7  Which way for D-3?",
            "D-2  substantive  Which way for D-2?",
            "D-1  mechanical  I-5  Which way for D-1?"
        ])
    );
    // The newest is shown first, in full: the options with the one
    // chosen marked, who took it, the rationale and the case attached.
    assert_eq!(s["picked"], "D-3");
    assert_eq!(
        shown(&s),
        [
            "D-3  substantive  about I-7",
            "Which way for D-3?",
            "raised by heron",
            "  0: this way  (recommended)",
            "→ 1: that way",
            "Because of D-3.",
            "the case, explained by heron:",
            "Which way the work goes.",
            "0: this way",
            "+ short",
            "1: that way",
            "- long",
            "why 0: It is short."
        ]
    );
    let taken: Vec<&str> = s["shown"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.as_str())
        .filter(|t| t.starts_with("taken by "))
        .collect();
    assert_eq!(taken.len(), 1, "{s}");
    assert!(taken[0].starts_with("taken by the person, "), "{s}");

    // An answer outside the options is shown as one more, chosen; with
    // no case attached, the view says so.
    page.act("__fire(__decisionsRow('D-2'), 'click');");
    let s = decisions_state(&page);
    assert_eq!(
        shown(&s)[3..],
        [
            "  0: this way  (recommended)",
            "  1: that way",
            "→ 2: neither way  (an answer outside the options)",
            "Because of D-2.",
            "no case was attached"
        ]
    );

    // A text removed from the log is shown as removed, as `ris show`
    // shows it.
    let removed = set(
        &decisions(),
        "/decisions/0/decision/question",
        json!("[text removed]"),
    );
    hand(&page, "decisions", &removed);
    assert_eq!(
        decisions_state(&page)["rows"][0],
        "D-3  substantive  I-7  [text removed]"
    );
}

/// The next and the previous decision are reached by a key each and by
/// a click, which the address keeps; the keys are the view's only while
/// it is shown, and the bar lists them then.
#[test]
fn the_keys_and_a_click_move_between_decisions() {
    let page = on_decisions(&at("decisions"));
    assert_eq!(work(&page)["hidden"]["decisions_hint"], false);
    let picked = |page: &Page| {
        let s = decisions_state(page);
        (s["picked"].clone(), work(page)["address"].clone())
    };
    let with = |d: &str| (json!(d), json!(format!("{}&decision={d}", at("decisions"))));
    page.act("__key('n');");
    assert_eq!(picked(&page), with("D-2"));
    page.act("__key('n');");
    assert_eq!(picked(&page), with("D-1"));
    // The last stays the last, and the first the first.
    page.act("__key('n');");
    assert_eq!(picked(&page), with("D-1"));
    page.act("__key('p'); __key('p'); __key('p');");
    assert_eq!(picked(&page), with("D-3"));
    // A click, and Enter on a row with the focus.
    page.act("__fire(__decisionsRow('D-1'), 'click');");
    assert_eq!(picked(&page), with("D-1"));
    page.act("__decisionsRow('D-2').focus(); __key('Enter');");
    assert_eq!(picked(&page), with("D-2"));
    assert_eq!(decisions_state(&page)["focused"], "D-2");
    // A key with a modifier is left as it is.
    page.act("__fire(document.activeElement, 'keydown', { key: 'n', ctrlKey: true });");
    assert_eq!(picked(&page).0, "D-2");

    // In another view the keys are not this view's, and the bar does not
    // list them; the decision shown stays in the address all the same.
    page.act("__tabClick('progress'); __key('n');");
    let w = work(&page);
    assert_eq!(w["hidden"]["decisions_hint"], true);
    assert_eq!(w["address"], format!("{}&decision=D-2", at("progress")));
    page.act("__tabClick('decisions');");
    assert_eq!(picked(&page), with("D-2"));
}

/// A later document is drawn in place of the first with the decision
/// shown kept, and where the list and the decision were scrolled to.
#[test]
fn a_later_list_of_decisions_is_drawn_with_the_decision_shown_kept() {
    let page = on_decisions(&at("decisions"));
    page.act("__key('n');");
    page.act(
        "__decisionsList().scrollTop = 30; __decisionsDetail().scrollTop = 40; \
         __decisionsRow('D-1').focus();",
    );
    let later = set(
        &decisions(),
        "/line",
        json!("4 decision(s) taken, the newest first: 2 substantive, 2 mechanical"),
    );
    let later = with_first(
        &later,
        "/decisions",
        taken("D-4", "mechanical", Value::Null, 0, 40),
    );
    hand(&page, "decisions", &later);
    let s = decisions_state(&page);
    assert_eq!(s["line"], later["line"]);
    assert_eq!(s["rows"].as_array().unwrap().len(), 4);
    assert_eq!(s["picked"], "D-2");
    assert_eq!(s["list_scroll"], 30);
    assert_eq!(s["detail_scroll"], 40);
    assert_eq!(s["focused"], "D-1");

    // Another decision shown is read from its top.
    page.act("__key('p');");
    let s = decisions_state(&page);
    assert_eq!(s["picked"], "D-3");
    assert_eq!(s["detail_scroll"], 0);
}

/// The page opens on the decision its address gives, in the view it
/// gives or once that view is shown, and with none given on the newest.
#[test]
fn the_page_opens_on_the_decision_its_address_names() {
    let page = on_decisions(&format!("{}&decision=D-1", at("decisions")));
    assert_eq!(work(&page)["selected"], json!(["decisions"]));
    assert_eq!(decisions_state(&page)["picked"], "D-1");

    let page = on_decisions(&format!("{}&decision=D-2", at("progress")));
    assert_eq!(work(&page)["selected"], json!(["progress"]));
    page.act("__tabClick('decisions');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-2", at("decisions"))
    );

    // Written to open on the view, with nothing in its address.
    let (p, m) = (progress("show the work"), first_map());
    let page = open_on(&p, &m, "", View::Decisions);
    assert_eq!(work(&page)["selected"], json!(["decisions"]));
    assert_eq!(decisions_state(&page)["picked"], "D-3");
}

/// The ids of the decisions listed.
fn listed_ids(state: &Value) -> Vec<String> {
    state["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().split(' ').next().unwrap().to_owned())
        .collect()
}

/// Each filter alone and the three together list what they should and
/// count it, under a heading for each phase; with none set the list is
/// the whole document.
#[test]
fn the_filters_narrow_the_list_alone_and_together() {
    let page = on_decisions(&at("decisions"));
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), ["D-3", "D-2", "D-1"]);
    assert_eq!(s["count"], "3 of 3 listed");
    assert_eq!(
        s["headings"],
        json!(["P-2  show the work", "P-1  the first work", "no phase open"])
    );
    assert_eq!(s["filters"], json!({"kind": "", "phase": "", "by": ""}));
    // Every phase the log has, and the person and each seat that took one.
    assert_eq!(
        s["choices"],
        json!({
            "kind": ["", "mechanical", "substantive"],
            "phase": ["", "P-2", "P-1", "none"],
            "by": ["", "person", "heron"]
        })
    );

    let alone = [
        ("kind", "mechanical", vec!["D-1"], vec!["no phase open"]),
        (
            "kind",
            "substantive",
            vec!["D-3", "D-2"],
            vec!["P-2  show the work", "P-1  the first work"],
        ),
        ("phase", "P-1", vec!["D-2"], vec!["P-1  the first work"]),
        ("phase", "none", vec!["D-1"], vec!["no phase open"]),
        ("by", "heron", vec!["D-1"], vec!["no phase open"]),
        (
            "by",
            "person",
            vec!["D-3", "D-2"],
            vec!["P-2  show the work", "P-1  the first work"],
        ),
    ];
    for (name, value, ids, headings) in alone {
        page.act(&format!("__decisionsFilter('{name}', '{value}');"));
        let s = decisions_state(&page);
        assert_eq!(listed_ids(&s), ids, "{name}={value}");
        assert_eq!(s["headings"], json!(headings), "{name}={value}");
        assert_eq!(
            s["count"],
            format!("{} of 3 listed", ids.len()),
            "{name}={value}"
        );
        page.act(&format!("__decisionsFilter('{name}', '');"));
    }

    // Together: each narrows what the others leave.
    page.act(
        "__decisionsFilter('kind', 'substantive'); __decisionsFilter('phase', 'P-2'); \
         __decisionsFilter('by', 'person');",
    );
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), ["D-3"]);
    assert_eq!(s["count"], "1 of 3 listed");
    assert_eq!(
        work(&page)["address"],
        format!(
            "{}&decision=D-3&kind=substantive&phase=P-2&by=person",
            at("decisions")
        )
    );
    // Filters that leave nothing: the list says so, and nothing is shown.
    page.act("__decisionsFilter('kind', 'mechanical');");
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), Vec::<String>::new());
    assert_eq!(s["count"], "0 of 3 listed");
    assert_eq!(s["empty"], json!(["no decision taken matches the filters"]));
    assert_eq!(s["picked"], Value::Null);
    assert_eq!(s["shown"], json!([]));

    // All three set back: the whole document again.
    page.act(
        "__decisionsFilter('kind', ''); __decisionsFilter('phase', ''); \
         __decisionsFilter('by', '');",
    );
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), ["D-3", "D-2", "D-1"]);
    assert_eq!(s["empty"], json!([]));
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-3", at("decisions"))
    );
}

/// The keys move through the list as narrowed; a filter that leaves out
/// the decision shown shows the first listed; `f` takes the focus to
/// the filters, where the view's keys are left to the box.
#[test]
fn moving_between_decisions_keeps_to_the_narrowed_list() {
    let page = on_decisions(&at("decisions"));
    page.act("__decisionsFilter('by', 'person');");
    assert_eq!(decisions_state(&page)["picked"], "D-3");
    page.act("__blur(); __key('n');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    // D-1 is not listed, so D-2 is the last.
    page.act("__key('n');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    page.act("__key('p');");
    assert_eq!(decisions_state(&page)["picked"], "D-3");

    // The decision shown, D-3, is not in P-1: the first listed is shown.
    page.act("__decisionsFilter('phase', 'P-1');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-2&phase=P-1&by=person", at("decisions"))
    );

    // `f` takes the focus to the first filter; a key pressed there is the
    // box's, not the view's.
    page.act("__blur(); __decisionsFilter('phase', ''); __key('f');");
    assert_eq!(
        read(
            &page,
            "JSON.stringify(document.activeElement.getAttribute('id'))"
        ),
        "decisions-kind"
    );
    page.act("__key('n');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
}

/// The page opens on the filters its address gives, and on the
/// decision it gives among those they list; a filter on a seat that
/// took nothing keeps that seat as a choice and lists nothing.
#[test]
fn the_page_opens_on_the_filters_its_address_names() {
    let page = on_decisions(&format!(
        "{}&decision=D-2&kind=substantive&by=person",
        at("decisions")
    ));
    let s = decisions_state(&page);
    assert_eq!(
        s["filters"],
        json!({"kind": "substantive", "phase": "", "by": "person"})
    );
    assert_eq!(listed_ids(&s), ["D-3", "D-2"]);
    assert_eq!(s["picked"], "D-2");

    let page = on_decisions(&format!("{}&phase=none", at("progress")));
    page.act("__tabClick('decisions');");
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), ["D-1"]);
    assert_eq!(s["picked"], "D-1");

    let page = on_decisions(&format!("{}&by=kite", at("decisions")));
    let s = decisions_state(&page);
    assert_eq!(s["choices"]["by"], json!(["", "person", "heron", "kite"]));
    assert_eq!(s["filters"]["by"], "kite");
    assert_eq!(listed_ids(&s), Vec::<String>::new());
}

/// A later document is drawn with the filters kept, and a phase or a
/// seat it newly has is offered.
#[test]
fn a_later_document_keeps_the_filters_set() {
    let page = on_decisions(&at("decisions"));
    page.act("__decisionsFilter('kind', 'mechanical');");
    let d4 = set(
        &taken("D-4", "mechanical", Value::Null, 0, 40),
        "/phase",
        json!("P-3"),
    );
    let d4 = set(
        &d4,
        "/decision/taken_by",
        json!({"kind": "agent", "seat": "egret"}),
    );
    let later = with_first(&decisions(), "/decisions", d4);
    let later = with_first(
        &later,
        "/phases",
        json!({"id": "P-3", "goal": "more work", "state": "open", "branch": null}),
    );
    hand(&page, "decisions", &later);
    let s = decisions_state(&page);
    assert_eq!(s["filters"]["kind"], "mechanical");
    assert_eq!(listed_ids(&s), ["D-4", "D-1"]);
    assert_eq!(s["count"], "2 of 4 listed");
    assert_eq!(s["headings"], json!(["P-3  more work", "no phase open"]));
    assert_eq!(
        s["choices"]["phase"],
        json!(["", "P-3", "P-2", "P-1", "none"])
    );
    assert_eq!(s["choices"]["by"], json!(["", "person", "egret", "heron"]));
}

/// Where a row has the keyboard's focus, the focus goes with the reader
/// to the decision `n` or `p` shows, so Enter acts on it; with no row
/// focused, none is given the focus.
#[test]
fn the_focus_goes_with_the_decision_chosen() {
    let page = on_decisions(&at("decisions"));
    page.act("__decisionsRow('D-3').focus(); __key('n');");
    let s = decisions_state(&page);
    assert_eq!(
        (&s["picked"], &s["focused"]),
        (&json!("D-2"), &json!("D-2"))
    );
    page.act("__key('Enter');");
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    page.act("__key('n');");
    let s = decisions_state(&page);
    assert_eq!(
        (&s["picked"], &s["focused"]),
        (&json!("D-1"), &json!("D-1"))
    );
    page.act("__key('p');");
    let s = decisions_state(&page);
    assert_eq!(
        (&s["picked"], &s["focused"]),
        (&json!("D-2"), &json!("D-2"))
    );

    page.act("__blur(); __key('n');");
    let s = decisions_state(&page);
    assert_eq!((&s["picked"], &s["focused"]), (&json!("D-1"), &Value::Null));
}

/// The reader goes to the address `address` (Back, Forward, or editing
/// it), which a browser follows with `hashchange`.
fn go(page: &Page, address: &str) {
    page.act(&format!(
        "window.location.hash = {}; __windowEvent('hashchange');",
        Value::String(address.to_owned())
    ));
}

/// Back and Forward draw the decision and the filters the address then
/// gives, and leave the address as it is.
#[test]
fn a_changed_address_draws_the_decision_and_filters_it_names() {
    let page = on_decisions(&at("decisions"));
    page.act("__key('n'); __key('n');");
    assert_eq!(decisions_state(&page)["picked"], "D-1");

    let back = format!("{}&decision=D-2", at("decisions"));
    go(&page, &back);
    assert_eq!(decisions_state(&page)["picked"], "D-2");
    assert_eq!(work(&page)["address"], back);

    // An address that gives no decision shows the first listed.
    go(&page, &at("decisions"));
    assert_eq!(decisions_state(&page)["picked"], "D-3");

    // Filters given: set, and the decision given shown where they list
    // it, the first listed where they do not.
    let narrowed = format!(
        "{}&decision=D-3&kind=substantive&phase=P-1",
        at("decisions")
    );
    go(&page, &narrowed);
    let s = decisions_state(&page);
    assert_eq!(
        s["filters"],
        json!({"kind": "substantive", "phase": "P-1", "by": ""})
    );
    assert_eq!(listed_ids(&s), ["D-2"]);
    assert_eq!(s["picked"], "D-2");
    assert_eq!(work(&page)["address"], narrowed);

    // Back to no filters: the whole list again.
    go(&page, &back);
    let s = decisions_state(&page);
    assert_eq!(s["filters"], json!({"kind": "", "phase": "", "by": ""}));
    assert_eq!(listed_ids(&s), ["D-3", "D-2", "D-1"]);
    assert_eq!(s["picked"], "D-2");
}

/// A decision waiting to be taken, as the document carries it: raised
/// by heron at `AT` plus `minutes`, in the open phase P-2, with no case
/// and its second option recommended.
fn waiting(id: &str, about: Value, minutes: u64) -> Value {
    json!({
        "raised_at": AT + minutes * 60_000,
        "phase": "P-2",
        "decision": {
            "id": id, "class": "substantive", "by": {"kind": "agent", "seat": "heron"},
            "about": about, "question": format!("Which way for {id}?"),
            "options": ["this way", "that way"], "recommended": 1,
            "state": "open", "explained": false
        },
        "explanation": null,
        "answers": [
            format!("ris decide {id} --choose <option number> --reason \"...\""),
            format!("ris decide {id} --other \"your own answer\" --reason \"...\"")
        ]
    })
}

/// The decisions of most tests with two more waiting to be taken, the
/// oldest first: D-5, about I-8, with a case, and D-6, with none.
fn decisions_with_waiting() -> Value {
    let d5 = set(
        &waiting("D-5", json!("I-8"), 50),
        "/decision/explained",
        json!(true),
    );
    let d5 = set(
        &d5,
        "/explanation",
        json!({
            "by": {"kind": "agent", "seat": "heron"},
            "summary": "Which way the next work goes.",
            "options": [
                {"option": 0, "text": "this way", "pros": ["short"], "cons": []},
                {"option": 1, "text": "that way", "pros": ["lasts"], "cons": ["long"]}
            ],
            "why": "It lasts.",
            "facts": [],
            "no_facts": "it asks a preference"
        }),
    );
    let with = set(
        &decisions(),
        "/waiting",
        json!([d5, waiting("D-6", Value::Null, 55)]),
    );
    set(
        &with,
        "/line",
        json!(
            "2 decision(s) waiting to be taken, the oldest first; \
             3 decision(s) taken, the newest first: 2 substantive, 1 mechanical"
        ),
    )
}

/// The page opened at `address`, with decisions waiting to be taken
/// beside those taken.
fn on_waiting(address: &str) -> Page {
    let docs = Docs {
        decisions: decisions_with_waiting(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    open_all(&docs, address, View::Progress)
}

/// Whether the keyboard's focus is on the first filter.
fn on_the_filters(page: &Page) -> Value {
    read(
        page,
        "JSON.stringify(document.activeElement === __decisionsBox('kind'))",
    )
}

/// The view has two lists and a line that counts each. It opens on the
/// decisions waiting where one waits, each shown in the form a decision
/// taken is: who raised it and when, the recommendation marked, the
/// case attached and the commands that answer it.
#[test]
fn the_decisions_view_opens_on_the_waiting_list_where_a_decision_waits() {
    let doc = decisions_with_waiting();
    crate::page_schema::validate_page("decisions", &doc);
    let page = on_waiting(&at("decisions"));
    let s = decisions_state(&page);
    assert_eq!(s["line"], doc["line"]);
    assert_eq!(s["tabs"], json!(["waiting (2)", "taken (3)"]));
    assert_eq!(s["list"], json!(["waiting"]));
    // The filters narrow the decisions taken, and are shown with them.
    assert_eq!(s["filters_hidden"], true);
    assert_eq!(s["headings"], json!(["P-2  show the work"]));
    assert_eq!(
        s["rows"],
        json!([
            "D-5  substantive  I-8  Which way for D-5?",
            "D-6  substantive  Which way for D-6?"
        ])
    );
    assert_eq!(s["picked"], "D-5");
    let lines: Vec<&str> = s["shown"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.as_str())
        .collect();
    // When it was raised is shown by the reader's own clock.
    assert!(lines[2].starts_with("raised by heron, "), "{s}");
    assert_eq!(
        [&lines[..2], &lines[3..]].concat(),
        [
            "D-5  substantive  about I-8",
            "Which way for D-5?",
            "  0: this way",
            "  1: that way  (recommended)",
            "the case, explained by heron:",
            "Which way the next work goes.",
            "0: this way",
            "+ short",
            "1: that way",
            "+ lasts",
            "- long",
            "why 1: It lasts.",
            "to take it here, as the person:",
            "the keys 0 to 1 pick an option, and o an answer of your own",
            "option 0",
            "option 1",
            "your own answer",
            "to answer it, in a terminal:",
            "ris decide D-5 --choose <option number> --reason \"...\"",
            "ris decide D-5 --other \"your own answer\" --reason \"...\""
        ]
    );

    // With none waiting it opens on the decisions taken, and the address
    // can ask for either list.
    let page = on_decisions(&at("decisions"));
    let s = decisions_state(&page);
    assert_eq!(s["tabs"], json!(["waiting (0)", "taken (3)"]));
    assert_eq!(s["list"], json!(["taken"]));
    assert_eq!(s["filters_hidden"], false);
    let page = on_waiting(&format!("{}&list=taken", at("decisions")));
    assert_eq!(decisions_state(&page)["list"], json!(["taken"]));
    let page = on_waiting(&format!("{}&decision=D-2", at("decisions")));
    let s = decisions_state(&page);
    assert_eq!(
        (&s["list"], &s["picked"]),
        (&json!(["taken"]), &json!("D-2"))
    );
}

/// The control and a key move between the lists, each coming back to
/// the decision last shown in it; the keys and a click that move through
/// the decisions taken move through those waiting.
#[test]
fn the_control_and_the_keys_move_between_the_lists_and_through_each() {
    let page = on_waiting(&at("decisions"));
    let place = |page: &Page| {
        let s = decisions_state(page);
        (
            s["list"][0].clone(),
            s["picked"].clone(),
            work(page)["address"].clone(),
        )
    };
    let with = |list: &str, d: &str| {
        (
            json!(list),
            json!(d),
            json!(format!("{}&decision={d}", at("decisions"))),
        )
    };
    page.act("__key('n');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    // The last stays the last.
    page.act("__key('n');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    // `f` reaches the filters, which the waiting list does not show.
    page.act("__key('f');");
    assert_eq!(on_the_filters(&page), false);

    // The key to the other list, and through it.
    page.act("__key('l');");
    assert_eq!(place(&page), with("taken", "D-3"));
    assert_eq!(decisions_state(&page)["filters_hidden"], false);
    page.act("__key('n');");
    assert_eq!(place(&page), with("taken", "D-2"));
    page.act("__key('f');");
    assert_eq!(on_the_filters(&page), true);
    page.act("__blur();");

    // Back, by the key and by the control, to where each list was left.
    page.act("__key('l');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    page.act("__fire(__decisionsTab('taken'), 'click');");
    assert_eq!(place(&page), with("taken", "D-2"));
    page.act("__fire(__decisionsTab('waiting'), 'click');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    // The control of the list shown changes nothing.
    page.act("__fire(__decisionsTab('waiting'), 'click');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    // A click, and Enter on a row with the focus.
    page.act("__fire(__decisionsRow('D-5'), 'click');");
    assert_eq!(place(&page), with("waiting", "D-5"));
    page.act("__decisionsRow('D-6').focus(); __key('Enter');");
    assert_eq!(place(&page), with("waiting", "D-6"));
    page.act("__key('p');");
    assert_eq!(place(&page), with("waiting", "D-5"));

    // In another view the key is not this view's.
    page.act("__tabClick('progress'); __key('l'); __tabClick('decisions');");
    assert_eq!(place(&page).0, "waiting");

    // Back and Forward show the list that holds the decision the address
    // gives, or the list it gives.
    go(&page, &format!("{}&decision=D-1", at("decisions")));
    assert_eq!(place(&page), with("taken", "D-1"));
    go(&page, &format!("{}&decision=D-6", at("decisions")));
    assert_eq!(place(&page), with("waiting", "D-6"));
    go(&page, &format!("{}&list=taken", at("decisions")));
    let s = decisions_state(&page);
    assert_eq!(
        (&s["list"], &s["picked"]),
        (&json!(["taken"]), &json!("D-3"))
    );
}

/// A list with no decision in it says so, and the address then gives
/// the list, there being no decision to say which is shown.
#[test]
fn a_list_with_no_decision_says_so_and_is_kept_in_the_address() {
    let page = on_decisions(&at("decisions"));
    page.act("__key('n'); __key('l');");
    let s = decisions_state(&page);
    assert_eq!(s["list"], json!(["waiting"]));
    assert_eq!(s["empty"], json!(["no decision is waiting to be taken"]));
    assert_eq!(s["rows"], json!([]));
    assert_eq!(s["shown"], json!([]));
    assert_eq!(s["picked"], Value::Null);
    assert_eq!(
        work(&page)["address"],
        format!("{}&list=waiting", at("decisions"))
    );

    page.act("__key('l');");
    let s = decisions_state(&page);
    assert_eq!(
        (&s["list"], &s["picked"]),
        (&json!(["taken"]), &json!("D-2"))
    );
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-2", at("decisions"))
    );
}

/// A later document is drawn with the list and the decision shown kept,
/// and where they were scrolled to; a decision taken since is then among
/// those taken, and the list it left stays the one shown.
#[test]
fn a_later_document_is_drawn_with_the_list_and_the_decision_shown_kept() {
    let page = on_waiting(&at("decisions"));
    page.act("__key('n');");
    page.act("__decisionsList().scrollTop = 30; __decisionsDetail().scrollTop = 40;");
    let first = decisions_with_waiting();
    let more = set(
        &first,
        "/waiting",
        json!([
            first["waiting"][0],
            first["waiting"][1],
            waiting("D-7", Value::Null, 58)
        ]),
    );
    hand(&page, "decisions", &more);
    let s = decisions_state(&page);
    assert_eq!(s["tabs"], json!(["waiting (3)", "taken (3)"]));
    assert_eq!(s["list"], json!(["waiting"]));
    assert_eq!(s["picked"], "D-6");
    assert_eq!(s["list_scroll"], 30);
    assert_eq!(s["detail_scroll"], 40);

    // D-6 is taken: it leaves the waiting list, which stays shown, on
    // its first decision, and is the newest of those taken.
    let taken_since = with_first(
        &set(&first, "/waiting", json!([first["waiting"][0]])),
        "/decisions",
        taken("D-6", "substantive", Value::Null, 0, 60),
    );
    hand(&page, "decisions", &taken_since);
    let s = decisions_state(&page);
    assert_eq!(s["tabs"], json!(["waiting (1)", "taken (4)"]));
    assert_eq!(s["list"], json!(["waiting"]));
    assert_eq!(
        s["rows"],
        json!(["D-5  substantive  I-8  Which way for D-5?"])
    );
    assert_eq!(s["picked"], "D-5");
    page.act("__key('l');");
    let s = decisions_state(&page);
    assert_eq!(listed_ids(&s), ["D-6", "D-3", "D-2", "D-1"]);
    assert_eq!(s["picked"], "D-6");

    // A decision raised while the decisions taken are read does not take
    // the reader from them.
    hand(&page, "decisions", &more);
    let s = decisions_state(&page);
    assert_eq!(s["tabs"], json!(["waiting (3)", "taken (3)"]));
    assert_eq!(
        (&s["list"], &s["picked"]),
        (&json!(["taken"]), &json!("D-3"))
    );
}

/// Where a later document no longer has the decision shown in the list
/// shown, the page shows another of that list, and the address goes
/// with it: to the decision then shown, and to the list alone once the
/// list is empty. A page opened at that address, on that document, is
/// where the reader was, and not on the decision that left.
#[test]
fn a_later_document_without_the_decision_shown_moves_the_address_with_it() {
    let page = on_waiting(&at("decisions"));
    page.act("__key('n');");
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-6", at("decisions"))
    );
    let first = decisions_with_waiting();
    let one_taken = with_first(
        &set(&first, "/waiting", json!([first["waiting"][0]])),
        "/decisions",
        taken("D-6", "substantive", Value::Null, 0, 60),
    );
    hand(&page, "decisions", &one_taken);
    assert_eq!(decisions_state(&page)["picked"], "D-5");
    let moved = format!("{}&decision=D-5", at("decisions"));
    assert_eq!(work(&page)["address"], moved);
    let docs = Docs {
        decisions: one_taken.clone(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let again = decisions_state(&open_all(&docs, &moved, View::Progress));
    assert_eq!(
        (&again["list"], &again["picked"]),
        (&json!(["waiting"]), &json!("D-5"))
    );

    let both_taken = with_first(
        &set(&one_taken, "/waiting", json!([])),
        "/decisions",
        taken("D-5", "substantive", json!("I-8"), 0, 61),
    );
    hand(&page, "decisions", &both_taken);
    let s = decisions_state(&page);
    assert_eq!(
        (&s["list"], &s["picked"]),
        (&json!(["waiting"]), &Value::Null)
    );
    assert_eq!(
        work(&page)["address"],
        format!("{}&list=waiting", at("decisions"))
    );
}

/// What the view shows of acting: the window's answer, and the controls
/// of the decision shown.
fn acting(page: &Page) -> Value {
    read(page, "__decisionsActing()")
}

/// What the view has asked the window to do, in order, each as the
/// text the page's script would send.
fn asked(page: &Page) -> Vec<String> {
    let all = read(
        page,
        "JSON.stringify(__acts.map(function (a) { return JSON.stringify(a.asked); }))",
    );
    all.as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

/// The window answers the view's request `n` with `answer`.
fn answer(page: &Page, n: usize, answer: &Value) {
    page.act(&format!("__acts[{n}].done({answer});"));
}

/// A press of the control `name` of the decision shown.
fn press(page: &Page, name: &str) {
    page.act(&format!("__fire(__decisionsControl('{name}'), 'click');"));
}

/// A decision is taken in the window by picking an option and then
/// saying to take it: nothing is asked of the window before the second
/// press, the first shows the option in full, and it can be left. What
/// is asked is an act the window's process takes (`crate::act::asked`),
/// and it says the decision and the option and not who acts.
#[test]
fn a_decision_is_taken_by_an_option_picked_and_then_confirmed() {
    let page = on_waiting(&at("decisions"));
    let s = acting(&page);
    assert_eq!(s["controls"], json!(UNPICKED));
    assert_eq!(s["disabled"], json!([]));
    assert_eq!(s["acted"], "");
    let lines = shown(&decisions_state(&page));
    assert!(
        lines.contains(&"the keys 0 to 1 pick an option, and o an answer of your own".to_owned()),
        "{lines:?}"
    );

    // Picking an option asks nothing: it shows the option, with the
    // focus on the field for the reason.
    press(&page, "option-1");
    assert_eq!(asked(&page), [""; 0]);
    let s = acting(&page);
    assert_eq!(s["controls"], json!(PICKED));
    assert_eq!(s["focused"], "reason");
    let lines = shown(&decisions_state(&page));
    assert!(
        lines.contains(&"take D-5 as option 1: that way".to_owned()),
        "{lines:?}"
    );

    // Left, it is as it was, and nothing was asked.
    press(&page, "cancel");
    assert_eq!(acting(&page)["controls"], json!(UNPICKED));
    assert_eq!(asked(&page), [""; 0]);

    // Picked and confirmed, the window is asked once, for that decision
    // as that option, with no reason given.
    press(&page, "option-0");
    press(&page, "confirm");
    let sent = asked(&page);
    assert_eq!(
        sent,
        [r#"{"act":"decide","decision":"D-5","option":0,"reason":""}"#]
    );
    assert_eq!(
        crate::act::asked(&sent[0]),
        Ok(crate::act::Asked::Decide {
            decision: ris_core::ids::DecisionId(5),
            option: 0,
            reason: String::new()
        })
    );
}

/// The controls of a decision of two options with nothing picked.
const UNPICKED: [&str; 3] = ["option-0", "option-1", "own"];
/// The controls of a decision with an option picked.
const PICKED: [&str; 3] = ["reason", "confirm", "cancel"];
/// The controls of a decision with an answer of the reader's own picked.
const OWN_PICKED: [&str; 4] = ["other", "reason", "confirm", "cancel"];

/// The keys pick and take: a digit picks that option, the reason typed
/// is given with it, and Enter in the reason takes the decision. Once the
/// window says it was taken, the view moves to the next decision
/// waiting, with the focus on its row, and what `ris decide` said stays
/// shown. A digit the decision has no option for picks nothing.
#[test]
fn a_digit_picks_an_option_and_enter_in_the_reason_takes_it() {
    let page = on_waiting(&at("decisions"));
    page.act("__key('2');");
    assert_eq!(acting(&page)["controls"], json!(UNPICKED));
    page.act("__key('1');");
    let s = acting(&page);
    assert_eq!(s["controls"], json!(PICKED));
    assert_eq!(s["focused"], "reason");
    // A key typed in the reason is the reason's, not the view's.
    page.act("__key('n');");
    assert_eq!(decisions_state(&page)["picked"], "D-5");
    page.act("__decisionsType('reason', 'it lasts');");
    page.act("__key('Enter');");
    let sent = asked(&page);
    assert_eq!(
        sent,
        [r#"{"act":"decide","decision":"D-5","option":1,"reason":"it lasts"}"#]
    );
    assert_eq!(
        crate::act::asked(&sent[0]),
        Ok(crate::act::Asked::Decide {
            decision: ris_core::ids::DecisionId(5),
            option: 1,
            reason: "it lasts".to_owned()
        })
    );
    // No key picks while the window is asked.
    page.act("__blur(); __key('0');");
    assert_eq!(acting(&page)["disabled"], json!(PICKED));

    let said = "D-5 taken: option 1\n  ready again: I-8";
    answer(&page, 0, &json!({"ok": true, "said": said}));
    let s = decisions_state(&page);
    assert_eq!(
        (&s["picked"], &s["focused"]),
        (&json!("D-6"), &json!("D-6"))
    );
    assert_eq!(
        work(&page)["address"],
        format!("{}&decision=D-6", at("decisions"))
    );
    let a = acting(&page);
    assert_eq!(
        (&a["acted"], &a["controls"]),
        (&json!(said), &json!(UNPICKED))
    );
    // The next decision is picked by its keys as the first was.
    page.act("__key('0');");
    assert_eq!(acting(&page)["controls"], json!(PICKED));
}

/// `o` picks an answer of the reader's own: Enter in it goes on to the
/// reason, and Enter there takes the decision by it. What is typed is
/// kept across a later document, and Escape leaves the pick with what
/// was typed.
#[test]
fn o_gives_an_answer_of_the_reader_s_own_with_a_reason() {
    let page = on_waiting(&at("decisions"));
    page.act("__key('o');");
    let s = acting(&page);
    assert_eq!(s["controls"], json!(OWN_PICKED));
    assert_eq!(s["focused"], "other");
    page.act("__decisionsType('other', 'neither way');");
    page.act("__key('Escape');");
    assert_eq!(acting(&page)["controls"], json!(UNPICKED));
    page.act("__key('o');");
    let read_typed = |name: &str| {
        read(
            &page,
            &format!("JSON.stringify(__decisionsControl('{name}').value)"),
        )
    };
    assert_eq!(read_typed("other"), "");

    page.act("__decisionsType('other', 'neither way');");
    page.act("__key('Enter');");
    assert_eq!(acting(&page)["focused"], "reason");
    page.act("__decisionsType('reason', 'both cost');");
    let first = decisions_with_waiting();
    hand(&page, "decisions", &set(&first, "/built_at", json!(AT + 1)));
    assert_eq!(acting(&page)["focused"], "reason");
    assert_eq!(
        (read_typed("other"), read_typed("reason")),
        (json!("neither way"), json!("both cost"))
    );
    page.act("__key('Enter');");
    let sent = asked(&page);
    assert_eq!(
        crate::act::asked(&sent[0]),
        Ok(crate::act::Asked::DecideOther {
            decision: ris_core::ids::DecisionId(5),
            other: "neither way".to_owned(),
            reason: "both cost".to_owned()
        })
    );
}

/// The last decision waiting, once taken, leaves the view on it until
/// the document that follows takes it off the list, which then says
/// none waits.
#[test]
fn the_last_decision_taken_leaves_the_list_saying_none_waits() {
    let first = decisions_with_waiting();
    let one = set(&first, "/waiting", json!([first["waiting"][1]]));
    let docs = Docs {
        decisions: one.clone(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let page = open_all(&docs, &at("decisions"), View::Progress);
    page.act("__key('0');");
    page.act("__key('Enter');");
    answer(
        &page,
        0,
        &json!({"ok": true, "said": "D-6 taken: option 0"}),
    );
    assert_eq!(decisions_state(&page)["picked"], "D-6");
    hand(
        &page,
        "decisions",
        &with_first(
            &set(&one, "/waiting", json!([])),
            "/decisions",
            taken("D-6", "substantive", Value::Null, 0, 60),
        ),
    );
    let s = decisions_state(&page);
    assert_eq!(s["picked"], Value::Null);
    assert_eq!(s["empty"], json!(["no decision is waiting to be taken"]));
}

/// While the window has not answered, no control can be pressed, so a
/// decision is not asked for twice; its answer is shown as the command
/// would say it, the view moves to the next decision waiting, and the
/// decision taken leaves the list when the document that follows says
/// it was taken.
#[test]
fn the_window_s_answer_is_shown_and_nothing_is_asked_while_it_is_awaited() {
    let page = on_waiting(&at("decisions"));
    press(&page, "option-0");
    press(&page, "confirm");
    let s = acting(&page);
    assert_eq!(s["acted"], "asked the window; waiting for its answer");
    assert_eq!(s["refused"], false);
    assert_eq!(s["controls"], json!(PICKED));
    assert_eq!(s["disabled"], json!(PICKED));
    // A press of one that cannot be pressed asks nothing.
    press(&page, "confirm");
    assert_eq!(acting(&page)["controls"], json!(PICKED));
    assert_eq!(asked(&page).len(), 1);

    answer(
        &page,
        0,
        &json!({"ok": true, "said": "D-5 taken: option 0\n  ready again: I-8"}),
    );
    let s = acting(&page);
    assert_eq!(s["acted"], "D-5 taken: option 0\n  ready again: I-8");
    assert_eq!(s["refused"], false);
    assert_eq!(s["disabled"], json!([]));
    // The page takes the decision off no list itself: the view moves on,
    // and D-5 is listed until the next document.
    let s = decisions_state(&page);
    assert_eq!(s["picked"], "D-6");
    assert_eq!(s["tabs"], json!(["waiting (2)", "taken (3)"]));
    let first = decisions_with_waiting();
    hand(
        &page,
        "decisions",
        &set(&first, "/waiting", json!([first["waiting"][1]])),
    );
    let s = decisions_state(&page);
    assert_eq!(s["tabs"], json!(["waiting (1)", "taken (3)"]));
    assert_eq!(s["picked"], "D-6");
    assert_eq!(
        acting(&page)["acted"],
        "D-5 taken: option 0\n  ready again: I-8"
    );
}

/// A refusal is shown as one, in the command's words; the decision
/// stays shown and to be taken, with the pick and what was typed kept to
/// be changed and asked again.
#[test]
fn a_refusal_is_shown_as_the_command_words_it() {
    let page = on_waiting(&at("decisions"));
    press(&page, "option-1");
    page.act("__decisionsType('reason', 'it lasts');");
    press(&page, "confirm");
    let refusal = "refused: D-5 is not open";
    answer(&page, 0, &json!({"ok": false, "said": refusal}));
    let s = acting(&page);
    assert_eq!(s["acted"], refusal);
    assert_eq!(s["refused"], true);
    assert_eq!(s["controls"], json!(PICKED));
    assert_eq!(s["disabled"], json!([]));
    assert_eq!(decisions_state(&page)["picked"], "D-5");
    // Asking again clears what was said of the last, and asks the same.
    press(&page, "confirm");
    assert_eq!(acting(&page)["refused"], false);
    let sent = asked(&page);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
}

/// An option picked is the pick of the decision it was picked for: on
/// another decision the options are offered again, and a later document
/// drawn while one is picked keeps the pick and the focus.
#[test]
fn a_pick_is_kept_across_a_later_document_and_not_across_decisions() {
    let page = on_waiting(&at("decisions"));
    press(&page, "option-1");
    let first = decisions_with_waiting();
    hand(
        &page,
        "decisions",
        &set(
            &first,
            "/waiting",
            json!([
                first["waiting"][0],
                first["waiting"][1],
                waiting("D-7", Value::Null, 58)
            ]),
        ),
    );
    let s = acting(&page);
    assert_eq!(s["controls"], json!(PICKED));
    assert_eq!(s["focused"], "reason");
    page.act("__fire(__decisionsRow('D-6'), 'click');");
    assert_eq!(acting(&page)["controls"], json!(UNPICKED));
    page.act("__fire(__decisionsRow('D-5'), 'click');");
    assert_eq!(acting(&page)["controls"], json!(UNPICKED));
    assert_eq!(asked(&page), [""; 0]);
}

/// The view says who the window acts as, as the page was written, and
/// where nothing acts for the page it offers no control: the commands
/// are how the decision is answered. A decision taken is offered none.
#[test]
fn the_view_says_who_it_acts_as_and_offers_no_control_where_nothing_acts() {
    let docs = Docs {
        decisions: decisions_with_waiting(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let html = docs.page(View::Decisions);
    assert_eq!(
        html.matches(
            "<script id=\"work-acts-as\" type=\"application/json\">{\"kind\":\"person\"}</script>"
        )
        .count(),
        1
    );
    let page = open_as(&docs, &at("decisions"), View::Decisions, None);
    assert_eq!(acting(&page)["controls"], json!([]));
    let lines = shown(&decisions_state(&page));
    assert!(
        lines.contains(&"to answer it, in a terminal:".to_owned()),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.starts_with("to take it here")),
        "{lines:?}"
    );

    let page = on_waiting(&format!("{}&list=taken", at("decisions")));
    assert_eq!(acting(&page)["controls"], json!([]));
}

/// Every script element of the page that is run carries the nonce the
/// page was written for, which is what the window's policy lets run:
/// the library, the two scripts that ask the window, the two the views
/// share, the records' pane, the six views' and the shell's. The
/// elements that hold data carry none and are not run, and no text of a
/// document is where a nonce is written.
#[test]
fn each_script_that_is_run_carries_the_nonce_and_no_document_does() {
    let marked = "/*NONCE*/ <script nonce=\"/*NONCE*/\">";
    let html = Docs {
        backlog: backlog(marked),
        ..Docs::of(&progress(marked), &first_map())
    }
    .page(View::Progress);
    assert_eq!(html.matches(run_tag().as_str()).count(), 13);
    assert_eq!(html.matches("<script").count(), 13 + 8);
    assert_eq!(
        html.matches("<script id=").count(),
        8,
        "each of the others holds data"
    );
    assert_eq!(html.matches("type=\"application/json\">").count(), 8);
    assert_eq!(html.matches(NONCE).count(), 13);
    assert!(html.contains(crate::act::SCRIPT));
}

fn metrics_state(page: &Page) -> Value {
    read(page, "__metricsState()")
}

/// The rows of the item table as the view draws them, the heads first,
/// each a row of its cells' text.
fn item_rows(state: &Value) -> Vec<Vec<String>> {
    serde_json::from_value(state["items"].clone()).unwrap()
}

/// The text of the sums' line that starts with `label`.
fn sum_line(state: &Value, label: &str) -> String {
    let lines: Vec<String> = serde_json::from_value(state["sums"].clone()).unwrap();
    lines
        .into_iter()
        .find(|l| l.starts_with(&format!("{label}: ")))
        .unwrap_or_else(|| panic!("no line {label}"))
}

/// The Metrics view opens on the phase the document opens on, the open
/// one, and draws its sums and a row for each of its items, each number
/// with its unit and what is not known shown so, with why.
#[test]
fn the_metrics_view_draws_the_phase_it_opens_on() {
    let page = open(&progress("show the work"), &first_map(), &at("metrics"));
    let w = work(&page);
    assert_eq!(w["selected"], json!(["metrics"]));
    assert_eq!(w["hidden"]["metrics"], false);
    assert_eq!(w["hidden"]["metrics_hint"], false);
    assert_eq!(w["hidden"]["decisions_hint"], true);
    let s = metrics_state(&page);
    assert_eq!(
        s["line"],
        "what the work cost and how it went, by phase and by item: 2 phase(s), the newest first"
    );
    assert_eq!(listed_ids(&s), ["P-2", "P-1"]);
    assert_eq!(s["picked"], "P-2");
    assert!(
        s["heading"].as_str().unwrap().starts_with("P-2  open"),
        "{s}"
    );
    // The sums open with the lines `ris metrics P-2` opens with: what
    // the phase cost, the phase before beside it.
    let lines: Vec<String> = serde_json::from_value(s["sums"].clone()).unwrap();
    assert_eq!(lines[0], "what P-2 cost, with P-1 beside it:");
    assert_eq!(
        lines[1],
        "spend: not known (no run of the phase reported a spend), over 0 run(s); P-1: not known \
         (no run of the phase reported a spend), over 0 run(s)"
    );
    assert_eq!(
        lines[9],
        "cost of the tokens by kind: not known (no run of the phase reported its tokens of every \
         kind), over 0 run(s); P-1: not known (no run of the phase reported its tokens of every \
         kind), over 0 run(s)"
    );
    assert_eq!(lines[11], "tokens and spend");
    // The sums, as `ris metrics P-2 --json` gives them.
    assert_eq!(sum_line(&s, "runs"), "runs: 0");
    assert_eq!(sum_line(&s, "failed checks"), "failed checks: 0");
    assert_eq!(
        sum_line(&s, "to merge"),
        "to merge: not known (no item of the phase has merged)"
    );
    // What each time's sum covers, under it: the first is to done's.
    assert_eq!(sum_line(&s, "items summed"), "items summed: 0");
    assert_eq!(sum_line(&s, "left out"), "left out: not finished 1");
    assert_eq!(
        sum_line(&s, "turns, largest"),
        "turns, largest: not known (phase has no runs)"
    );
    // A row for its one item, under the table's heads.
    let rows = item_rows(&s);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0][0], "item");
    assert_eq!(rows[1][0], "I-3");
    assert_eq!(rows[1][5], "not known (item has not merged)");
    // What is not known is marked as such.
    let unknown: Vec<String> = serde_json::from_value(s["unknown"].clone()).unwrap();
    assert!(
        unknown.contains(&"not known (item has not merged)".to_owned()),
        "{unknown:?}"
    );
}

/// Above the phases, the Metrics view draws how each phase grew against
/// how it merged, from the growth each phase's entry carries: the heads,
/// the open phase's row first and marked, then each closed one, a rate
/// to one decimal place and one not known said so, with why. With no
/// phase, it says so.
#[test]
fn the_metrics_view_draws_how_each_phase_grew() {
    let l = super::super::growth::tests::closed_and_open();
    let docs = Docs {
        metrics: serde_json::to_value(super::super::metrics::view(&l, AT)).unwrap(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let page = open_all(&docs, &at("metrics"), View::Progress);
    let row = |cells: [&str; 8], open: bool| json!({"cells": cells, "open": open});
    assert_eq!(
        metrics_state(&page)["growth"],
        json!({
            "rows": [
                row(["phase", "opened with", "added to it", "merged", "still in the work",
                     "merged for each opened with", "reworks for each merged",
                     "longest rework chain"], false),
                row(["P-2 (open)", "0", "0", "0", "0",
                     "not known (the phase opened with no items)",
                     "not known (no item of the phase has merged)", "0"], true),
                row(["P-1", "2", "5", "2", "5", "1.0", "1.5", "3"], false)
            ],
            "said": []
        })
    );

    let none = json!({
        "line": "no phase has opened, so there is nothing to measure yet",
        "opens_on": null, "phases": [],
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    });
    hand(&page, crate::metrics_view::ASKS, &none);
    assert_eq!(
        metrics_state(&page)["growth"],
        json!({"rows": [], "said": ["no phase has opened"]})
    );
}

/// Every phase is listed, and choosing one shows it and keeps it in the
/// page's address, apart from the Decisions view's phase filter; a time
/// is written with its unit, and the cell keeps the number as the
/// document has it.
#[test]
fn choosing_a_phase_shows_its_sums_and_its_items() {
    let page = open(&progress("show the work"), &first_map(), &at("metrics"));
    page.act("__fire(__metricsRow('P-1'), 'click');");
    let s = metrics_state(&page);
    assert_eq!(s["picked"], "P-1");
    assert_eq!(
        work(&page)["address"],
        format!("{}&metrics_phase=P-1", at("metrics"))
    );
    assert!(s["heading"].as_str().unwrap().starts_with("P-1  closed"));
    let rows = item_rows(&s);
    let ids: Vec<&str> = rows[1..].iter().map(|r| r[0].as_str()).collect();
    assert_eq!(ids, ["I-1", "I-2"]);
    // I-1 was done 300 ms after it was added, and merged 500 ms after.
    assert_eq!(rows[1][4], "300 ms");
    assert_eq!(rows[1][5], "500 ms");
    assert_eq!(rows[1][1], "finch");
    assert_eq!(rows[1][7], "not known (no push recorded for item's phase)");
    assert_eq!(rows[1][9], "commit form 1");
    assert_eq!(rows[1][12], "I-3");
    let titles: Vec<(String, String)> = serde_json::from_value(s["titles"].clone()).unwrap();
    assert!(
        titles.contains(&("500 ms".to_owned(), "500".to_owned())),
        "{titles:?}"
    );
    assert_eq!(sum_line(&s, "failed checks"), "failed checks: 2");
    assert_eq!(sum_line(&s, "refused merges"), "refused merges: 2");
    assert_eq!(sum_line(&s, "within the phase"), "within the phase: 1");
    assert_eq!(sum_line(&s, "after it"), "after it: 1");

    // Opened at an address that gives a phase, the view shows it; the
    // Decisions view's filter of the same address is left to it.
    let address = format!("{}&phase=P-2&metrics_phase=P-1", at("metrics"));
    let page = open(&progress("show the work"), &first_map(), &address);
    assert_eq!(metrics_state(&page)["picked"], "P-1");
    assert_eq!(decisions_state(&page)["filters"]["phase"], "P-2");
}

/// `n` and `p` move between the phases, as they move between the
/// decisions in the Decisions view, and only while the view is shown.
#[test]
fn n_and_p_move_between_the_phases() {
    let page = open(&progress("show the work"), &first_map(), &at("metrics"));
    page.act("__key('n');");
    assert_eq!(metrics_state(&page)["picked"], "P-1");
    // The last phase listed has none after it.
    page.act("__key('n');");
    assert_eq!(metrics_state(&page)["picked"], "P-1");
    page.act("__key('p');");
    assert_eq!(metrics_state(&page)["picked"], "P-2");
    // The focus on a row goes along with the phase shown.
    page.act("__metricsRow('P-2').focus(); __key('n');");
    let s = metrics_state(&page);
    assert_eq!(s["picked"], "P-1");
    assert_eq!(s["focused"], "P-1");

    // Another view shown: the keys are not the Metrics view's.
    page.act("__tabClick('progress'); __key('p');");
    assert_eq!(metrics_state(&page)["picked"], "P-1");
}

/// A later document is drawn with the phase shown kept; one that no
/// longer has that phase shows the phase it opens on. A look that failed
/// is said, and a document with no phase says so and shows none.
#[test]
fn a_later_metrics_document_keeps_the_phase_shown() {
    let page = open(&progress("show the work"), &first_map(), &at("metrics"));
    page.act("__key('n');");
    let later = set(
        &metrics(),
        "/look_error",
        json!("the log could not be read"),
    );
    hand(&page, crate::metrics_view::ASKS, &later);
    let s = metrics_state(&page);
    assert_eq!(s["picked"], "P-1");
    assert_eq!(s["failed"], true);
    assert!(
        s["built"]
            .as_str()
            .unwrap()
            .contains("the latest look at the work failed: the log could not be read")
    );

    let fewer = without_item(&metrics(), "/phases", 1);
    hand(&page, crate::metrics_view::ASKS, &fewer);
    assert_eq!(metrics_state(&page)["picked"], "P-2");

    let none = json!({
        "line": "no phase has opened, so there is nothing to measure yet",
        "opens_on": null, "phases": [],
        "built_at": AT, "stale_after_seconds": 60, "look_error": null
    });
    hand(&page, crate::metrics_view::ASKS, &none);
    let s = metrics_state(&page);
    assert_eq!(s["line"], none["line"]);
    assert_eq!(s["rows"], json!([]));
    assert_eq!(s["picked"], Value::Null);
    assert_eq!(s["heading"], Value::Null);
}

/// Each unit is written as D-255 has it: a time of a second or more in
/// hours, minutes and seconds, a spend to the cent or, under a cent, to
/// two significant digits in digits however small, the document's
/// number kept in the title; a
/// seat whose tokens are not known spans its row; and a count is the
/// document's, not one the page makes.
#[test]
fn the_metrics_view_writes_each_unit_and_counts_nothing() {
    let tokens = |spend: u64| {
        json!({"input": 10, "output": 2, "cache_read": 0, "cache_write": 0,
               "reasoning_output": {"unknown": "one or more runs did not report reasoning output"},
               "spend_nano_usd": spend})
    };
    let doc = set(&metrics(), "/phases/1/items/0/to_done_ms", json!(3_723_000));
    let doc = set(&doc, "/phases/1/items/0/run_count", json!(7));
    let doc = set(
        &doc,
        "/phases/1/metrics/by_model",
        json!([
            {"model": "one", "tokens": tokens(1_234_567_890)},
            {"model": "two", "tokens": tokens(1_200_000)},
            {"model": "three", "tokens": tokens(120)},
            {"model": "four", "tokens": tokens(1)}
        ]),
    );
    let doc = set(
        &doc,
        "/phases/1/metrics/by_seat",
        json!({"finch": {"unknown": "run has no usage report"}}),
    );
    let docs = Docs {
        metrics: doc,
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let address = format!("{}&metrics_phase=P-1", at("metrics"));
    let page = open_all(&docs, &address, View::Progress);
    let s = metrics_state(&page);
    let rows = item_rows(&s);
    assert_eq!(rows[1][0], "I-1");
    assert_eq!(rows[1][4], "1h 2m 3s");
    // The runs cell is the document's count, though I-1 lists no run.
    assert_eq!(rows[1][2], "7");
    let titles: Vec<(String, String)> = serde_json::from_value(s["titles"].clone()).unwrap();
    for (text, title) in [
        ("1h 2m 3s", "3723000"),
        ("$1.23", "1234567890"),
        ("$0.0012", "1200000"),
        // Below a millionth of a dollar, still in digits.
        ("$0.00000012", "120"),
        ("$0.000000001", "1"),
    ] {
        assert!(
            titles.contains(&(text.to_owned(), title.to_owned())),
            "{text}: {titles:?}"
        );
    }
    assert_eq!(
        s["spans"],
        json!([["not known (run has no usage report)", "6"]])
    );
    // The phase's items are listed by id, not counted.
    assert_eq!(
        sum_line(&s, "tagged for the phase"),
        "tagged for the phase: I-1 I-2"
    );
}

/// The Metrics view draws where the items' time went: each step's
/// median, total and what it leaves out, each check's time, and how full
/// the line of merges was, with what is not known said so.
#[test]
fn the_metrics_view_draws_where_the_items_time_went() {
    let address = format!("{}&metrics_phase=P-1", at("metrics"));
    let page = open(&progress("show the work"), &first_map(), &address);
    let s = metrics_state(&page);
    assert_eq!(sum_line(&s, "hand-overs"), "hand-overs: 0");
    // I-1 was claimed 100 ms after its adding; I-2 never was.
    assert_eq!(
        sum_line(&s, "added to claimed, median"),
        "added to claimed, median: 100 ms"
    );
    assert_eq!(
        sum_line(&s, "added to claimed, left out"),
        "added to claimed, left out: not claimed 1"
    );
    assert_eq!(
        sum_line(&s, "the turn, total"),
        "the turn, total: not known (no merge of the phase's items has had its turn)"
    );
    assert_eq!(
        sum_line(&s, "time of each check"),
        "time of each check: not known (the log records no check_started for the checks \
         that ran on the phase's items)"
    );
    // From the opening at 100 ms to the merge at 700 ms, with no turn.
    assert_eq!(sum_line(&s, "building window"), "building window: 600 ms");
    assert_eq!(
        sum_line(&s, "share of the window a turn ran in"),
        "share of the window a turn ran in: 0%"
    );

    // A check's time, where the document has one, is a row of its own.
    let doc = set(
        &metrics(),
        "/phases/1/metrics/where_time_went/checks",
        json!([{"check": "test", "stage": "merge", "runs": 2, "median_ms": 8_600.0}]),
    );
    let docs = Docs {
        metrics: doc,
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let s = metrics_state(&open_all(&docs, &address, View::Progress));
    let titles: Vec<(String, String)> = serde_json::from_value(s["titles"].clone()).unwrap();
    assert!(
        titles.contains(&("8s".to_owned(), "8600".to_owned())),
        "{titles:?}"
    );
}

/// The Metrics view draws what the phase did at each number of writing
/// seats running and each seat's running time and time tied up waiting
/// to merge, with its share of the phase, as the document
/// gives them: a time in hours, minutes and seconds, a rate as so many
/// an hour or as not known with why, and a share as a percentage. A
/// phase with no time recorded says so.
#[test]
fn the_metrics_view_draws_the_figures_by_seats_running() {
    let doc = set(
        &metrics(),
        "/phases/1/metrics/by_seats_running",
        json!([
            {"seats": 0, "ms": 0, "merged": 1,
             "merged_per_hour": {"unknown": "no time was spent at this number of seats"}},
            {"seats": 2, "ms": 7_200_000, "merged": 3, "merged_per_hour": 1.5}
        ]),
    );
    let doc = set(
        &doc,
        "/phases/1/metrics/waiting_to_merge",
        json!({"finch": {"running_ms": 7_200_000, "waiting_ms": 0, "share": 0.0,
                          "tied_up_ms": 3_600_000, "tied_up_share": 0.25}}),
    );
    let docs = Docs {
        metrics: doc,
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let address = format!("{}&metrics_phase=P-1", at("metrics"));
    let page = open_all(&docs, &address, View::Progress);
    let lines: Vec<String> = serde_json::from_value(metrics_state(&page)["sums"].clone()).unwrap();
    let from = |head: &str, cells: usize| {
        let start = lines
            .iter()
            .position(|l| l == head)
            .unwrap_or_else(|| panic!("no cell {head}: {lines:?}"));
        lines[start..start + cells].to_vec()
    };
    assert_eq!(
        from("seats running", 12),
        [
            "seats running",
            "time",
            "merged",
            "merged an hour",
            "0",
            "0 ms",
            "1",
            "not known (no time was spent at this number of seats)",
            "2",
            "2h 0m 0s",
            "3",
            "1.5 an hour",
        ]
    );
    assert_eq!(
        from("seat", 8),
        [
            "seat",
            "running",
            "handed over, not merged",
            "share of the phase",
            "finch",
            "2h 0m 0s",
            "1h 0m 0s",
            "25%",
        ]
    );

    // P-2 of the same document, whose log gives its events no hours.
    let empty = set(
        &docs.metrics,
        "/phases/0/metrics/by_seats_running",
        json!([]),
    );
    let docs = Docs {
        metrics: empty,
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let page = open_all(&docs, &at("metrics"), View::Progress);
    let lines: Vec<String> = serde_json::from_value(metrics_state(&page)["sums"].clone()).unwrap();
    assert!(
        lines.contains(&"no time recorded for the phase".to_owned()),
        "{lines:?}"
    );
}

/// The page written to open on the Metrics view, as `ris ui --view
/// metrics` writes it, opens on it where its address gives no view.
#[test]
fn the_page_written_for_the_metrics_view_opens_on_it() {
    let page = open_on(
        &progress("show the work"),
        &first_map(),
        "",
        View::parse("metrics").unwrap(),
    );
    let w = work(&page);
    assert_eq!(w["selected"], json!(["metrics"]));
    assert_eq!(w["address"], at("metrics"));
}

/// What a reader of the Leap view sees.
fn leap_state(page: &Page) -> Value {
    read(page, "__leapState()")
}

/// The page's address when it shows the Leap view on the place `n`.
fn at_place(n: u64) -> String {
    format!("{}&leap_place={n}", at("leap"))
}

/// The Leap view shows the first place of its document's leap: the
/// lines the document gives for it, written as they are, the command
/// that answers it, and its code, numbered from its first line and
/// coloured where the document says.
#[test]
fn the_leap_view_draws_the_place_its_document_gives() {
    let page = open(&progress("show the work"), &first_map(), &at("leap"));
    let w = work(&page);
    assert_eq!(w["selected"], json!(["leap"]));
    assert_eq!(w["hidden"]["leap"], false);
    assert_eq!(w["hidden"]["leap_hint"], false);
    assert_eq!(w["hidden"]["decisions_hint"], true);
    let doc = leap();
    let s = leap_state(&page);
    assert_eq!(s["line"], doc["line"]);
    assert_eq!(s["steps_hidden"], false);
    assert_eq!(s["count"], "place 1 of 2");
    assert_eq!((&s["previous"], &s["next"]), (&json!(false), &json!(true)));
    assert_eq!(s["heading"], doc["shown"][0]["heading"]);
    assert_eq!(s["orientation"], doc["shown"][0]["orientation"]);
    assert_eq!(
        s["answer"],
        json!([doc["shown"][0]["answer"], doc["shown"][0]["nothing_wrong"]])
    );
    assert_eq!(s["said"], json!([]));
    assert_eq!(
        s["rows"],
        json!([["3", "fn one() {"], ["4", "    1"], ["5", "}"]])
    );
    assert_eq!(
        s["coloured"],
        json!([["keyword", "fn"], ["function", "one"]])
    );
}

/// `n` and `p`, and the view's two controls, step through the places of
/// the leap and stop at either end; the place shown is kept in the
/// page's address, and Back and Forward show the place it then gives.
/// With another view shown the keys are not this one's.
#[test]
fn the_keys_and_the_controls_step_through_the_places_of_a_leap() {
    let page = open(&progress("show the work"), &first_map(), &at("leap"));
    let doc = leap();
    let heading = |page: &Page| leap_state(page)["heading"].clone();
    page.act("__key('n');");
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][1]["heading"]);
    assert_eq!(
        s["answer"],
        json!([doc["shown"][1]["answer"], doc["shown"][1]["nothing_wrong"]])
    );
    assert_eq!(s["rows"], json!([["9", "fn two() {}"]]));
    assert_eq!(s["coloured"], json!([]));
    assert_eq!(s["count"], "place 2 of 2");
    assert_eq!((&s["previous"], &s["next"]), (&json!(true), &json!(false)));
    assert_eq!(work(&page)["address"], at_place(2));
    // The last place has none after it, and the first none before.
    page.act("__key('n');");
    assert_eq!(heading(&page), doc["shown"][1]["heading"]);
    page.act("__key('p'); __key('p');");
    assert_eq!(heading(&page), doc["shown"][0]["heading"]);
    assert_eq!(work(&page)["address"], at_place(1));

    // The controls step as the keys do.
    page.act("__fire(document.getElementById('leap-next'), 'click');");
    assert_eq!(heading(&page), doc["shown"][1]["heading"]);
    page.act("__fire(document.getElementById('leap-previous'), 'click');");
    assert_eq!(heading(&page), doc["shown"][0]["heading"]);

    // Back and Forward: the place the address gives is drawn.
    go(&page, &at_place(2));
    assert_eq!(heading(&page), doc["shown"][1]["heading"]);

    // Another view shown: the keys are not the Leap view's.
    page.act("__tabClick('progress'); __key('p');");
    assert_eq!(heading(&page), doc["shown"][1]["heading"]);
}

/// The page opens on the place its address gives.
#[test]
fn the_page_opens_on_the_place_of_the_leap_its_address_names() {
    let page = open(&progress("show the work"), &first_map(), &at_place(2));
    assert_eq!(leap_state(&page)["heading"], leap()["shown"][1]["heading"]);
    assert_eq!(work(&page)["address"], at_place(2));
}

/// A later document of the same leap keeps the place shown and where
/// its code was read to, and says a look that failed; a later leap is
/// shown from its first place, and the address goes with it; a document
/// with no leap says so and shows no place.
#[test]
fn a_later_leap_is_shown_from_its_first_place() {
    let page = open(&progress("show the work"), &first_map(), &at("leap"));
    let doc = leap();
    page.act("__key('n'); document.getElementById('leap-code').scrollTop = 40;");
    let failed = set(&doc, "/look_error", json!("the log could not be read"));
    hand(&page, crate::leap_view::ASKS, &failed);
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][1]["heading"]);
    assert_eq!(s["code_scroll"], 40);
    assert_eq!(s["failed"], true);
    assert!(
        s["built"]
            .as_str()
            .unwrap()
            .contains("the latest look at the work failed: the log could not be read")
    );

    let later = set(&doc, "/leap/draw", json!(9));
    hand(&page, crate::leap_view::ASKS, &later);
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][0]["heading"]);
    assert_eq!(s["code_scroll"], 0);
    assert_eq!(work(&page)["address"], at_place(1));

    hand(&page, crate::leap_view::ASKS, &no_leap());
    let s = leap_state(&page);
    assert_eq!(s["line"], no_leap()["line"]);
    assert_eq!(s["steps_hidden"], true);
    assert_eq!(s["heading"], Value::Null);
    assert_eq!(s["rows"], json!([]));
    assert_eq!(s["answer"], json!([]));
    assert_eq!(s["answering"], false);
}

/// A press of the key `key` in the field `id`, where the reader is
/// typing.
fn key_in(page: &Page, id: &str, key: &str) {
    page.act(&format!(
        "__fire(document.getElementById('{id}'), 'keydown', {{ key: '{key}' }});"
    ));
}

/// The reader types `text` in the field `id`.
fn typed(page: &Page, id: &str, text: &str) {
    page.act(&format!(
        "document.getElementById('{id}').value = {};",
        Value::String(text.to_owned())
    ));
}

/// Where the window acts, the place shown is answered in the view: `k`
/// asks the window to record that nothing is wrong there, and a line
/// typed, which `w` goes to, is sent by Enter as what is wrong. Each is
/// an act the window's process takes (`crate::act::asked`), for the
/// leap and the place shown. While the window has not answered nothing
/// more is asked; once it has, the view shows the next place, and says
/// what the window said of the place answered, which is where what a
/// spot check found there is first shown.
#[test]
fn a_place_is_answered_by_a_key_or_by_a_line_and_the_view_moves_to_the_next() {
    let page = open(&progress("show the work"), &first_map(), &at("leap"));
    let doc = leap();
    let s = leap_state(&page);
    assert_eq!(s["answering"], true);
    assert_eq!(s["answering_as"], "to answer here, as the person:");
    assert_eq!((&s["wrong"], &s["about"]), (&json!(""), &json!("")));
    assert_eq!((&s["acted"], &s["disabled"]), (&json!(""), &json!([])));

    page.act("__key('k');");
    let sent = asked(&page);
    assert_eq!(sent, [r#"{"act":"leap_nothing_wrong","draw":7,"place":1}"#]);
    assert_eq!(
        crate::act::asked(&sent[0]),
        Ok(crate::act::Asked::LeapNothingWrong { draw: 7, place: 1 })
    );
    let s = leap_state(&page);
    assert_eq!(s["acted"], "asked the window; waiting for its answer");
    assert_eq!(s["disabled"], json!(["leap-nothing-wrong", "leap-record"]));
    assert_eq!(s["heading"], doc["shown"][0]["heading"]);
    // Asked again while that is awaited, by the key or by its control:
    // nothing more is asked.
    page.act("__key('k'); __fire(document.getElementById('leap-nothing-wrong'), 'click');");
    assert_eq!(asked(&page).len(), 1);

    let said = "recorded that nothing is wrong at place 1 of leap 7\n\
                spot check 12 by wren found nothing here";
    answer(&page, 0, &json!({"ok": true, "said": said}));
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][1]["heading"]);
    assert_eq!(work(&page)["address"], at_place(2));
    assert_eq!(s["acted"], format!("at place 1: {said}"));
    assert_eq!((&s["refused"], &s["disabled"]), (&json!(false), &json!([])));

    // `w` goes to the line; a letter typed there is the line's, and
    // Enter sends the line, trimmed, with no item where none is typed.
    page.act("__key('w');");
    assert_eq!(leap_state(&page)["focused"], "leap-wrong");
    page.act("__key('k'); __key('n');");
    assert_eq!(asked(&page).len(), 1);
    assert_eq!(leap_state(&page)["heading"], doc["shown"][1]["heading"]);
    typed(&page, "leap-wrong", "  it reads badly ");
    key_in(&page, "leap-wrong", "Enter");
    let sent = asked(&page);
    assert_eq!(
        sent[1],
        r#"{"act":"leap_answer","about":null,"wrong":"it reads badly","draw":7,"place":2}"#
    );
    assert_eq!(
        crate::act::asked(&sent[1]),
        Ok(crate::act::Asked::LeapAnswer {
            draw: 7,
            place: 2,
            about: None,
            wrong: "it reads badly".to_owned()
        })
    );
    // The last place has none after it: the view stays, and the line
    // sent is typed no longer.
    let said = "added I-9 to backlog\nno spot check has drawn this place";
    answer(&page, 1, &json!({"ok": true, "said": said}));
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][1]["heading"]);
    assert_eq!(s["acted"], format!("at place 2: {said}"));
    assert_eq!(s["wrong"], "");

    // Escape leaves the line for the code.
    key_in(&page, "leap-wrong", "Escape");
    assert_eq!(leap_state(&page)["focused"], "leap-code");
}

/// With no line typed nothing is asked, by Enter or by the control, and
/// the line takes the focus. Where the phase changed the place and the
/// item that last changed it is the phase's, that item is what the
/// answer bears on unless the reader writes another. What is typed is
/// kept across a later document of the same leap, and a refusal is
/// shown as one, in the command's words, with the view where it was
/// and the line still typed.
#[test]
fn a_line_is_sent_with_the_item_it_bears_on_and_a_refusal_leaves_it_typed() {
    let changed = json!({"commit": "c0", "item": "I-4", "goal": "read it", "phase": "P-2"});
    let doc = set(
        &set(&leap(), "/leap/places/0/changed", json!(true)),
        "/leap/places/0/last_changed",
        changed,
    );
    let docs = Docs {
        leap: doc.clone(),
        ..Docs::of(&progress("show the work"), &first_map())
    };
    let page = open_all(&docs, &at("leap"), View::Leap);
    assert_eq!(leap_state(&page)["about"], "I-4");

    key_in(&page, "leap-about", "Enter");
    page.act("__blur(); __fire(document.getElementById('leap-record'), 'click');");
    assert_eq!(asked(&page), [""; 0]);
    assert_eq!(leap_state(&page)["focused"], "leap-wrong");

    typed(&page, "leap-wrong", "it reads badly");
    hand(&page, crate::leap_view::ASKS, &doc);
    let s = leap_state(&page);
    assert_eq!(
        (&s["wrong"], &s["about"]),
        (&json!("it reads badly"), &json!("I-4"))
    );
    page.act("__fire(document.getElementById('leap-record'), 'click');");
    let sent = asked(&page);
    assert_eq!(
        sent,
        [r#"{"act":"leap_answer","about":"I-4","wrong":"it reads badly","draw":7,"place":1}"#]
    );
    assert_eq!(
        crate::act::asked(&sent[0]),
        Ok(crate::act::Asked::LeapAnswer {
            draw: 7,
            place: 1,
            about: Some(ris_core::ids::ItemId(4)),
            wrong: "it reads badly".to_owned()
        })
    );
    let refusal = "refused: I-4 is not in the open phase";
    answer(&page, 0, &json!({"ok": false, "said": refusal}));
    let s = leap_state(&page);
    assert_eq!(s["acted"], format!("at place 1: {refusal}"));
    assert_eq!(s["refused"], true);
    assert_eq!(s["heading"], doc["shown"][0]["heading"]);
    assert_eq!(s["wrong"], "it reads badly");

    // The item written over is the one sent; a place the phase did not
    // change starts with none.
    typed(&page, "leap-about", " I-6 ");
    key_in(&page, "leap-about", "Enter");
    assert!(asked(&page)[1].contains(r#""about":"I-6""#));
    answer(
        &page,
        1,
        &json!({"ok": true, "said": "added I-9 to P-2, about I-6"}),
    );
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][1]["heading"]);
    assert_eq!((&s["wrong"], &s["about"]), (&json!(""), &json!("")));
}

/// A reader who has moved to another place before the window answers
/// stays there. What was answered at a place is drawn there from the
/// document that follows, in the document's words. Where nothing acts
/// for the page it offers no control and takes no key for one: the
/// commands are how a place is answered.
#[test]
fn the_view_follows_the_reader_and_the_document_and_asks_nothing_where_nothing_acts() {
    let page = open(&progress("show the work"), &first_map(), &at_place(2));
    let doc = leap();
    page.act("__key('k'); __key('p');");
    assert_eq!(asked(&page).len(), 1);
    answer(&page, 0, &json!({"ok": true, "said": "recorded"}));
    let s = leap_state(&page);
    assert_eq!(s["heading"], doc["shown"][0]["heading"]);
    assert_eq!(s["acted"], "at place 2: recorded");
    assert_eq!(s["said"], json!([]));

    let lines = json!([
        "you said nothing is wrong here",
        "no spot check has drawn this place"
    ]);
    hand(
        &page,
        crate::leap_view::ASKS,
        &set(&doc, "/shown/1/answered", lines.clone()),
    );
    assert_eq!(leap_state(&page)["said"], json!([]));
    page.act("__key('n');");
    assert_eq!(leap_state(&page)["said"], lines);

    let docs = Docs::of(&progress("show the work"), &first_map());
    let page = open_as(&docs, &at("leap"), View::Leap, None);
    let s = leap_state(&page);
    assert_eq!(s["answering"], false);
    assert_eq!(
        s["answer"],
        json!([doc["shown"][0]["answer"], doc["shown"][0]["nothing_wrong"]])
    );
    page.act("__key('k'); __key('w');");
    let s = leap_state(&page);
    assert_eq!((&s["acted"], &s["focused"]), (&json!(""), &Value::Null));
}

/// The evidence of the failed run of a check in [`records`], and what it
/// holds.
const EVIDENCE: &[u8] = b"error: it failed\n";

/// The records of a log with one of each kind of id: the phase P-1, its
/// item I-1, a decision about I-1, an action that blocks it, a message
/// about it, and the evidence of a failed run of its check, as the
/// window holds them for the person, read at the time `AT`.
fn held_records() -> crate::records::Held {
    use crate::written::{add, agent, claim, loaded, open, raise, raise_action, send};
    use ris_core::command::{Command, Tag};
    use ris_core::ids::{CheckId, EvidenceId, Hash};
    let l = loaded([
        open("show the work"),
        add("The work.", Tag::Open),
        claim(1, "finch"),
        Command::CheckRan {
            item: ItemId(1),
            check: CheckId("build".into()),
            passed: false,
            evidence: EvidenceId(Hash::ZERO),
        },
        raise(
            agent("finch"),
            Some(1),
            ris_core::primitives::DecisionClass::Mechanical,
            "Which way?",
            &["this", "that"],
        ),
        raise_action("grant access", "the seat can read it", &[1], &[]),
        send(agent("finch"), "wren", Some(1), "over to you"),
    ]);
    let evidence = vec![(EvidenceId(Hash::ZERO), EVIDENCE.to_vec())];
    crate::records::held(std::sync::Arc::new(l), evidence, Actor::Person, AT)
}

/// What the page follows of [`held_records`].
fn records() -> Value {
    serde_json::to_value(held_records()).unwrap()
}

/// What the window answers when the page asks for the record `asked`
/// refers to in [`held_records`].
fn record_answer(asked: &str) -> Value {
    serde_json::to_value(crate::records::answer(&held_records(), asked)).unwrap()
}

/// The web view's stand-in for the page's requests for a record: it
/// notes each address asked for, and answers one under
/// `crate::records::ONE` from `__recordAnswers`, by the word asked for,
/// as the window would; a word it holds no answer for has no record. A
/// request elsewhere fails.
fn record_stand_in() -> String {
    format!(
        "var __recordAsks = [], __recordAnswers = {{}};\n\
         function fetch(url, options) {{\n\
           __recordAsks.push(url);\n\
           var under = {under:?};\n\
           if (url.indexOf(under) !== 0) {{ return Promise.reject(new Error('not asked here')); }}\n\
           var word = url.slice(under.length);\n\
           var a = __recordAnswers[word];\n\
           var text = a === undefined ? JSON.stringify({{ asked: word, record: null }}) : a;\n\
           return Promise.resolve({{ ok: true, text: function () {{ return Promise.resolve(text); }} }});\n\
         }}\n",
        under = format!("{}/", crate::records::ONE)
    )
}

/// The window holds, for each of `asked`, the answer [`record_answer`]
/// gives.
fn answering(page: &Page, asked: &[&str]) {
    for word in asked {
        page.act(&format!(
            "__recordAnswers[{word:?}] = {};",
            Value::String(record_answer(word).to_string())
        ));
    }
}

/// The whole id of the evidence in [`records`].
fn evidence_id() -> String {
    ris_core::ids::EvidenceId(ris_core::ids::Hash::ZERO).to_string()
}

/// The page with the records of [`records`], and views that write their
/// ids: the progress of P-1 with the decision D-1 about I-1 and a failed
/// run of a check on I-1, whose evidence it writes the start of; and the
/// backlog, one of whose goals writes M-1 and A-1. The window answers
/// for each of them, and for the start of the evidence id the progress
/// writes, from [`held_records`]; for any other word, with no record.
fn open_naming() -> Page {
    let named = set(&progress("show the work"), "/phase/id", json!("P-1"));
    let named = set(
        &named,
        "/decisions",
        json!([{"id": "D-1", "class": "mechanical", "by": "finch", "about": "I-1",
                "question": "Which way?", "options": ["this", "that"], "recommended": 0,
                "state": "open", "explained": false}]),
    );
    let named = set(
        &named,
        "/failed_checks",
        json!([{"item": "I-1", "check": "build", "evidence": evidence_id(), "at": AT,
                "passed_since": false}]),
    );
    let docs = Docs {
        backlog: backlog("Later, after M-1 and A-1."),
        ..Docs::of(&named, &first_map())
    };
    let page = open_all(&docs, "", View::Progress);
    answering(
        &page,
        &["P-1", "I-1", "D-1", "M-1", "A-1", &evidence_start()],
    );
    page
}

/// The start of the evidence id the progress of [`open_naming`] writes:
/// its kind and eight digits.
fn evidence_start() -> String {
    evidence_id().chars().take(10).collect()
}

/// The elements the Progress view is drawn in: its title and its page.
const PROGRESS_DRAWN: &[&str] = &["title", "page"];

/// The element the Backlog view draws its items in.
const BACKLOG_DRAWN: &[&str] = &["backlog"];

/// The reader puts the pointer on `word` where the elements `ids` write
/// it, and `kind` is fired there. Panics where they write it nowhere.
fn point(page: &Page, ids: &[&str], word: &str, kind: &str) {
    let found = page
        .eval(&format!(
            "String(__pointWord({}, {word:?}, {kind:?}))",
            json!(ids)
        ))
        .unwrap();
    assert_eq!(found, "true", "{ids:?} write {word}");
}

fn record(page: &Page) -> Value {
    read(page, "__record()")
}

/// The addresses the page has asked the window for records at.
fn record_asks(page: &Page) -> Value {
    read(page, "JSON.stringify(__recordAsks)")
}

/// Each kind of id, where a view writes it, opens the record it refers to
/// beside the view, as `ris show` prints it for the person: the page asks
/// the window for the word clicked, under `crate::records::ONE`, and
/// shows what the window answers, which is what `ris show --json`
/// carries (`render/tests/records.rs`). The start of an evidence id, as
/// the progress writes it, opens the evidence it is the start of, by its
/// whole id.
#[test]
fn a_click_on_an_id_on_any_view_opens_its_record_beside_it() {
    let page = open_naming();
    assert_eq!(record(&page)["hidden"], true);
    assert_eq!(record_asks(&page), json!([]), "nothing is asked unclicked");
    let start = evidence_start();
    let progress_writes = [
        ("P-1", "P-1".to_owned()),
        ("I-1", "I-1".to_owned()),
        ("D-1", "D-1".to_owned()),
        (start.as_str(), evidence_id()),
    ];
    for (word, id) in &progress_writes {
        point(&page, PROGRESS_DRAWN, word, "click");
        let r = record(&page);
        assert_eq!(r["hidden"], false, "{word}");
        assert_eq!(r["id"], json!(id), "{word}");
        assert_eq!(r["text"], record_answer(word)["record"]["text"], "{word}");
        assert!(r["built"].as_str().unwrap().starts_with("built "), "{r}");
    }
    assert_eq!(record(&page)["text"], "error: it failed");
    let under = crate::records::ONE;
    assert_eq!(
        record_asks(&page),
        json!(progress_writes.map(|(word, _)| format!("{under}/{word}"))),
        "one request for each click, at the word clicked"
    );
    page.act("__tabClick('backlog');");
    for id in ["M-1", "A-1"] {
        point(&page, BACKLOG_DRAWN, id, "click");
        let r = record(&page);
        assert_eq!(r["id"], id);
        assert_eq!(r["text"], record_answer(id)["record"]["text"]);
    }
    let text = record(&page)["text"].as_str().unwrap().to_owned();
    assert!(text.starts_with("A-1"), "{text}");
}

/// The pointer passing over an id opens nothing; a word with the form
/// of an id that refers to no record opens nothing, and leaves a record
/// open as it was.
#[test]
fn only_a_click_on_an_id_with_a_record_opens_one() {
    let page = open_naming();
    point(&page, PROGRESS_DRAWN, "D-1", "mousemove");
    point(&page, PROGRESS_DRAWN, "D-1", "mouseover");
    assert_eq!(record(&page)["hidden"], true);
    page.act("__tabClick('backlog');");
    point(&page, BACKLOG_DRAWN, "I-5", "click");
    assert_eq!(record(&page)["hidden"], true);
    point(&page, BACKLOG_DRAWN, "M-1", "click");
    point(&page, BACKLOG_DRAWN, "I-6", "click");
    let r = record(&page);
    assert_eq!(r["hidden"], false);
    assert_eq!(r["id"], "M-1");
}

/// The pointer over an id shows the hand, which a click there would
/// open, and over other text of the same line it shows the hand no
/// longer; neither move asks the window for a record.
#[test]
fn the_pointer_over_an_id_shows_the_hand_and_asks_for_nothing() {
    let page = open_naming();
    let hover = |ids: &[&str], word: &str, other: &str| {
        read(
            &page,
            &format!(
                "JSON.stringify(__hover({}, {word:?}, {other:?}))",
                json!(ids)
            ),
        )
    };
    let seen = hover(PROGRESS_DRAWN, "I-1", "about");
    assert_eq!(seen["on_word"], "pointer", "{seen}");
    assert_eq!(seen["on_other"], "", "{seen}");
    page.act("__tabClick('backlog');");
    let seen = hover(BACKLOG_DRAWN, "M-1", "after");
    assert_eq!(seen["on_word"], "pointer", "{seen}");
    assert_eq!(seen["on_other"], "", "{seen}");
    assert_eq!(record_asks(&page), json!([]), "a pointer move asks nothing");
    assert_eq!(record(&page)["hidden"], true);
}

/// An element given the hand keeps it no longer once the pointer leaves
/// it for another element, so the hand is not left on it, nor on what
/// is inside it, where a click opens nothing.
#[test]
fn an_element_the_pointer_leaves_keeps_no_hand() {
    let page = open_naming();
    page.act("__tabClick('backlog');");
    let seen = read(
        &page,
        &format!(
            "JSON.stringify(__leave({}, \"M-1\", \"I-6\"))",
            json!(BACKLOG_DRAWN)
        ),
    );
    assert_eq!(seen["on_word"], "pointer", "{seen}");
    assert_eq!(seen["after_leaving"], "", "{seen}");
}

/// Escape and the pane's button close it, and a click on another id
/// shows that record in its place. Escape with the pane closed is left
/// to what listens below it.
#[test]
fn the_record_closes_by_a_key_or_its_button_and_another_id_swaps_it() {
    let page = open_naming();
    point(&page, PROGRESS_DRAWN, "D-1", "click");
    point(&page, PROGRESS_DRAWN, "P-1", "click");
    assert_eq!(record(&page)["id"], "P-1");
    page.act("__key('Escape');");
    assert_eq!(record(&page)["hidden"], true);

    point(&page, PROGRESS_DRAWN, "D-1", "click");
    page.act("__fire(document.getElementById('record-close'), 'click');");
    assert_eq!(record(&page)["hidden"], true);

    // With the pane closed, Escape reaches what listens below it.
    page.act(
        "var __escaped = false; \
         window.addEventListener('keydown', function (e) { \
           if (e.key === 'Escape') { __escaped = true; } });",
    );
    page.act("__key('Escape');");
    assert_eq!(page.eval("String(__escaped)").unwrap(), "true");
    // With it open, Escape closes it and goes no further.
    point(&page, PROGRESS_DRAWN, "D-1", "click");
    page.act("__escaped = false; __key('Escape');");
    assert_eq!(page.eval("String(__escaped)").unwrap(), "false");
    assert_eq!(record(&page)["hidden"], true);
}

/// A click on an id in a row that opens shows the id's record and
/// leaves the row as it was, open or closed; a click on the row away
/// from its id still opens it, and closes it again.
#[test]
fn a_click_on_an_id_in_a_row_that_opens_leaves_the_row_as_it_was() {
    let page = open_naming();
    let in_row = |word: Option<&str>| -> String {
        let key = read(
            &page,
            &format!("JSON.stringify(__clickInRow('page', {}))", json!(word)),
        );
        key.as_str()
            .expect("the page has a row that opens and it writes the id")
            .to_owned()
    };
    let open = |key: &str| {
        read(
            &page,
            &format!("JSON.stringify(__rowOpen('page', {key:?}))"),
        )
    };
    let key = in_row(Some("I-1"));
    assert_eq!(record(&page)["id"], "I-1");
    assert_eq!(
        open(&key),
        json!(false),
        "the click on its id leaves the row closed"
    );
    page.act("__key('Escape');");

    assert_eq!(in_row(None), key);
    assert_eq!(open(&key), json!(true), "a click on the row opens it");
    assert_eq!(record(&page)["hidden"], true, "and opens no record");
    assert_eq!(in_row(Some("I-1")), key);
    assert_eq!(record(&page)["id"], "I-1");
    assert_eq!(
        open(&key),
        json!(true),
        "the click on its id leaves the row open"
    );
    assert_eq!(in_row(None), key);
    assert_eq!(open(&key), json!(false));
}

/// When the window has read the records again, the page asks again for
/// the record the open pane shows and shows what the window holds now,
/// and a record it no longer holds is said to be gone. With the pane
/// closed, nothing is asked.
#[test]
fn the_open_record_is_asked_for_again_when_the_records_are_read_again() {
    let page = open_naming();
    point(&page, PROGRESS_DRAWN, "D-1", "click");
    let taken = set(&record_answer("D-1"), "/record/text", json!("D-1 taken"));
    page.act(&format!(
        "__recordAnswers['D-1'] = {};",
        Value::String(taken.to_string())
    ));
    let later = set(&records(), "/built_at", json!(AT + 1000));
    hand(&page, crate::records::ASKS, &later);
    assert_eq!(record(&page)["text"], "D-1 taken");
    page.act("delete __recordAnswers['D-1'];");
    hand(&page, crate::records::ASKS, &later);
    assert_eq!(record(&page)["id"], "D-1");
    assert_eq!(record(&page)["text"], "the log holds no record D-1");
    let asked = record_asks(&page).as_array().unwrap().len();
    assert_eq!(asked, 3, "the click and one for each reading");
    page.act("__key('Escape');");
    hand(&page, crate::records::ASKS, &later);
    assert_eq!(record_asks(&page).as_array().unwrap().len(), asked);
}

/// An answer the window gives for another word than the one asked, or
/// that is not its answer, opens nothing.
#[test]
fn an_answer_for_another_word_opens_nothing() {
    let page = open_naming();
    page.act(&format!(
        "__recordAnswers['P-1'] = {}; __recordAnswers['I-1'] = 'not the window';",
        Value::String(record_answer("D-1").to_string())
    ));
    point(&page, PROGRESS_DRAWN, "P-1", "click");
    point(&page, PROGRESS_DRAWN, "I-1", "click");
    assert_eq!(record(&page)["hidden"], true);
}
