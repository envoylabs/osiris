//! The Backlog view's document, built from a real project's log: the
//! items with no phase or tagged for a phase not yet open, grouped by
//! that phase and drawn as the summary's tree, with the retired and
//! superseded ones left out; and the whole fits `page.backlog` of the
//! committed schema with every object closed.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

/// A git repository with a project in it, in a directory of the test's
/// own named in its canonical form.
struct Scratch {
    repo: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("ris-backlog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("repo")).unwrap();
        let s = Self {
            repo: fs::canonicalize(&base).unwrap().join("repo"),
        };
        let git = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&s.repo)
            .envs(common::GIT_IDENTITY)
            .output()
            .unwrap();
        assert!(git.status.success(), "git init");
        s.ok(&["init", "--local"]);
        fs::write(
            s.repo.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\ndocs_item = false\nphase_branches = false\n\
             [agents.heron]\nrole = \"lead\"\n",
        )
        .unwrap();
        s
    }

    /// `ris <args>` as the person, which must succeed.
    fn ok(&self, args: &[&str]) {
        let out = Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(args)
            .current_dir(&self.repo)
            .envs(common::GIT_IDENTITY)
            .env_remove("RIS_ROOT")
            .env_remove("RIS_SEAT")
            .env("RIS_AGENT", "person")
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// The document as the library builds it, built at the time 7.
    fn backlog(&self) -> Value {
        let p = ris::project::Project::open(&self.repo).unwrap();
        let doc = ris::render::backlog(&p.load().unwrap(), 7);
        let doc = serde_json::to_value(doc).unwrap();
        common::validate_page("backlog", &doc);
        doc
    }
}

/// The ids of the items a document lists, in its order.
fn listed(doc: &Value) -> Vec<String> {
    doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_document_lists_the_items_outside_the_open_phase() {
    let s = Scratch::new("listed");
    s.ok(&["phase", "open", "the work now"]);
    s.ok(&["item", "add", "In the open phase."]);
    s.ok(&["item", "add", "--phase", "none", "First. Then more."]);
    s.ok(&[
        "item",
        "add",
        "--phase",
        "none",
        "--depends",
        "I-2",
        "After I-2.",
    ]);
    s.ok(&["item", "add", "--phase", "P-3", "For the phase after next."]);
    s.ok(&["item", "add", "--phase", "P-2", "For the next phase."]);
    s.ok(&["item", "add", "--phase", "none", "Not to be built."]);
    s.ok(&["item", "retire", "I-6", "--reason", "not wanted"]);
    s.ok(&["item", "add", "--phase", "none", "Replaced."]);
    s.ok(&["item", "add", "--phase", "none", "The replacement."]);
    s.ok(&["item", "supersede", "I-7", "--by", "I-8"]);

    let doc = s.backlog();
    // Each once, in id order: not the open phase's, the retired or the
    // superseded.
    assert_eq!(listed(&doc), ["I-2", "I-3", "I-4", "I-5", "I-8"]);
    assert_eq!(doc["open"], "P-1");
    assert_eq!(
        doc["line"],
        "5 item(s) outside the open phase, P-1: 2 tagged for a phase not yet open, 3 in no phase"
    );
    assert_eq!(doc["built_at"], 7);
    assert_eq!(doc["look_error"], Value::Null);

    // The later phases in order, then the items with none, I-3 drawn
    // under the item it waits on.
    let line = |id: &str, branch: &str| json!({"id": id, "branch": branch, "above": false});
    assert_eq!(
        doc["groups"],
        json!([
            {"phase": "P-2", "lines": [line("I-5", "")]},
            {"phase": "P-3", "lines": [line("I-4", "")]},
            {"phase": null, "lines": [line("I-2", ""), line("I-3", "└── "), line("I-8", "")]}
        ])
    );

    // What a row shows and what it opens to.
    let item = |id: &str| {
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        item("I-2"),
        json!({
            "id": "I-2", "phase": null, "goal_start": "First.", "goal": "First. Then more.",
            "state": "ready", "waits_on": [], "depends_on": [],
            "bring_in": "ris item bring-in I-2"
        })
    );
    let waiting = item("I-3");
    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["waits_on"], json!(["I-2"]));
    assert_eq!(waiting["depends_on"], json!(["I-2"]));
    assert_eq!(item("I-5")["phase"], "P-2");
}

/// With no phase open, the items tagged for the next phase are listed
/// with the rest, and none can be brought in.
#[test]
fn with_no_phase_open_the_next_phase_s_items_are_listed_and_none_is_brought_in() {
    let s = Scratch::new("none-open");
    s.ok(&["item", "add", "--phase", "P-1", "For the first phase."]);
    s.ok(&["item", "add", "In no phase."]);
    let doc = s.backlog();
    assert_eq!(doc["open"], Value::Null);
    assert_eq!(listed(&doc), ["I-1", "I-2"]);
    assert_eq!(
        doc["line"],
        "2 item(s) with no phase open: 1 tagged for a phase not yet open, 1 in no phase"
    );
    assert!(
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["bring_in"].is_null())
    );
    let phases: Vec<Value> = doc["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["phase"].clone())
        .collect();
    assert_eq!(phases, [json!("P-1"), Value::Null]);

    // Nothing outside a phase: no groups, and the line says so.
    let s = Scratch::new("empty");
    let doc = s.backlog();
    assert_eq!(doc["line"], "no items with no phase open");
    assert_eq!(doc["groups"], json!([]));
}
