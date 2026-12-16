//! `ris map`: the phase's change set as a graph document over the
//! source files of a small fixture repository, the page that embeds
//! it, and the same map of the phase once it is closed.

mod common;
use common::Run;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(args)
        .current_dir(dir)
        .envs(common::GIT_IDENTITY)
        .env("RIS_AGENT", agent)
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1")
        .run()
}

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn data(dir: &Path, args: &[&str]) -> Value {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    let v: Value = serde_json::from_str(&ok(dir, "person", &a)).unwrap();
    v["data"].clone()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A one-package Rust repository on `main` with a project in it: a
/// library of three modules, a document that is a contract, and files
/// that are neither source nor contract.
fn setup(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-map-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    write(&dir, "Cargo.toml", "[package]\nname = \"fixture\"\n");
    write(&dir, "README.md", "a fixture\n");
    write(&dir, "docs/wire.md", "# The wire format\n\nOne frame.\n");
    write(
        &dir,
        "src/lib.rs",
        "pub mod old;\npub mod store;\npub mod wire;\n",
    );
    write(&dir, "src/old.rs", "pub fn gone() {}\n");
    write(
        &dir,
        "src/store.rs",
        "use std::fs;\n\nuse crate::wire::Frame;\n\npub fn save(_: Frame) {\n    let _ = fs::read(\"frames\");\n}\n",
    );
    write(&dir, "src/wire.rs", "pub struct Frame;\n// one\n");
    write(
        &dir,
        "tests/wire.rs",
        "use fixture::wire::Frame;\n\n#[test]\nfn frame() {\n    let _ = Frame;\n}\n",
    );
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init", "--local"]);
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        ) + "\n[map]\ncontracts = [\"docs/*.md\"]\n",
    )
    .unwrap();
    dir
}

/// The phase's work, committed on its branch: `wire.rs` modified,
/// `net.rs` added and declared, `old.rs` deleted, the contract document
/// extended, the README (not on the map) changed, and two test files
/// (left off the map) changed: one modified, one added.
fn work(dir: &Path) {
    git(dir, &["switch", "-q", "phase/P-1"]);
    write(dir, "src/wire.rs", "pub struct Frame;\n// two\n// three\n");
    write(
        dir,
        "src/net.rs",
        "use std::net::TcpStream;\n\nuse super::wire::Frame;\n\npub fn send(_: Frame, _: TcpStream) {}\n",
    );
    write(
        dir,
        "src/lib.rs",
        "pub mod net;\npub mod store;\npub mod wire;\n",
    );
    fs::remove_file(dir.join("src/old.rs")).unwrap();
    write(
        dir,
        "docs/wire.md",
        "# The wire format\n\nOne frame.\nSent over TCP.\n",
    );
    write(dir, "README.md", "a fixture, changed\n");
    write(
        dir,
        "tests/wire.rs",
        "use fixture::wire::Frame;\n\n#[test]\nfn frame() {\n    let _ = Frame;\n    let _ = Frame;\n}\n",
    );
    write(
        dir,
        "tests/net.rs",
        "use fixture::net::send;\n\n#[test]\nfn sends() {}\n",
    );
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "feat: send frames"]);
    git(dir, &["switch", "-q", "main"]);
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

#[test]
fn the_map_is_the_source_files_with_the_phase_diff_and_how_they_connect() {
    let dir = setup("document");
    ok(&dir, "person", &["phase", "open", "send frames"]);
    let main = git(&dir, &["rev-parse", "main"]);

    // Before any work the phase's tip is where it left the main line:
    // every file is there, and none has changed.
    let before = data(&dir, &["map"]);
    assert_eq!(before["base"], json!(main), "{before}");
    assert_eq!(before["tip"], json!(main), "{before}");
    assert_eq!(before["totals"]["changed"], 0, "{before}");
    assert_eq!(node(&before, "src/old.rs")["status"], "unchanged");
    assert_eq!(before["diffs"], json!({}), "nothing changed: {before}");
    assert_eq!(before["colours"], json!({}), "nothing drawn: {before}");

    work(&dir);
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    let doc = data(&dir, &["map"]);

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

    // The phase branch against where it left the main line, read from
    // git: the checkout is on main and has none of the work.
    assert_eq!(doc["phase"], "P-1");
    assert_eq!(doc["base"], json!(main));
    assert_eq!(doc["tip"], json!(tip));
    assert_eq!(doc["tip_ref"], "phase/P-1");
    assert!(!dir.join("src/net.rs").exists());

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
    let line = |path: &str| {
        let n = node(&doc, path);
        (
            n["status"].as_str().unwrap().to_owned(),
            n["added"].as_u64().unwrap(),
            n["removed"].as_u64().unwrap(),
        )
    };
    assert_eq!(line("src/wire.rs"), ("modified".to_owned(), 2, 1));
    assert_eq!(line("src/net.rs"), ("added".to_owned(), 5, 0));
    assert_eq!(line("src/old.rs"), ("deleted".to_owned(), 0, 1));
    assert_eq!(line("src/lib.rs"), ("modified".to_owned(), 1, 1));
    assert_eq!(line("src/store.rs"), ("unchanged".to_owned(), 0, 0));
    assert_eq!(line("docs/wire.md"), ("modified".to_owned(), 1, 0));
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
        "no node, edge or diff names a test file: {doc}"
    );

    // Diffs: each changed node's unified diff between base and tip, by
    // path. An unchanged file has none, and neither has a file that is
    // not a node, whatever the phase did to it.
    assert_eq!(
        keys(&doc["diffs"]),
        [
            "docs/wire.md",
            "src/lib.rs",
            "src/net.rs",
            "src/old.rs",
            "src/wire.rs"
        ]
    );
    let diff = |path: &str| doc["diffs"][path].as_str().unwrap().to_owned();
    // The whole text of one, less the line that carries blob ids: the
    // file header, the hunk header, then context, removed and added
    // lines, each marked in its first column.
    let wire = diff("src/wire.rs");
    let lines: Vec<&str> = wire.lines().filter(|l| !l.starts_with("index ")).collect();
    assert_eq!(
        lines,
        [
            "diff --git a/src/wire.rs b/src/wire.rs",
            "--- a/src/wire.rs",
            "+++ b/src/wire.rs",
            "@@ -1,2 +1,3 @@",
            " pub struct Frame;",
            "-// one",
            "+// two",
            "+// three",
        ]
    );
    assert!(wire.ends_with("+// three\n"), "{wire}");
    // An added file is all additions, a deleted one all removals.
    let net = diff("src/net.rs");
    assert!(
        net.contains(
            "\n--- /dev/null\n+++ b/src/net.rs\n@@ -0,0 +1,5 @@\n+use std::net::TcpStream;\n"
        ),
        "{net}"
    );
    let old = diff("src/old.rs");
    assert!(
        old.ends_with("\n--- a/src/old.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-pub fn gone() {}\n"),
        "{old}"
    );
    // Colours: the spans of the lines a diff draws, read from git on
    // each side. A removed line is numbered and coloured in the file at
    // the base, an added or kept one in the file at the tip.
    let wire = &doc["colours"]["src/wire.rs"];
    assert_eq!(keys(&wire["old"]), ["2"], "{wire}");
    assert_eq!(wire["old"]["2"], json!([[0, 6, "comment"]]), "// one");
    assert_eq!(keys(&wire["new"]), ["1", "2", "3"], "{wire}");
    assert_eq!(wire["new"]["2"], json!([[0, 6, "comment"]]), "// two");
    assert_eq!(wire["new"]["3"], json!([[0, 8, "comment"]]), "// three");
    let frame = wire["new"]["1"].as_array().unwrap();
    assert!(frame.contains(&json!([0, 3, "keyword"])), "pub: {frame:?}");
    // A deleted file has only its old side, an added one only its new.
    let gone = &doc["colours"]["src/old.rs"];
    assert_eq!(keys(&gone["old"]), ["1"], "{gone}");
    assert_eq!(gone["new"], json!({}), "{gone}");
    assert_eq!(doc["colours"]["src/net.rs"]["old"], json!({}));
    // Only files the document draws code of are coloured.
    for path in keys(&doc["colours"]) {
        assert!(doc["diffs"].get(path).is_some(), "{path} has no diff");
    }

    // A diff's marked lines are the node's numbers.
    for n in doc["nodes"].as_array().unwrap() {
        let path = n["path"].as_str().unwrap();
        let Some(text) = doc["diffs"][path].as_str() else {
            assert_eq!(n["status"], "unchanged", "{path} has no diff");
            continue;
        };
        // Past the file header and the one hunk header these small
        // files have, whose own text begins with the old range.
        let hunk = text.split_once("\n@@ ").expect("a hunk").1;
        let body = hunk.split_once('\n').expect("the hunk's lines").1;
        let count = |mark: char| body.lines().filter(|l| l.starts_with(mark)).count() as u64;
        assert_eq!(count('+'), n["added"].as_u64().unwrap(), "{path}");
        assert_eq!(count('-'), n["removed"].as_u64().unwrap(), "{path}");
    }

    // In text: the totals, then the changed files with their numbers.
    let text = ok(&dir, "person", &["map"]);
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
    // Each with its level, the highest first.
    let listed: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| ["low", "medium", "high"].contains(w))
        .collect();
    assert_eq!(listed, ["medium", "low", "low", "low", "low"], "{text}");
    assert!(!text.contains("src/store.rs"), "unchanged: {text}");
    assert!(text.contains("`ris map --html map.html`"), "{text}");

    // A seat reads the same map from its own place.
    let seat: Value = serde_json::from_str(&ok(&dir, "heron", &["--json", "map"])).unwrap();
    assert_eq!(seat["data"], doc);

    // Only the person's `ris map` at a terminal writes the page to its
    // fixed file and opens it. Here the output is captured, and a seat
    // is not the person: each gets the text form, and nothing is
    // written or opened.
    let seat_text = ok(&dir, "heron", &["map"]);
    assert_eq!(seat_text, text, "the same text form");
    assert!(!text.contains("opened it in the browser"), "{text}");
    assert!(
        !dir.join(".osiris/map.html").exists(),
        "no page was written"
    );
}

#[test]
fn an_auditor_s_judgement_of_a_file_stands_on_the_map_over_the_computed_level() {
    let dir = setup("risk");
    ok(&dir, "person", &["phase", "open", "send frames"]);
    work(&dir);
    let refused = |agent: &str, args: &[&str], want: &str| {
        let out = ris(&dir, agent, args);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success(), "ris {}: accepted", args.join(" "));
        assert!(err.contains(want), "{want} in {err}");
        err
    };
    let audit = |path: &'static str, level: &'static str, why: &'static str| {
        ["audit", "--file", path, "--risk", level, "--why", why]
    };
    let judge = audit("src/net.rs", "high", "opens a socket with no timeout");
    // A judgement is a file, a level and a reason, and is not a review
    // of an item.
    refused("wren", &["audit", "--file", "src/net.rs"], "--risk");
    refused("wren", &["audit", "--risk", "high"], "--file");
    refused("wren", &[&judge[..], &["--all"]].concat(), "cannot be used");

    // Only an auditor records one: not a seat that writes the change,
    // and not the person, whose reading the map is for.
    refused(
        "heron",
        &judge,
        "heron is a lead, and a lead does not record a risk judgement",
    );
    refused("person", &judge, "this command is an agent's");
    // Only of a file the phase changed and the map shows; the refusal
    // does not repeat what was typed.
    for path in [
        "src/store.rs",
        "README.md",
        "tests/net.rs",
        "src/nowhere.rs",
    ] {
        let err = refused(
            "wren",
            &audit(path, "high", "why"),
            "P-1 has no changed file on the map at that path",
        );
        assert!(!err.contains(path), "{err}");
    }
    assert!(
        node(&data(&dir, &["map"]), "src/net.rs")["risk"]["judged"].is_null(),
        "nothing refused was recorded"
    );

    let said = ok(&dir, "wren", &judge);
    assert!(said.contains("src/net.rs judged high by wren"), "{said}");
    let doc = data(&dir, &["map"]);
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
    // No other file's level moved.
    assert!(node(&doc, "src/wire.rs")["risk"]["judged"].is_null());
    assert_eq!(node(&doc, "docs/wire.md")["risk"]["level"], "medium");

    // In text it leads the list, with who judged it and why.
    let text = ok(&dir, "person", &["map"]);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[2].starts_with("  high "), "{text}");
    assert!(lines[2].contains("src/net.rs (added)"), "{text}");
    assert_eq!(
        lines[3].trim(),
        "judged high by wren: opens a socket with no timeout (computed: low)",
        "{text}"
    );

    // Recorded again, the later one stands, and a judgement may lower
    // a level as well as raise it.
    ok(
        &dir,
        "wren",
        &audit("src/net.rs", "medium", "the caller sets a deadline"),
    );
    ok(
        &dir,
        "wren",
        &audit("docs/wire.md", "low", "a sentence, no change of format"),
    );
    let doc = data(&dir, &["map"]);
    let net = &node(&doc, "src/net.rs")["risk"];
    assert_eq!(net["level"], "medium");
    assert_eq!(net["judged"]["why"], "the caller sets a deadline");
    let wire = &node(&doc, "docs/wire.md")["risk"];
    assert_eq!(
        (&wire["level"], &wire["computed"]["level"]),
        (&json!("low"), &json!("medium"))
    );

    // The page carries it, being the same document.
    let page = dir.join(".osiris/map.html");
    ok(&dir, "person", &["map", "--html", page.to_str().unwrap()]);
    let html = fs::read_to_string(&page).unwrap();
    assert!(html.contains("the caller sets a deadline"), "embedded");

    // The closed phase's map keeps its judgements, and with no phase
    // open there is no change set to judge.
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert_eq!(data(&dir, &["map"])["nodes"], doc["nodes"]);
    refused("wren", &judge, "no phase is open");
}

/// Inside a changed file of a language the map reads, its changed
/// functions and the lines that touch the outside, by the shipped
/// patterns and the project's own; any other language stays at file
/// level.
#[test]
fn a_changed_file_s_functions_and_marked_lines_are_on_the_map() {
    let dir = setup("functions");
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap() + "\n[map.effects.rust]\ndatabase = [\"crate::db\"]\n",
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "inside files"]);
    git(&dir, &["switch", "-q", "phase/P-1"]);
    write(
        &dir,
        "src/store.rs",
        "use std::fs;\n\nuse crate::wire::Frame;\n\npub fn save(_: Frame) {\n    \
         let _ = fs::read(\"frames\");\n    fs::write(\"frames\", b\"\").unwrap();\n}\n\n\
         pub fn wipe() {\n    std::process::Command::new(\"rm\").status().unwrap();\n    \
         crate::db::put();\n}\n\npub fn tidy() {\n    wipe();\n}\n",
    );
    write(
        &dir,
        "cmd/fetch.go",
        "package main\n\nimport \"net/http\"\n\nfunc fetch() {\n\thttp.Get(\"x\")\n}\n",
    );
    write(
        &dir,
        "src/app/core.clj",
        "(ns app.core\n  (:require [clojure.java.io :as io]))\n\n(defn load [p]\n  (slurp (io/file p)))\n",
    );
    write(
        &dir,
        "tools/x.py",
        "import os\n\ndef f():\n    os.remove(\"x\")\n",
    );
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "feat: inside files"]);
    git(&dir, &["switch", "-q", "main"]);

    let doc = data(&dir, &["map"]);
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

    // The list shows a file's marked lines under its reasons, and
    // under them the count of its functions one step from an effect.
    let text = ok(&dir, "person", &["map", "--list"]);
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
    // `--steps` names each, in place of the count.
    let text = ok(&dir, "person", &["map", "--list", "--steps"]);
    assert!(
        text.contains(
            "\n         line 12: database in wipe (low)\n         \
             tidy triggers database, process via wipe (src/store.rs)\n"
        ),
        "{text}"
    );
    assert!(!text.contains("one step from an effect"), "{text}");
    // It is the list's flag: alone it is refused.
    let alone = ris(&dir, "person", &["map", "--steps"]);
    assert!(!alone.status.success());
    assert!(
        String::from_utf8_lossy(&alone.stderr).contains("--list"),
        "{alone:?}"
    );
    // The page carries them, being the same document.
    let page = dir.join("map.html");
    ok(&dir, "person", &["map", "--html", page.to_str().unwrap()]);
    assert!(
        fs::read_to_string(&page)
            .unwrap()
            .contains("\"function\":\"wipe\"")
    );
}

/// `ris map --list`: the changed files ranked by risk, highest first,
/// each with its numbers and reasons, in the document's `ranked` order,
/// from the same document `--json` gives; it opens nothing.
#[test]
fn the_list_ranks_the_changed_files_by_risk_with_their_reasons() {
    let dir = setup("list");
    ok(&dir, "person", &["phase", "open", "send frames"]);
    work(&dir);
    ok(
        &dir,
        "wren",
        &[
            "audit",
            "--file",
            "src/net.rs",
            "--risk",
            "high",
            "--why",
            "opens a socket with no timeout",
        ],
    );
    let doc = data(&dir, &["map"]);

    // `ranked` is every changed node, once, the highest level first.
    let ranked: Vec<&str> = doc["ranked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    let mut changed: Vec<&str> = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["status"] != "unchanged")
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    let mut sorted = ranked.clone();
    sorted.sort();
    changed.sort();
    assert_eq!(sorted, changed, "{doc}");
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
    let text = ok(&dir, "person", &["map", "--list"]);
    assert!(
        text.starts_with("P-1: 5 of 6 source file(s) changed"),
        "{text}"
    );
    assert!(
        text.contains("\n2 test file(s) left off the map: 2 changed (+5 -0)\n"),
        "{text}"
    );
    assert!(!text.contains("tests/"), "{text}");
    let rows: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   ") && !l.starts_with("  next:"))
        .collect();
    let paths: Vec<&str> = rows
        .iter()
        .map(|r| {
            ranked
                .iter()
                .copied()
                .find(|p| r.contains(&format!(" {p}")))
                .unwrap_or_else(|| panic!("a ranked path in {r}"))
        })
        .collect();
    assert_eq!(paths, ranked, "{text}");
    assert!(rows[0].starts_with("  high "), "{text}");
    assert!(rows[0].contains("+"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().position(|l| *l == rows[0]).unwrap();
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
    assert_eq!(data(&dir, &["map", "--list"]), doc);
    // It writes and opens nothing, and is not a page of its own.
    assert!(!dir.join(".osiris/map.html").exists());
    let out = ris(&dir, "person", &["map", "--list", "--html", "x.html"]);
    assert!(!out.status.success());
    assert!(!dir.join("x.html").exists());

    // The default text follows the same order.
    let plain = ok(&dir, "person", &["map"]);
    let order: Vec<&str> = plain
        .lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   ") && !l.starts_with("  next:"))
        .map(|r| {
            ranked
                .iter()
                .copied()
                .find(|p| r.contains(&format!(" {p}")))
                .unwrap()
        })
        .collect();
    assert_eq!(order, ranked, "{plain}");
}

#[test]
fn a_binary_file_s_diff_is_one_line_and_bytes_that_are_not_utf8_are_replaced() {
    let dir = setup("bytes");
    ok(&dir, "person", &["phase", "open", "odd files"]);
    git(&dir, &["switch", "-q", "phase/P-1"]);
    // A contract that is binary (it holds a NUL, which is how git
    // tells), and a source file with a Latin-1 byte, which is not
    // UTF-8 and is still text to git.
    fs::write(dir.join("docs/blob.md"), [0x89, b'B', 0, 1, 2, b'\n']).unwrap();
    fs::write(
        dir.join("src/latin.rs"),
        [&b"// caf"[..], &[0xE9], &b"\npub fn f() {}\n"[..]].concat(),
    )
    .unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "feat: odd files"]);
    git(&dir, &["switch", "-q", "main"]);

    let doc = data(&dir, &["map"]);

    // Binary: a node with no line counts, whose diff is the file
    // header and git's one line, with no hunk.
    let blob = node(&doc, "docs/blob.md");
    assert_eq!(
        (&blob["status"], &blob["added"], &blob["removed"]),
        (&json!("added"), &json!(0), &json!(0))
    );
    let diff = doc["diffs"]["docs/blob.md"].as_str().unwrap();
    let lines: Vec<&str> = diff.lines().filter(|l| !l.starts_with("index ")).collect();
    assert_eq!(
        lines,
        [
            "diff --git a/docs/blob.md b/docs/blob.md",
            "new file mode 100644",
            "Binary files /dev/null and b/docs/blob.md differ",
        ]
    );
    assert!(!diff.contains("@@"), "no hunk: {diff}");

    // Not UTF-8: the file is a node with its numbers, and in its diff
    // the byte is the replacement character, the lines around it whole.
    let latin = node(&doc, "src/latin.rs");
    assert_eq!(
        (&latin["status"], &latin["added"], &latin["removed"]),
        (&json!("added"), &json!(2), &json!(0))
    );
    let diff = doc["diffs"]["src/latin.rs"].as_str().unwrap();
    assert!(
        diff.ends_with("@@ -0,0 +1,2 @@\n+// caf\u{FFFD}\n+pub fn f() {}\n"),
        "{diff}"
    );

    // The page embeds the same document, replaced byte and all.
    let page = dir.join(".osiris/map.html");
    ok(&dir, "person", &["map", "--html", page.to_str().unwrap()]);
    let html = fs::read_to_string(&page).unwrap();
    let open = "<script id=\"map-data\" type=\"application/json\">";
    let start = html.find(open).expect("the data element") + open.len();
    let end = start + html[start..].find("</script>").unwrap();
    let embedded: Value = serde_json::from_str(&html[start..end]).unwrap();
    assert_eq!(embedded, doc);
}

#[test]
fn the_page_embeds_the_document_and_a_closed_phase_keeps_its_map() {
    let dir = setup("page");
    ok(&dir, "person", &["phase", "open", "send frames"]);
    work(&dir);
    let doc = data(&dir, &["map"]);

    // One self-contained page: the document whole, d3 inlined, and
    // nothing fetched.
    let page = dir.join(".osiris/map.html");
    let out = ok(&dir, "person", &["map", "--html", page.to_str().unwrap()]);
    assert!(out.contains("wrote "), "{out}");
    // That file is where `ris map` with no flags puts the page, and git
    // ignores it: the checkout stays clean for the close below.
    assert_eq!(git(&dir, &["status", "--porcelain"]), "", "ignored");
    let html = fs::read_to_string(&page).unwrap();
    let open = "<script id=\"map-data\" type=\"application/json\">";
    let start = html.find(open).expect("the data element") + open.len();
    let end = start + html[start..].find("</script>").unwrap();
    let embedded: Value = serde_json::from_str(&html[start..end]).unwrap();
    assert_eq!(embedded, doc);
    // The diffs are in the embedded document, so the pane that shows
    // one draws it from the page alone.
    assert!(
        embedded["diffs"]["src/wire.rs"]
            .as_str()
            .is_some_and(|d| d.contains("\n-// one\n+// two\n")),
        "{embedded}"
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

    // Closing names the command, and the closed phase's map is read
    // from its closing merge: the same files with the same numbers.
    let closed = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        closed.contains(
            "P-1's change set stays readable: `ris map P-1`, or `ris map P-1 --html <file>`"
        ),
        "{closed}"
    );
    assert!(
        git(&dir, &["branch", "--list", "phase/P-1"]).is_empty(),
        "the phase branch is gone"
    );
    let after = data(&dir, &["map"]);
    assert_eq!(after["phase"], "P-1");
    assert_eq!(after["tip_ref"], "the closing merge of P-1 on main");
    assert_eq!(after["tip"], json!(git(&dir, &["rev-parse", "main"])));
    assert_eq!(after["base"], doc["base"]);
    assert_eq!(after["nodes"], doc["nodes"]);
    assert_eq!(after["edges"], doc["edges"]);
    assert_eq!(after["diffs"], doc["diffs"]);
    assert_eq!(data(&dir, &["map", "P-1"]), after);

    // A phase that does not exist is said to be so.
    let none = ris(&dir, "person", &["map", "P-7"]);
    assert_eq!(none.status.code(), Some(1), "{none:?}");
    assert!(
        String::from_utf8_lossy(&none.stderr).contains("no phase P-7"),
        "{none:?}"
    );
}
