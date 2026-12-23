//! The map page's script, run: the page `page` writes is taken apart
//! into its markup, its document and its script, and the script runs in
//! a JavaScript engine against the stand-in for the browser
//! (`crate::page_stand_in`) with the map's own helpers (`map_page.js`),
//! so an error in it at run time fails a test. d3 is a stub there: the
//! graph's drawing is not run, the list, the view switch and the diff
//! pane are.

use itertools::Itertools;

use super::*;
use crate::page_stand_in::{Page, with};

fn tree(files: &[(&str, &str)]) -> Tree {
    files
        .iter()
        .map(|(p, t)| ((*p).to_owned(), (*t).to_owned()))
        .collect()
}

/// The map page's helpers for the stand-in, and d3's stub.
const HELPERS: &str = include_str!("map_page.js");

/// The id of the element that holds the map's document.
const DATA: &str = "map-data";

/// The page's markup, document and script.
fn parts(html: &str) -> (&str, &str, &str) {
    crate::page_stand_in::parts(html, DATA)
}

/// The map page with `script` run in place of its own.
fn run(html: &str, script: &str) -> Result<Page, String> {
    Page::run(html, DATA, HELPERS, script)
}

/// A phase's map: a judged-high file that sorts last by name, a file
/// that touches the network, a large and a small change, an unchanged
/// file, and the small change's diff. The file that touches the network
/// does so on a line the phase added inside a function, so the document
/// holds a marked line in a function and that function's calls.
fn document_with_changes() -> serde_json::Value {
    serde_json::to_value(map_with_changes(true)).unwrap()
}

/// The same phase read at file level only: no marked line, no changed
/// function and no call graph, as for a language not read inside.
fn document_at_file_level() -> serde_json::Value {
    serde_json::to_value(map_with_changes(false)).unwrap()
}

fn map_with_changes(inside: bool) -> crate::schema::Map {
    let tree = tree(&[
        ("src/a.rs", "pub fn a() {}\n"),
        ("src/big.rs", "pub fn big() {}\n"),
        (
            "src/net.rs",
            "pub fn send() {\n    std::net::TcpStream::connect(\"x\").unwrap();\n}\n",
        ),
        ("src/same.rs", "pub fn same() {}\n"),
        ("src/z.rs", "pub fn z() {}\n"),
    ]);
    let paths: Vec<String> = tree.keys().cloned().collect();
    let diff: BTreeMap<String, (&'static str, u64, u64)> = [
        ("src/a.rs".to_owned(), ("modified", 2, 1)),
        ("src/big.rs".to_owned(), ("added", 300, 0)),
        ("src/net.rs".to_owned(), ("modified", 3, 0)),
        ("src/z.rs".to_owned(), ("modified", 1, 1)),
    ]
    .into();
    let judged: BTreeMap<String, Judged> = [(
        "src/z.rs".to_owned(),
        Judged {
            level: RiskLevel::High,
            why: "changes the format".to_owned(),
            seat: "wren".to_owned(),
        },
    )]
    .into();
    let range = Range {
        phase: None,
        base: Some("base".to_owned()),
        tip: "tip".to_owned(),
        tip_ref: "HEAD".to_owned(),
    };
    let config = crate::config::MapConfig::default();
    let map = with_diff(
        document(&range, &paths, &tree, &diff, &config, &judged),
        "src/a.rs",
        "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n\
         @@ -1,2 +1,3 @@\n keep\n-old\n+new\n+more\n",
    );
    if inside {
        let map = with_diff(
            map,
            "src/net.rs",
            "diff --git a/src/net.rs b/src/net.rs\n--- a/src/net.rs\n+++ b/src/net.rs\n\
             @@ -0,0 +1,3 @@\n+pub fn send() {\n\
             +    std::net::TcpStream::connect(\"x\").unwrap();\n+}\n",
        );
        return annotate(map, &tree, &config);
    }
    map
}

/// `map` with `diff` as the diff of the file at `path`, in place of any
/// it held for that file.
fn with_diff(map: crate::schema::Map, path: &str, diff: &str) -> crate::schema::Map {
    crate::schema::Map {
        diffs: map
            .diffs
            .into_iter()
            .chain([(path.to_owned(), diff.to_owned())])
            .collect(),
        ..map
    }
}

fn the_page() -> (serde_json::Value, String) {
    let doc = document_with_changes();
    let html = page(&doc);
    (doc, html)
}

/// The marked lines of `doc` that sit in a function, as (path, line).
fn marks_in_functions(doc: &serde_json::Value) -> Vec<(String, u64)> {
    doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|n| {
            n["marks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| m["function"].is_string())
                .map(move |m| {
                    (
                        n["path"].as_str().unwrap().to_owned(),
                        m["line"].as_u64().unwrap(),
                    )
                })
        })
        .collect()
}

/// The page's script as it stood when it failed on a real phase: the
/// function that finds a marked line's function assigned after the list
/// that calls it is built.
fn with_the_lookup_after_the_list(script: &str) -> String {
    let open = "  var functionAt = function (path, name, line) {";
    let at = script.find(open).expect("the lookup's definition");
    let close = "\n  };\n";
    let end = at + script[at..].find(close).expect("the lookup's end") + close.len();
    let lookup = &script[at..end];
    let rest = format!("{}{}", &script[..at], &script[end..]);
    let after = "  var callsView = document.getElementById(\"calls\");\n";
    assert!(rest.contains(after), "the line the list ends before");
    rest.replacen(after, &format!("{after}{lookup}"), 1)
}

fn ranked(doc: &serde_json::Value) -> Vec<String> {
    doc["ranked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_owned())
        .collect()
}

fn row_paths(state: &serde_json::Value) -> Vec<String> {
    state["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_list_s_rows_follow_the_document_s_ranked_order() {
    let (doc, html) = the_page();
    let ranked = ranked(&doc);
    let by_name: Vec<String> = ranked.iter().cloned().sorted().collect();
    assert_ne!(
        ranked, by_name,
        "the fixture's order is not the paths' order"
    );
    assert_eq!(ranked[0], "src/z.rs", "the judged-high file leads");
    assert!(!ranked.contains(&"src/same.rs".to_owned()));
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let state = page.state();
    assert_eq!(
        row_paths(&state),
        ranked,
        "one row per ranked file, in order"
    );
}

#[test]
fn the_page_opens_on_the_list_and_the_view_switch_shows_each_view() {
    let html = page(&document_at_file_level());
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let views = |s: &serde_json::Value| {
        let p = &s["pressed"];
        (
            s["body"].as_str().unwrap().to_owned(),
            p["list"].as_str().unwrap().to_owned(),
            p["graph"].as_str().unwrap().to_owned(),
            p["calls"].as_str().unwrap().to_owned(),
        )
    };
    let shown = |body: &str| {
        (
            body.split(' ').any(|c| c == "listing"),
            body.split(' ').any(|c| c == "calling"),
        )
    };

    let s = page.state();
    let (body, list, graph, calls) = views(&s);
    assert_eq!(shown(&body), (true, false), "{body}");
    assert_eq!(
        (list.as_str(), graph.as_str(), calls.as_str()),
        ("true", "false", "false")
    );

    page.act("__click('view-graph')");
    let (body, list, graph, calls) = views(&page.state());
    assert_eq!(shown(&body), (false, false), "{body}");
    assert_eq!(
        (list.as_str(), graph.as_str(), calls.as_str()),
        ("false", "true", "false")
    );

    // This document has no call graph: the calls view shows and says
    // what to do instead.
    page.act("__click('view-calls')");
    let s = page.state();
    let (body, list, graph, calls) = views(&s);
    assert_eq!(shown(&body), (false, true), "{body}");
    assert_eq!(
        (list.as_str(), graph.as_str(), calls.as_str()),
        ("false", "false", "true")
    );
    assert!(
        s["calls_note"]
            .as_str()
            .unwrap()
            .starts_with("No changed function"),
        "{s}"
    );

    page.act("__click('view-list')");
    let (body, list, graph, calls) = views(&page.state());
    assert_eq!(shown(&body), (true, false), "{body}");
    assert_eq!(
        (list.as_str(), graph.as_str(), calls.as_str()),
        ("true", "false", "false")
    );
}

#[test]
fn a_row_opens_its_file_s_diff_in_the_pane_and_escape_closes_it() {
    let (doc, html) = the_page();
    let ranked = ranked(&doc);
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let paned =
        |s: &serde_json::Value| s["body"].as_str().unwrap().split(' ').any(|c| c == "paned");
    assert!(!paned(&page.state()));

    let a = ranked.iter().position(|p| p == "src/a.rs").unwrap();
    page.act(&format!("__clickRow({a})"));
    let s = page.state();
    assert!(paned(&s), "{s}");
    assert_eq!(s["pane_path"], "src/a.rs");
    // The file header is left out; the hunk, then its lines.
    assert_eq!(
        s["pane_rows"],
        serde_json::json!(["hunk", "ctx", "del", "add", "add"])
    );
    let picked: Vec<bool> = s["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["picked"].as_bool().unwrap())
        .collect();
    assert_eq!(
        picked,
        (0..ranked.len()).map(|i| i == a).collect::<Vec<_>>(),
        "only the clicked row is picked"
    );

    // Another row swaps the file; one with no diff in the document says
    // so.
    page.act("__clickRow(0)");
    let s = page.state();
    assert_eq!(s["pane_path"], ranked[0].as_str());
    assert_eq!(s["pane_rows"], serde_json::json!([]));
    assert_eq!(s["pane_text"], "The document holds no diff for this file.");

    page.act("__key('Escape')");
    let s = page.state();
    assert!(!paned(&s), "{s}");
    assert!(
        s["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["picked"] == false)
    );
}

#[test]
fn a_marked_line_in_a_function_opens_the_calls_view_on_that_function() {
    let (doc, html) = the_page();
    assert_eq!(
        marks_in_functions(&doc),
        [("src/net.rs".to_owned(), 2)],
        "the fixture holds a marked line inside a function"
    );
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let s = page.state();
    assert_eq!(row_paths(&s), ranked(&doc), "every row is drawn");
    assert_eq!(
        s["marks"],
        serde_json::json!([{ "text": "line 2  network in send (low)", "opens": true }]),
        "{s}"
    );
    assert_eq!(s["list_top"], "52px", "the list is placed below the header");

    page.act("__clickMark(0)");
    let s = page.state();
    assert!(
        s["body"]
            .as_str()
            .unwrap()
            .split(' ')
            .any(|c| c == "calling"),
        "{s}"
    );
    assert_eq!(
        s["calls_note"],
        "send in src/net.rs: click a box beside it to move there."
    );
    assert_eq!(s["pane_path"], "", "opening a function picks no file");
}

#[test]
fn the_one_step_marks_are_folded_under_a_count_below_the_direct_marks() {
    // The file that touches the network, with what `annotate` would say
    // of a larger repository: `send` one step from an effect twice, once
    // through a wide function; a second function through the same wide
    // one; and a wide function of the file's own.
    let doc = document_with_changes();
    let step = |direction: &str, function: &str, wide: bool| {
        serde_json::json!({
            "direction": direction, "path": "src/main.rs", "function": function,
            "effects": ["filesystem"], "wide": wide,
        })
    };
    let nodes = doc["nodes"].as_array().unwrap();
    let net = nodes.iter().find(|n| n["path"] == "src/net.rs").unwrap();
    let found = &net["functions"][0];
    assert_eq!(found["name"], "send");
    let send = with(
        found,
        "steps",
        serde_json::json!([step("feeds", "run", true), step("triggers", "save", false)]),
    );
    let other = with(
        &with(&send, "name", "other".into()),
        "steps",
        serde_json::json!([step("feeds", "run", true)]),
    );
    let dispatch = with(
        &with(&with(&send, "name", "dispatch".into()), "wide", true.into()),
        "steps",
        serde_json::json!([
            step("triggers", "save", false),
            step("triggers", "load", false)
        ]),
    );
    let net = with(net, "functions", serde_json::json!([send, other, dispatch]));
    let nodes: Vec<serde_json::Value> = nodes
        .iter()
        .map(|n| {
            if n["path"] == "src/net.rs" {
                net.clone()
            } else {
                n.clone()
            }
        })
        .collect();
    let doc = with(&doc, "nodes", serde_json::Value::Array(nodes));

    let html = page(&doc);
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let s = page.state();
    // The direct mark stands outside the fold, and first.
    assert_eq!(s["marks"].as_array().unwrap().len(), 1, "{s}");
    assert_eq!(
        s["folds"],
        serde_json::json!([{ "label": "▸ 3 one step from an effect", "hidden": true }]),
        "the fold is closed, and a wide function counts once"
    );
    let most = ", which most of the repository calls or is called by";
    assert_eq!(
        s["steps"],
        serde_json::json!([
            { "text": "send triggers filesystem via save  src/main.rs", "opens": true },
            // Neither `dispatch` nor `run` is in this document's call
            // graph, so neither line opens a function.
            { "text": format!("dispatch{most}, is one step from 2 functions with an effect"),
              "opens": false },
            { "text": format!("2 functions feed filesystem via run  src/main.rs{most}"),
              "opens": false },
        ])
    );

    page.act("__clickUnfold(0)");
    let s = page.state();
    assert_eq!(
        s["folds"],
        serde_json::json!([{ "label": "▾ 3 one step from an effect", "hidden": false }])
    );
    assert_eq!(s["pane_path"], "", "unfolding picks no file");
    page.act("__clickStep(0)");
    assert_eq!(
        page.state()["calls_note"],
        "send in src/net.rs: click a box beside it to move there."
    );
}

#[test]
fn the_calls_button_opens_on_the_first_changed_function() {
    let (_, html) = the_page();
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    page.act("__click('view-calls')");
    let s = page.state();
    assert_eq!(s["pressed"]["calls"], "true", "{s}");
    assert_eq!(
        s["calls_note"],
        "send in src/net.rs: click a box beside it to move there."
    );
}

/// The rows of code under the element `id`, as the stand-in reads them.
fn code_rows(page: &Page, id: &str) -> Vec<serde_json::Value> {
    let text = page
        .eval(&format!("__code('{id}')"))
        .expect("the page reads back");
    serde_json::from_str(&text).unwrap()
}

/// Where the list's row for `path` is.
fn row_of(page: &Page, path: &str) -> usize {
    row_paths(&page.state())
        .iter()
        .position(|p| p == path)
        .unwrap_or_else(|| panic!("no row for {path}"))
}

/// The page with a file's diff and a function's box coloured: the
/// document's colours are worked out from the file as it was and as it
/// is, as `build` works them out from git.
fn the_coloured_page() -> String {
    let was = "fn a() {\n    let n = 1;\n}\n";
    let is = "fn a() {\n    let n = \"two\";\n}\n";
    let map = with_diff(
        map_with_changes(true),
        "src/a.rs",
        "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n\
         @@ -1,3 +1,3 @@\n fn a() {\n-    let n = 1;\n+    let n = \"two\";\n }\n",
    );
    let old = tree(&[("src/a.rs", was)]);
    let new = tree(&[
        ("src/a.rs", is),
        (
            "src/net.rs",
            "pub fn send() {\n    std::net::TcpStream::connect(\"x\").unwrap();\n}\n",
        ),
    ]);
    let colours = crate::colour::Syntaxes::load().of_map(&map, &old, &new);
    page(&serde_json::to_value(crate::schema::Map { colours, ..map }).unwrap())
}

/// A diff's code is coloured by its syntax: a removed line as the file
/// was, the others as it is, each row's text whole and unchanged, and
/// the hunk's own line left as it is.
#[test]
fn the_diff_pane_colours_each_line_from_its_own_side() {
    let html = the_coloured_page();
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let a = row_of(&page, "src/a.rs");
    page.act(&format!("__clickRow({a})"));
    let rows = code_rows(&page, "pane-body");
    let shown: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r["row"].as_str().unwrap(), r["text"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [
            ("hunk", "@@ -1,3 +1,3 @@"),
            ("ctx", "fn a() {"),
            ("del", "    let n = 1;"),
            ("add", "    let n = \"two\";"),
            ("ctx", "}"),
        ]
    );
    let spans = |i: usize| rows[i]["spans"].clone();
    assert_eq!(spans(0), serde_json::json!([]));
    assert_eq!(
        spans(1),
        serde_json::json!([["fn", "keyword"], ["a", "function"]])
    );
    assert_eq!(
        spans(2),
        serde_json::json!([["let", "keyword"], ["1", "number"]])
    );
    assert_eq!(
        spans(3),
        serde_json::json!([["let", "keyword"], ["\"two\"", "string"]])
    );
    assert_eq!(spans(4), serde_json::json!([]));
}

/// A function's box in the calls view is coloured as the diff is, from
/// the file as it is.
#[test]
fn the_calls_view_colours_a_function_s_lines() {
    let html = the_coloured_page();
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    page.act("__click('view-calls')");
    let rows = code_rows(&page, "calls-columns");
    assert_eq!(rows[0]["text"], "pub fn send() {");
    assert_eq!(
        rows[0]["spans"],
        serde_json::json!([["pub", "keyword"], ["fn", "keyword"], ["send", "function"]])
    );
    assert_eq!(
        rows[1]["text"],
        "    std::net::TcpStream::connect(\"x\").unwrap();"
    );
    let strings: Vec<&serde_json::Value> = rows[1]["spans"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s[1] == "string")
        .collect();
    assert_eq!(strings, [&serde_json::json!(["\"x\"", "string"])]);
}

/// A document with no colours for a file, as for a language the
/// highlighter does not know, and colours that do not fit the line they
/// are for, draw the code whole in the row's own colour.
#[test]
fn code_with_no_colours_or_colours_that_do_not_fit_is_drawn_as_it_is() {
    // Spans past the line's end, and spans out of order.
    let doc = with(
        &document_with_changes(),
        "colours",
        serde_json::json!({
            "src/a.rs": {
                "old": { "2": [[0, 99, "keyword"]] },
                "new": { "2": [[2, 3, "keyword"], [0, 1, "string"]] },
            }
        }),
    );
    let html = page(&doc);
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let a = row_of(&page, "src/a.rs");
    page.act(&format!("__clickRow({a})"));
    let rows = code_rows(&page, "pane-body");
    let texts: Vec<&str> = rows.iter().map(|r| r["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["@@ -1,2 +1,3 @@", "keep", "old", "new", "more"]);
    for r in &rows {
        assert_eq!(r["spans"], serde_json::json!([]), "{r}");
    }
}

#[test]
fn the_page_draws_this_repository_s_last_closed_phase() {
    // Real data: the latest phase closed on this repository's history
    // whose map holds a marked line inside a function, which is what
    // the list looks a function up for. A phase may close with none
    // (documents alone, say), so the closing merges are walked back to
    // one that does, and a history with none is passed over.
    let in_a_function = |map: &crate::schema::Map| {
        !marks_in_functions(&serde_json::to_value(map).unwrap()).is_empty()
    };
    let Some(map) = super::history::closed_phase_where("chore: close P-", &in_a_function) else {
        return;
    };
    let doc = serde_json::to_value(&map).unwrap();
    let in_functions = marks_in_functions(&doc);

    let html = page(&doc);
    let (_, _, script) = parts(&html);
    let page = run(&html, script).unwrap_or_else(|e| panic!("the script threw: {e}"));
    let s = page.state();
    let ranked = ranked(&doc);
    assert!(!ranked.is_empty());
    assert_eq!(row_paths(&s), ranked, "one row per ranked file, in order");
    assert_eq!(s["list_top"], "52px", "the list is placed below the header");
    let opening = s["marks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["opens"] == true)
        .count();
    assert!(
        opening >= in_functions.len(),
        "each marked line in a function the call graph holds opens it: {opening} of {}",
        in_functions.len()
    );

    // The view buttons have their listeners, and each view shows.
    let shows = |s: &serde_json::Value, class: &str| {
        s["body"].as_str().unwrap().split(' ').any(|c| c == class)
    };
    page.act("__click('view-graph')");
    let s = page.state();
    assert_eq!(s["pressed"]["graph"], "true", "{}", s["pressed"]);
    assert!(!shows(&s, "listing") && !shows(&s, "calling"));
    page.act("__click('view-calls')");
    let s = page.state();
    assert_eq!(s["pressed"]["calls"], "true", "{}", s["pressed"]);
    assert!(shows(&s, "calling"));
    assert!(
        s["calls_note"]
            .as_str()
            .unwrap()
            .ends_with("to move there."),
        "the calls view opens on a function: {}",
        s["calls_note"]
    );
    page.act("__click('view-list')");
    assert!(shows(&page.state(), "listing"));

    // A marked line opens its function, and a row its diff.
    page.act("__clickMark(0)");
    assert!(shows(&page.state(), "calling"));
    page.act("__clickRow(0)");
    let s = page.state();
    assert_eq!(s["pane_path"], ranked[0].as_str());
    assert!(!s["pane_rows"].as_array().unwrap().is_empty());
}

#[test]
fn a_closed_phase_that_holds_nothing_the_test_needs_is_passed_over() {
    // The falsifier of the walk in the test above: a phase whose map
    // does not hold what is asked for (here, anything) is not drawn and
    // nothing is asserted of it. P-12 is named so one map is built.
    let none = super::history::closed_phase_where("chore: close P-12: ", &|_| false);
    assert!(none.is_none());
}

#[test]
fn the_lookup_assigned_after_the_list_fails_on_a_marked_line_in_a_function() {
    // The falsifier of the two tests above: the script as it stood, over
    // the same document, stops while the list is built; over a document
    // with no marked line in a function it runs, which is how the fault
    // went unseen.
    let (_, html) = the_page();
    let (_, _, script) = parts(&html);
    let broken = with_the_lookup_after_the_list(script);
    assert_ne!(broken, script);
    let err = run(&html, &broken)
        .err()
        .expect("the list's first marked line throws");
    assert!(err.contains("not a callable function"), "{err}");

    let html = page(&document_at_file_level());
    assert!(run(&html, &broken).is_ok());
}

#[test]
fn an_error_in_the_script_at_run_time_fails_here() {
    // The falsifier of the tests above: a script that loads but throws
    // when a row is clicked, and one that throws as it loads.
    let (_, html) = the_page();
    let (_, _, script) = parts(&html);
    let click = "tr.addEventListener(\"click\", function () { pick(n); });";
    assert!(script.contains(click));
    let broken = script.replacen(click, &click.replace("pick(n)", "pikc(n)"), 1);
    let page = run(&html, &broken).unwrap_or_else(|e| panic!("it loads: {e}"));
    let err = page.eval("__clickRow(0)").expect_err("the click throws");
    assert!(err.contains("pikc"), "{err}");

    let broken = script.replacen(
        "var listRows = document.getElementById(\"list-rows\");",
        "var listRows = document.getElementById(\"list-rowz\");",
        1,
    );
    assert_ne!(broken, script);
    assert!(run(&html, &broken).is_err(), "an element the markup lacks");
}
