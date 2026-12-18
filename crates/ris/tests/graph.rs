//! The graph on `ris summary`: every edge of the work in motion is
//! drawn exactly once, hard and soft edges are told apart, and lines
//! fit the width.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::common;
use common::ris;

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

fn raise_substantive(dir: &Path, about: &str) {
    ok(
        dir,
        "heron",
        &[
            "decision",
            "raise",
            "--substantive",
            "--about",
            about,
            "--question",
            "which way",
            "--option",
            "a",
            "--option",
            "b",
        ],
    );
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

/// Read the drawing back into `(parent, child, kind)` edges, using the
/// indentation: a child sits four columns right of its parent.
fn edges_drawn(text: &str) -> Vec<(String, String, String)> {
    let section = picture(text);
    let mut stack: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for line in section.lines().filter(|l| !l.trim().is_empty()) {
        let chars: Vec<char> = line.chars().collect();
        let Some(start) = chars
            .iter()
            .position(|c| *c == 'I' || *c == 'D')
            .filter(|&p| chars.get(p + 1) == Some(&'-'))
        else {
            continue;
        };
        let id: String = chars[start..]
            .iter()
            .take_while(|c| !c.is_whitespace())
            .collect();
        let depth = start / 4;
        stack.truncate(depth);
        if depth > 0 {
            let kind = match chars[start - 3] {
                '╌' => "informs",
                '┈' => "reworks",
                _ => "blocks",
            };
            out.push((stack[depth - 1].clone(), id.clone(), kind.to_owned()));
        }
        stack.push(id);
    }
    out
}

#[test]
fn every_edge_is_drawn_once_and_matches_the_json() {
    let dir = std::env::temp_dir().join(format!("ris-graph-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "graph"]);
    let long = "a goal long enough that its line is cut at the edge of the screen ".repeat(2);
    ok(&dir, "person", &["item", "add", &long]);
    ok(
        &dir,
        "person",
        &["item", "add", "second", "--depends", "I-1"],
    );
    ok(
        &dir,
        "person",
        &[
            "item",
            "add",
            "third",
            "--depends",
            "I-1",
            "--depends",
            "I-2",
        ],
    );
    ok(&dir, "person", &["item", "add", "to be replaced"]);
    ok(&dir, "person", &["item", "add", "the replacement"]);
    ok(&dir, "person", &["item", "add", "alone"]);
    // D-1 blocks I-1; D-2 blocked I-4, which I-5 replaced: it informs I-5.
    ok(&dir, "heron", &["claim", "I-1"]);
    raise_substantive(&dir, "I-1");
    ok(&dir, "heron", &["claim", "I-4"]);
    raise_substantive(&dir, "I-4");
    ok(&dir, "person", &["item", "supersede", "I-4", "--by", "I-5"]);

    let text = ok(&dir, "person", &["summary"]);
    let mut drawn = edges_drawn(&text);
    let out = ris(&dir, "person", &["--json", "summary"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut want: Vec<(String, String, String)> = v["data"]["graph"]["edges"]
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
        .collect();
    let unique: BTreeSet<_> = drawn.iter().cloned().collect();
    assert_eq!(unique.len(), drawn.len(), "an edge drawn twice:\n{text}");
    drawn.sort();
    want.sort();
    assert_eq!(drawn, want, "{text}");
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
    assert_eq!(v["data"]["graph"]["unlinked"], 1, "I-6 has no links");
    // The phase's picture draws an item with no links as well, and
    // leaves out the item that was replaced.
    let section = picture(&text);
    assert!(section.lines().any(|l| l == "I-6  ready  alone"), "{text}");
    assert!(!section.contains("I-4"), "{text}");
    let nodes: Vec<&str> = v["data"]["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        nodes,
        ["D-1", "D-2", "I-1", "I-2", "I-3", "I-5", "I-6"],
        "{v}"
    );
    // Every phase's graph counts the unlinked instead of drawing them.
    let all = ok(&dir, "person", &["summary", "--all"]);
    assert!(all.contains("1 open decision(s) and unmerged item(s) have no links"));
    assert!(!all.contains("I-6  ready  alone"), "{all}");
    for line in section.lines() {
        assert!(line.chars().count() <= 80, "too wide: {line}");
    }
    assert!(text.contains('…'), "the long goal is cut");
}

/// A supersede that would make the replacement wait on itself is
/// refused, so the graph never holds a cycle: directly (I-2 depends on
/// I-1, which it would replace) and through another item (I-3 depends
/// on I-2, which depends on I-1).
#[test]
fn a_supersede_that_closes_a_cycle_is_refused() {
    let dir = std::env::temp_dir().join(format!("ris-graph-cycle-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "cycles"]);
    ok(&dir, "person", &["item", "add", "first"]);
    ok(
        &dir,
        "person",
        &["item", "add", "second", "--depends", "I-1"],
    );
    ok(
        &dir,
        "person",
        &["item", "add", "third", "--depends", "I-2"],
    );
    ok(&dir, "person", &["item", "add", "unrelated"]);
    for by in ["I-2", "I-3"] {
        let out = ris(&dir, "person", &["item", "supersede", "I-1", "--by", by]);
        assert_eq!(out.status.code(), Some(2), "supersede I-1 by {by}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(&format!("{by} cannot replace I-1")), "{err}");
    }
    // A replacement outside the chain is still accepted.
    ok(&dir, "person", &["item", "supersede", "I-1", "--by", "I-4"]);
    let ready = ok(&dir, "heron", &["ready"]);
    assert!(ready.contains("I-4"), "{ready}");
    let text = ok(&dir, "person", &["summary"]);
    assert!(text.contains("I-2  waiting"), "{text}");
}

/// An item with an unmerged dependency is `waiting` everywhere the
/// person reads it: the graph, the report's lines and counts, and
/// `ris show`, matching `ris ready`, which leaves it out. The JSON
/// keeps its stored state and adds the dependencies it waits on.
#[test]
fn a_waiting_item_has_one_state_on_every_screen() {
    let dir = std::env::temp_dir().join(format!("ris-graph-waiting-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "waiting"]);
    ok(&dir, "person", &["item", "add", "first"]);
    ok(
        &dir,
        "person",
        &["item", "add", "second", "--depends", "I-1"],
    );

    let ready = ok(&dir, "heron", &["ready"]);
    assert!(!ready.contains("I-2"), "{ready}");
    let text = ok(&dir, "person", &["summary"]);
    assert!(text.contains("items: 1 ready, 1 waiting"), "{text}");
    assert!(picture(&text).contains("I-2  waiting"), "{text}");
    let report = ok(&dir, "person", &["report"]);
    assert!(report.contains("items: 1 ready, 1 waiting"), "{report}");
    let line = report.lines().find(|l| l.contains("I-2")).unwrap();
    assert!(line.contains("waiting"), "{report}");
    assert!(!line.contains("ready"), "{report}");
    let all = ok(&dir, "person", &["summary", "--all"]);
    let report_in_summary = all.split("== report ==").nth(1).unwrap();
    let line = report_in_summary
        .lines()
        .find(|l| l.contains("I-2"))
        .unwrap();
    assert!(line.contains("waiting"), "{all}");
    assert!(ok(&dir, "person", &["show", "I-2"]).starts_with("I-2 waiting"));

    let out = ris(&dir, "person", &["--json", "report"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let item = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "I-2")
        .unwrap()
        .clone();
    assert_eq!(item["state"], "ready", "the stored state is unchanged");
    assert_eq!(item["waiting_on"], serde_json::json!(["I-1"]));
}
