//! The map's document, its text, its list and its page, worked out from
//! a fixture repository's files and its diff given as values, as `read`
//! gives them from git: which files are nodes, how they connect, what
//! touches the outside, each file's risk and an auditor's judgement over
//! it, the functions and marked lines inside a changed file, and the
//! three languages besides Rust. What git is read to say of a range is
//! tested once in `tests/map.rs` and `tests/map_languages.rs`.

use std::collections::BTreeMap;
use std::path::Path;

use ris_core::ids::PhaseId;
use ris_core::primitives::RiskLevel;
use serde_json::{Value, json};

use super::{Judged, Range, Show, Tree, annotate, document, judgements, output, page};
use crate::schema::Map;

/// A file's status and the lines a diff added and removed, by path.
type Diff = BTreeMap<String, (&'static str, u64, u64)>;

/// `files` as the tree of a tip.
fn tree(files: &[(&str, &str)]) -> Tree {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

/// `changed` as a diff.
fn diff(changed: &[(&str, &'static str, u64, u64)]) -> Diff {
    changed
        .iter()
        .map(|(path, status, added, removed)| ((*path).to_owned(), (*status, *added, *removed)))
        .collect()
}

/// The open phase P-1's range, from where it left the main line.
fn phase_range() -> Range {
    Range {
        phase: Some(PhaseId(1)),
        base: Some("base".to_owned()),
        tip: "tip".to_owned(),
        tip_ref: "phase/P-1".to_owned(),
    }
}

/// The map's configuration in the fixture: its contract documents, and
/// a pattern of the project's own for the database.
fn config() -> crate::config::MapConfig {
    crate::config::Config::parse(
        "[map]\ncontracts = [\"docs/*.md\"]\n\n[map.effects.rust]\ndatabase = [\"crate::db\"]\n\n\
         [agents.heron]\nrole = \"lead\"\n",
    )
    .expect("the configuration parses")
    .map
}

/// The Rust fixture at the tip of P-1's work: `wire.rs` modified,
/// `net.rs` added and declared, `old.rs` deleted, the contract document
/// extended, the README (not on the map) changed, and two test files
/// (left off the map) changed, one modified and one added.
fn sent_frames() -> (Vec<String>, Tree, Diff) {
    let files = [
        ("Cargo.toml", "[package]\nname = \"fixture\"\n"),
        (
            "src/lib.rs",
            "pub mod net;\npub mod store;\npub mod wire;\n",
        ),
        (
            "src/net.rs",
            "use std::net::TcpStream;\n\nuse super::wire::Frame;\n\npub fn send(_: Frame, _: TcpStream) {}\n",
        ),
        (
            "src/store.rs",
            "use std::fs;\n\nuse crate::wire::Frame;\n\npub fn save(_: Frame) {\n    let _ = fs::read(\"frames\");\n}\n",
        ),
        ("src/wire.rs", "pub struct Frame;\n// two\n// three\n"),
        (
            "tests/net.rs",
            "use fixture::net::send;\n\n#[test]\nfn sends() {}\n",
        ),
        (
            "tests/wire.rs",
            "use fixture::wire::Frame;\n\n#[test]\nfn frame() {\n    let _ = Frame;\n    let _ = Frame;\n}\n",
        ),
    ];
    let paths = files
        .iter()
        .map(|(path, _)| *path)
        .chain(["README.md", "docs/wire.md"])
        .map(str::to_owned)
        .collect();
    let changed = diff(&[
        ("README.md", "modified", 1, 1),
        ("docs/wire.md", "modified", 1, 0),
        ("src/lib.rs", "modified", 1, 1),
        ("src/net.rs", "added", 5, 0),
        ("src/old.rs", "deleted", 0, 1),
        ("src/wire.rs", "modified", 2, 1),
        ("tests/net.rs", "added", 4, 0),
        ("tests/wire.rs", "modified", 1, 0),
    ]);
    (paths, tree(&files), changed)
}

/// The fixture's document, with what auditors `judged`.
fn sent_frames_map(judged: &BTreeMap<String, Judged>) -> Map {
    let (paths, tip, changed) = sent_frames();
    document(&phase_range(), &paths, &tip, &changed, &config(), judged)
}

/// wren's judgement of a file, at `level`, for `why`.
fn by_wren(path: &str, level: RiskLevel, why: &str) -> (String, Judged) {
    (
        path.to_owned(),
        Judged {
            level,
            why: why.to_owned(),
            seat: "wren".to_owned(),
        },
    )
}

fn node<'a>(doc: &'a Value, path: &str) -> &'a Value {
    doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["path"] == path)
        .unwrap_or_else(|| panic!("no node {path} in {doc}"))
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// The rows of a map's text that name a file, in order: the lines
/// indented once, and not a next step.
fn rows(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   ") && !l.starts_with("  next:"))
        .collect()
}

#[test]
fn the_map_is_the_source_files_with_the_phase_diff_and_how_they_connect() {
    let doc = serde_json::to_value(sent_frames_map(&BTreeMap::new())).unwrap();

    // The document's keys and a node's, pinned: within a format they
    // are added to, never removed or renamed.
    assert_eq!(
        keys(&doc),
        [
            "base",
            "call_graph",
            "colours",
            "diffs",
            "edges",
            "nodes",
            "phase",
            "ranked",
            "tip",
            "tip_ref",
            "totals"
        ]
    );
    assert_eq!(
        keys(&doc["nodes"][0]),
        [
            "added",
            "contract",
            "dependents",
            "external",
            "functions",
            "language",
            "marks",
            "path",
            "removed",
            "risk",
            "status",
            "weight"
        ]
    );
    assert_eq!(
        keys(&node(&doc, "src/wire.rs")["risk"]),
        ["computed", "judged", "level"]
    );
    assert_eq!(keys(&doc["edges"][0]), ["from", "kind", "to"]);
    assert_eq!(
        keys(&doc["totals"]),
        ["added", "changed", "files", "outside", "removed", "tests"]
    );
    assert_eq!(
        keys(&doc["totals"]["tests"]),
        ["added", "changed", "files", "removed"]
    );

    // Nodes: the source files and the contract, by path. The README
    // and the manifest are neither; the deleted file is still shown.
    // The test files are source but tests, and are not nodes though
    // the phase changed them.
    let paths: Vec<&str> = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "docs/wire.md",
            "src/lib.rs",
            "src/net.rs",
            "src/old.rs",
            "src/store.rs",
            "src/wire.rs"
        ]
    );
    assert_eq!(node(&doc, "src/old.rs")["status"], "deleted");
    assert_eq!(node(&doc, "src/store.rs")["status"], "unchanged");
    assert_eq!(
        doc["totals"],
        json!({
            "files": 6, "changed": 5, "added": 9, "removed": 3, "outside": 3,
            // tests/wire.rs +1, tests/net.rs added with 4 lines.
            "tests": { "files": 2, "changed": 2, "added": 5, "removed": 0 }
        })
    );

    // Outside: found from what a file imports, or named as a contract.
    assert_eq!(
        node(&doc, "src/store.rs")["external"],
        json!(["filesystem"])
    );
    assert_eq!(node(&doc, "src/net.rs")["external"], json!(["network"]));
    assert_eq!(node(&doc, "src/wire.rs")["external"], json!([]));
    let contract = node(&doc, "docs/wire.md");
    assert_eq!(contract["contract"], true);
    assert!(contract["language"].is_null(), "{contract}");
    assert_eq!(node(&doc, "src/wire.rs")["language"], "rust");
    assert_eq!(node(&doc, "src/wire.rs")["contract"], false);

    // Weight grows with the diff and with being outside.
    let weight = |path: &str| node(&doc, path)["weight"].as_f64().unwrap();
    assert_eq!(weight("src/store.rs"), 3.0, "unchanged, and outside");
    assert!(weight("src/wire.rs") > 1.0 && weight("src/wire.rs") < weight("src/net.rs"));
    assert!(weight("src/net.rs") > weight("src/store.rs"));

    // Risk: computed from the signals for each changed file, and null
    // for a file the phase left alone. The contract is medium for
    // being one; the rest have at most one mild signal, and are low.
    assert_eq!(node(&doc, "src/wire.rs")["dependents"], 3);
    assert_eq!(
        node(&doc, "docs/wire.md")["risk"],
        json!({
            "level": "medium",
            "computed": {
                "level": "medium",
                "signals": [{ "signal": "contract", "reason": "a contract or format" }]
            },
            "judged": null
        })
    );
    assert_eq!(
        node(&doc, "src/net.rs")["risk"]["computed"],
        json!({
            "level": "low",
            "signals": [{ "signal": "outside", "reason": "touches the outside: network" }]
        })
    );
    assert_eq!(
        node(&doc, "src/wire.rs")["risk"]["computed"],
        json!({
            "level": "low",
            "signals": [{ "signal": "dependents", "reason": "3 other files depend on it" }]
        })
    );
    assert_eq!(node(&doc, "src/old.rs")["risk"]["level"], "low");
    assert!(node(&doc, "src/store.rs")["risk"].is_null());

    // Edges: mod lines and use lines, from the file that names the
    // other. The deleted file has none.
    let edges: Vec<(&str, &str, &str)> = doc["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["from"].as_str().unwrap(),
                e["kind"].as_str().unwrap(),
                e["to"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [
            ("src/lib.rs", "mod", "src/net.rs"),
            ("src/lib.rs", "mod", "src/store.rs"),
            ("src/lib.rs", "mod", "src/wire.rs"),
            ("src/net.rs", "use", "src/wire.rs"),
            ("src/store.rs", "use", "src/wire.rs"),
        ]
    );
    assert!(
        !doc.to_string().contains("tests/"),
        "no node or edge names a test file: {doc}"
    );
}

/// In text: the totals, then the changed files with their numbers, each
/// with its level, the highest first.
#[test]
fn the_text_of_the_map_names_the_changed_files_highest_first() {
    let text = output(sent_frames_map(&BTreeMap::new()), Show::Text)
        .unwrap()
        .text;
    assert!(
        text.starts_with("P-1: 5 of 6 source file(s) changed (+9 -3), 3 touch the outside"),
        "{text}"
    );
    assert!(
        text.contains("\n2 test file(s) left off the map: 2 changed (+5 -0)\n"),
        "{text}"
    );
    assert!(!text.contains("tests/"), "{text}");
    assert!(text.contains("src/net.rs (added)  [network]"), "{text}");
    assert!(text.contains("docs/wire.md  [contract]"), "{text}");
    let listed: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| ["low", "medium", "high"].contains(w))
        .collect();
    assert_eq!(listed, ["medium", "low", "low", "low", "low"], "{text}");
    assert!(!text.contains("src/store.rs"), "unchanged: {text}");
    assert!(text.contains("`ris map --html map.html`"), "{text}");
    assert!(!text.contains("opened it in the browser"), "{text}");
}

/// An auditor's judgement stands over the computed level of its file
/// and of no other, leads the text with who judged it and why, and is
/// carried by the page, being the same document.
#[test]
fn an_auditor_s_judgement_of_a_file_stands_on_the_map_over_the_computed_level() {
    let judged: BTreeMap<String, Judged> = [by_wren(
        "src/net.rs",
        RiskLevel::High,
        "opens a socket with no timeout",
    )]
    .into_iter()
    .collect();
    let map = sent_frames_map(&judged);
    let doc = serde_json::to_value(&map).unwrap();
    assert_eq!(
        node(&doc, "src/net.rs")["risk"],
        json!({
            "level": "high",
            "computed": {
                "level": "low",
                "signals": [{ "signal": "outside", "reason": "touches the outside: network" }]
            },
            "judged": {
                "level": "high",
                "why": "opens a socket with no timeout",
                "seat": "wren"
            }
        })
    );
    assert!(node(&doc, "src/wire.rs")["risk"]["judged"].is_null());
    assert_eq!(node(&doc, "docs/wire.md")["risk"]["level"], "medium");

    let text = output(map, Show::Text).unwrap().text;
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[2].starts_with("  high "), "{text}");
    assert!(lines[2].contains("src/net.rs (added)"), "{text}");
    assert_eq!(
        lines[3].trim(),
        "judged high by wren: opens a socket with no timeout (computed: low)",
        "{text}"
    );

    // A judgement may lower a level as well as raise it.
    let lowered: BTreeMap<String, Judged> = [
        by_wren(
            "src/net.rs",
            RiskLevel::Medium,
            "the caller sets a deadline",
        ),
        by_wren(
            "docs/wire.md",
            RiskLevel::Low,
            "a sentence, no change of format",
        ),
    ]
    .into_iter()
    .collect();
    let doc = serde_json::to_value(sent_frames_map(&lowered)).unwrap();
    let net = &node(&doc, "src/net.rs")["risk"];
    assert_eq!(net["level"], "medium");
    assert_eq!(net["judged"]["why"], "the caller sets a deadline");
    let wire = &node(&doc, "docs/wire.md")["risk"];
    assert_eq!(
        (&wire["level"], &wire["computed"]["level"]),
        (&json!("low"), &json!("medium"))
    );
    assert!(
        page(&doc).contains("the caller sets a deadline"),
        "embedded"
    );
}

/// Recorded again for the same path, the later judgement stands, and a
/// judgement is of its phase.
#[test]
fn the_later_judgement_of_a_file_stands() {
    use crate::written::{loaded, open, text};
    use ris_core::command::Command;
    let judge = |level, path: &str, why: &str| Command::JudgeRisk {
        by: crate::written::seat("wren"),
        level,
        path: text(path),
        why: text(why),
    };
    let l = loaded([
        open("send frames"),
        judge(
            RiskLevel::High,
            "src/net.rs",
            "opens a socket with no timeout",
        ),
        judge(
            RiskLevel::Medium,
            "src/net.rs",
            "the caller sets a deadline",
        ),
        judge(
            RiskLevel::Low,
            "docs/wire.md",
            "a sentence, no change of format",
        ),
    ]);
    let standing = judgements(&l, Some(PhaseId(1)));
    assert_eq!(
        standing,
        [
            by_wren(
                "docs/wire.md",
                RiskLevel::Low,
                "a sentence, no change of format"
            ),
            by_wren(
                "src/net.rs",
                RiskLevel::Medium,
                "the caller sets a deadline"
            ),
        ]
        .into_iter()
        .collect::<BTreeMap<_, _>>()
    );
    assert!(judgements(&l, Some(PhaseId(2))).is_empty());
}

/// `ris map --list`: the changed files ranked by risk, highest first,
/// each with its numbers and reasons, in the document's `ranked` order,
/// from the same document `--json` gives; the default text follows the
/// same order.
#[test]
fn the_list_ranks_the_changed_files_by_risk_with_their_reasons() {
    let judged: BTreeMap<String, Judged> = [by_wren(
        "src/net.rs",
        RiskLevel::High,
        "opens a socket with no timeout",
    )]
    .into_iter()
    .collect();
    let doc = serde_json::to_value(sent_frames_map(&judged)).unwrap();

    // `ranked` is every changed node, once, the highest level first.
    let ranked: Vec<&str> = doc["ranked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    let changed: Vec<&str> = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["status"] != "unchanged")
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        itertools::Itertools::sorted(ranked.iter()).collect::<Vec<_>>(),
        itertools::Itertools::sorted(changed.iter()).collect::<Vec<_>>(),
        "{doc}"
    );
    let rank = |p: &str| match node(&doc, p)["risk"]["level"].as_str() {
        Some("high") => 2,
        Some("medium") => 1,
        _ => 0,
    };
    assert!(
        ranked.windows(2).all(|w| rank(w[0]) >= rank(w[1])),
        "{ranked:?}"
    );
    assert_eq!(ranked[..2], ["src/net.rs", "docs/wire.md"]);

    // The text: the totals, then a row a file in that order, each
    // followed by its reasons.
    let list = output(sent_frames_map(&judged), Show::List { steps: false }).unwrap();
    let text = list.text.as_str();
    assert!(
        text.starts_with("P-1: 5 of 6 source file(s) changed"),
        "{text}"
    );
    assert!(
        text.contains("\n2 test file(s) left off the map: 2 changed (+5 -0)\n"),
        "{text}"
    );
    assert!(!text.contains("tests/"), "{text}");
    let in_order = |text: &str| -> Vec<&str> {
        rows(text)
            .iter()
            .map(|r| {
                ranked
                    .iter()
                    .copied()
                    .find(|p| r.contains(&format!(" {p}")))
                    .unwrap_or_else(|| panic!("a ranked path in {r}"))
            })
            .collect()
    };
    assert_eq!(in_order(text), ranked, "{text}");
    let first = rows(text)[0];
    assert!(first.starts_with("  high "), "{text}");
    assert!(first.contains("+"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().position(|l| *l == first).unwrap();
    assert_eq!(
        lines[at + 1].trim(),
        "judged high by wren: opens a socket with no timeout"
    );
    assert_eq!(
        lines[at + 2].trim(),
        "computed low: touches the outside: network"
    );
    assert!(
        text.contains("computed medium: a contract or format"),
        "{text}"
    );
    // A file with no signal still says so.
    assert!(text.contains("computed low: no signal counts"), "{text}");
    // With --json it is the same document as `ris map`.
    assert_eq!(list.json, doc);

    let plain = output(sent_frames_map(&judged), Show::Text).unwrap().text;
    assert_eq!(in_order(&plain), ranked, "{plain}");
}

/// The fixture's work inside files, on its own phase: `store.rs`
/// changed in Rust, and a file added in Go, in Clojure and in Python.
/// `lib.rs` and `wire.rs` are as at the base.
fn inside_files() -> Map {
    let store = "use std::fs;\n\nuse crate::wire::Frame;\n\npub fn save(_: Frame) {\n    \
                 let _ = fs::read(\"frames\");\n    fs::write(\"frames\", b\"\").unwrap();\n}\n\n\
                 pub fn wipe() {\n    std::process::Command::new(\"rm\").status().unwrap();\n    \
                 crate::db::put();\n}\n\npub fn tidy() {\n    wipe();\n}\n";
    let fetch = "package main\n\nimport \"net/http\"\n\nfunc fetch() {\n\thttp.Get(\"x\")\n}\n";
    let core = "(ns app.core\n  (:require [clojure.java.io :as io]))\n\n(defn load [p]\n  (slurp (io/file p)))\n";
    let python = "import os\n\ndef f():\n    os.remove(\"x\")\n";
    let files = [
        ("Cargo.toml", "[package]\nname = \"fixture\"\n"),
        ("cmd/fetch.go", fetch),
        ("src/app/core.clj", core),
        (
            "src/lib.rs",
            "pub mod old;\npub mod store;\npub mod wire;\n",
        ),
        ("src/old.rs", "pub fn gone() {}\n"),
        ("src/store.rs", store),
        ("src/wire.rs", "pub struct Frame;\n// one\n"),
        ("tools/x.py", python),
    ];
    let paths: Vec<String> = files.iter().map(|(path, _)| (*path).to_owned()).collect();
    let changed = diff(&[
        ("cmd/fetch.go", "added", 7, 0),
        ("src/app/core.clj", "added", 5, 0),
        ("src/store.rs", "modified", 11, 0),
        ("tools/x.py", "added", 4, 0),
    ]);
    // Each changed file's diff, as git writes it: the three new files
    // all added, and `store.rs` grown below its first function.
    let added = |path: &str, text: &str| {
        let lines: Vec<String> = text.lines().map(|l| format!("+{l}")).collect();
        format!(
            "diff --git a/{path} b/{path}\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{}\n",
            lines.len(),
            lines.join("\n")
        )
    };
    let diffs: BTreeMap<String, String> = [
        ("cmd/fetch.go", added("cmd/fetch.go", fetch)),
        ("src/app/core.clj", added("src/app/core.clj", core)),
        ("tools/x.py", added("tools/x.py", python)),
        (
            "src/store.rs",
            "diff --git a/src/store.rs b/src/store.rs\n--- a/src/store.rs\n+++ b/src/store.rs\n\
             @@ -5,3 +5,13 @@ use crate::wire::Frame;\n pub fn save(_: Frame) {\n     \
             let _ = fs::read(\"frames\");\n+    fs::write(\"frames\", b\"\").unwrap();\n }\n+\n\
             +pub fn wipe() {\n+    std::process::Command::new(\"rm\").status().unwrap();\n\
             +    crate::db::put();\n+}\n+\n+pub fn tidy() {\n+    wipe();\n+}\n"
                .to_owned(),
        ),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text))
    .collect();
    let tip = tree(&files);
    let map = document(
        &phase_range(),
        &paths,
        &tip,
        &changed,
        &config(),
        &BTreeMap::new(),
    );
    annotate(Map { diffs, ..map }, &tip, &config())
}

/// Inside a changed file of a language the map reads, its changed
/// functions and the lines that touch the outside, by the shipped
/// patterns and the project's own; any other language stays at file
/// level.
#[test]
fn a_changed_file_s_functions_and_marked_lines_are_on_the_map() {
    let doc = serde_json::to_value(inside_files()).unwrap();
    let store = node(&doc, "src/store.rs");
    let functions: Vec<(&str, u64, u64)> = store["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap(),
                f["start"].as_u64().unwrap(),
                f["end"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        functions,
        [("save", 5, 8), ("wipe", 10, 13), ("tidy", 15, 17)],
        "{store}"
    );
    // One step from an effect: tidy calls wipe, which is direct, and
    // wipe is fed by nothing.
    assert_eq!(
        store["functions"][2]["steps"],
        json!([{"direction": "triggers", "path": "src/store.rs", "function": "wipe",
                "effects": ["database", "process"], "wide": false}])
    );
    assert_eq!(store["functions"][2]["wide"], false);
    assert_eq!(
        store["functions"][2]["calls"],
        json!([{"path": "src/store.rs", "function": "wipe"}])
    );
    assert_eq!(store["functions"][1]["steps"], json!([]));
    // The call graph around the changed functions: each in full, with
    // its own lines, the changed ones and its effect sites.
    let graph = doc["call_graph"]["functions"].as_array().unwrap();
    let in_graph = |id: &str| {
        graph
            .iter()
            .find(|f| f["id"] == id)
            .unwrap_or_else(|| panic!("{id} in {graph:?}"))
    };
    let wipe = in_graph("src/store.rs:10");
    assert_eq!(wipe["name"], "wipe");
    assert_eq!(
        wipe["lines"][1],
        "    std::process::Command::new(\"rm\").status().unwrap();"
    );
    assert_eq!(wipe["changed"], json!([10, 11, 12, 13]));
    assert_eq!(
        wipe["sites"],
        json!([{"line": 11, "kind": "process"}, {"line": 12, "kind": "database"}])
    );
    assert_eq!(wipe["callers"], json!(["src/store.rs:15"]));
    assert_eq!(
        in_graph("src/store.rs:15")["calls"],
        json!(["src/store.rs:10"])
    );
    assert_eq!(
        store["functions"][2]["risk"]["signals"][0]["signal"],
        "reach"
    );
    assert_eq!(
        store["functions"][1]["effects"],
        json!(["database", "process"])
    );
    assert_eq!(store["functions"][1]["direct"], true);
    assert_eq!(
        store["marks"],
        json!([
            // Unchanged, but in a function the phase changed.
            {"line": 6, "kind": "filesystem", "function": "save", "risk": "low"},
            {"line": 7, "kind": "filesystem", "function": "save", "risk": "low"},
            {"line": 11, "kind": "process", "function": "wipe", "risk": "low"},
            // The project's own pattern.
            {"line": 12, "kind": "database", "function": "wipe", "risk": "low"}
        ])
    );
    // The file's own risk is as it was.
    assert_eq!(store["risk"]["computed"]["signals"][0]["signal"], "outside");
    assert_eq!(
        node(&doc, "cmd/fetch.go")["marks"],
        json!([{"line": 6, "kind": "network", "function": "fetch", "risk": "low"}])
    );
    assert_eq!(
        node(&doc, "src/app/core.clj")["marks"],
        json!([{"line": 5, "kind": "filesystem", "function": "load", "risk": "low"}])
    );
    // Python stays at file level; an unchanged file has nothing inside.
    assert!(node(&doc, "tools/x.py")["functions"].is_null());
    assert!(node(&doc, "tools/x.py")["marks"].is_null());
    assert!(node(&doc, "src/wire.rs")["functions"].is_null());
    // The page carries them, being the same document.
    assert!(page(&doc).contains("\"function\":\"wipe\""));
}

/// The list shows a file's marked lines under its reasons, and under
/// them the count of its functions one step from an effect; with
/// `--steps` each is named in place of the count.
#[test]
fn the_list_shows_marked_lines_and_counts_or_names_the_steps() {
    let text = output(inside_files(), Show::List { steps: false })
        .unwrap()
        .text;
    assert!(
        text.contains(
            "\n         line 12: database in wipe (low)\n         1 one step from an effect\n"
        ),
        "{text}"
    );
    assert!(!text.contains("tidy triggers"), "{text}");
    assert!(
        text.contains("\n         line 6: network in fetch (low)\n"),
        "{text}"
    );
    assert!(
        text.contains("\n  next: `ris map --list --steps` names each one step from an effect\n"),
        "{text}"
    );
    let text = output(inside_files(), Show::List { steps: true })
        .unwrap()
        .text;
    assert!(
        text.contains(
            "\n         line 12: database in wipe (low)\n         \
             tidy triggers database, process via wipe (src/store.rs)\n"
        ),
        "{text}"
    );
    assert!(!text.contains("one step from an effect"), "{text}");
}

/// One self-contained page: the document whole, d3 inlined, and nothing
/// fetched; `--html` writes it where it is told and says so.
#[test]
fn the_page_embeds_the_document_whole_and_fetches_nothing() {
    let dir = std::env::temp_dir().join(format!("ris-map-fixture-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let map = Map {
        diffs: [(
            "src/wire.rs".to_owned(),
            // With the character git's bytes that are not UTF-8 are
            // read as, which the page embeds as it is.
            "--- a/src/wire.rs\n+++ b/src/wire.rs\n@@ -1,2 +1,3 @@\n pub struct Frame;\n-// one\n+// two\n+// caf\u{FFFD}\n"
                .to_owned(),
        )]
        .into_iter()
        .collect(),
        ..sent_frames_map(&BTreeMap::new())
    };
    let doc = serde_json::to_value(&map).unwrap();
    let file = dir.join("map.html");
    let said = output(map, Show::Write(&file)).unwrap().text;
    assert!(said.contains("wrote "), "{said}");
    let html = std::fs::read_to_string(&file).unwrap();
    assert_eq!(embedded(&html), doc);
    // The diffs are in the embedded document, so the pane that shows
    // one draws it from the page alone.
    assert!(
        embedded(&html)["diffs"]["src/wire.rs"]
            .as_str()
            .is_some_and(|d| d.contains("\n-// one\n+// two\n")),
        "{html}"
    );
    assert!(html.contains("<aside id=\"pane\""), "the diff pane");
    assert!(html.contains("doc.diffs"), "the pane reads the document");
    assert!(html.contains("forceSimulation"), "d3 is inlined");
    assert!(html.contains("d3js.org v7"), "the vendored build's banner");
    // No element that loads anything: every script is inline, and
    // there is no stylesheet link, image, frame or import.
    assert_eq!(
        html.matches("<script").count(),
        3,
        "data, d3, the page's own"
    );
    for fetched in ["<script src", "<link", "<img", "<iframe", "@import"] {
        assert!(
            !html.contains(fetched),
            "the page fetches nothing: {fetched}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The document a page embeds.
fn embedded(html: &str) -> Value {
    let open = "<script id=\"map-data\" type=\"application/json\">";
    let start = html.find(open).expect("the data element") + open.len();
    let end = start + html[start..].find("</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

/// The files of a fixture under `tests/fixtures/map/<language>`, by
/// path from there, with their text.
fn fixture(language: &str) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/map")
        .join(language);
    files_under(&root, &root)
}

fn files_under(root: &Path, dir: &Path) -> Vec<(String, String)> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                files_under(root, &path)
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                vec![(name, std::fs::read_to_string(&path).unwrap())]
            }
        })
        .collect()
}

/// The document of a fixture's range: every file at the tip, and those
/// in `later` added by it, as its second commit adds them.
fn language_map(language: &str, later: &[&str]) -> Value {
    let files = fixture(language);
    let paths: Vec<String> = files.iter().map(|(path, _)| path.clone()).collect();
    let changed: Diff = files
        .iter()
        .filter(|(path, _)| later.contains(&path.as_str()))
        .map(|(path, text)| (path.clone(), ("added", text.lines().count() as u64, 0)))
        .collect();
    let tip: Tree = files.into_iter().collect();
    let range = Range {
        phase: None,
        base: Some("base".to_owned()),
        tip: "tip".to_owned(),
        tip_ref: "HEAD~1..HEAD".to_owned(),
    };
    let map = document(
        &range,
        &paths,
        &tip,
        &changed,
        &crate::config::MapConfig::default(),
        &BTreeMap::new(),
    );
    serde_json::to_value(map).unwrap()
}

fn edges(doc: &Value) -> Vec<(&str, &str, &str)> {
    doc["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["from"].as_str().unwrap(),
                e["to"].as_str().unwrap(),
                e["kind"].as_str().unwrap(),
            )
        })
        .collect()
}

fn paths(doc: &Value) -> Vec<&str> {
    doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap())
        .collect()
}

#[test]
fn typescript_files_connect_through_their_imports() {
    let doc = language_map("typescript", &["src/net.ts"]);
    assert_eq!(
        edges(&doc),
        [
            ("src/index.ts", "src/store.ts", "import"),
            ("src/index.ts", "src/ui/index.tsx", "import"),
            ("src/index.ts", "src/wire.ts", "import"),
            ("src/net.ts", "src/wire.ts", "import"),
            ("src/store.ts", "src/wire.ts", "import"),
        ]
    );
    assert_eq!(node(&doc, "src/wire.ts")["dependents"], 3);
    assert_eq!(
        node(&doc, "src/store.ts")["external"],
        json!(["filesystem"])
    );
    let net = node(&doc, "src/net.ts");
    assert_eq!(net["status"], "added");
    assert_eq!(net["external"], json!(["network"]));
    // The test beside the source is left off, and counted.
    assert!(!paths(&doc).contains(&"src/store.test.ts"), "{doc}");
    assert_eq!(doc["totals"]["tests"]["files"], 1);
}

#[test]
fn go_files_connect_to_the_packages_they_import() {
    let doc = language_map("go", &["wire/wire.go", "cmd/tool/tool.go"]);
    assert_eq!(
        edges(&doc),
        [
            ("cmd/tool/tool.go", "wire/wire.go", "import"),
            ("main.go", "store/cache.go", "import"),
            ("main.go", "store/store.go", "import"),
        ]
    );
    assert_eq!(node(&doc, "wire/wire.go")["dependents"], 1);
    assert_eq!(node(&doc, "wire/wire.go")["external"], json!(["network"]));
    assert_eq!(
        node(&doc, "store/store.go")["external"],
        json!(["filesystem"])
    );
    assert!(!paths(&doc).contains(&"store/store_test.go"), "{doc}");
    assert_eq!(doc["totals"]["tests"]["files"], 1);
    assert_eq!(doc["totals"]["changed"], 2);
}

#[test]
fn clojure_namespaces_connect_through_their_requires() {
    let doc = language_map("clojure", &["src/shop/net.clj"]);
    assert_eq!(
        edges(&doc),
        [
            ("src/shop/core.clj", "src/shop/store.clj", "require"),
            ("src/shop/core.clj", "src/shop/wire.cljc", "require"),
            ("src/shop/net.clj", "src/shop/wire.cljc", "require"),
        ]
    );
    assert_eq!(node(&doc, "src/shop/wire.cljc")["dependents"], 2);
    assert_eq!(
        node(&doc, "src/shop/store.clj")["external"],
        json!(["filesystem"])
    );
    assert_eq!(
        node(&doc, "src/shop/net.clj")["external"],
        json!(["network"])
    );
    // Clojure's tests live under test/, left off by default.
    assert!(!paths(&doc).contains(&"test/shop/store_test.clj"), "{doc}");
    assert_eq!(doc["totals"]["tests"]["files"], 1);
}
