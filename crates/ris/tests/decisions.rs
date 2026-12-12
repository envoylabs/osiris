//! The Decisions view's document, built from a real project's log:
//! every decision taken, the newest first, each as `ris eli5 --json`
//! gives it and when it was taken, the open ones left out; and the whole
//! fits `page.decisions` of the committed schema with every object
//! closed.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ris_core::command::{Command as Run, apply, seal};
use ris_core::event::{Event, Salt};
use ris_core::ids::Actor;
use ris_core::primitives::DecisionClass;
use ris_core::store::Store;
use serde_json::{Value, json};

/// A git repository with a project in it, in a directory of the test's
/// own named in its canonical form, with one lead seat.
struct Scratch {
    repo: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("ris-decisions-{name}-{}", std::process::id()));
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
        s.ok(None, &["init", "--local"]);
        fs::write(
            s.repo.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\ndocs_item = false\nphase_branches = false\n\
             [agents.heron]\nrole = \"lead\"\n",
        )
        .unwrap();
        s
    }

    /// `ris <args>` as `agent`, or the person with none.
    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(args)
            .current_dir(&self.repo)
            .envs(common::GIT_IDENTITY)
            .env_remove("RIS_ROOT")
            .env_remove("RIS_SEAT")
            .env("RIS_AGENT", agent.unwrap_or("person"))
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    }

    /// As `ris`, which must succeed.
    fn ok(&self, agent: Option<&str>, args: &[&str]) {
        let out = self.ris(agent, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// `ris --json <args>` as the person: its data.
    fn json(&self, args: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(args);
        let out = self.ris(None, &all);
        assert!(out.status.success(), "ris {}", all.join(" "));
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["data"].clone()
    }

    /// A mechanical decision raised and taken by the person, recorded
    /// with its text removed from the log, as a removal leaves it: the
    /// events sealed whole, then stripped of their text, and appended.
    fn decided_and_removed(&self) {
        let p = ris::project::Project::open(&self.repo).unwrap();
        let state = p.load().unwrap().state;
        let text = |field: &str, raw: &str| p.text(field, raw).unwrap();
        let effects = apply(
            &state,
            &Run::DecisionRaise {
                by: Actor::Person,
                about: None,
                class: DecisionClass::Mechanical,
                question: text("question", "A question now removed."),
                options: vec![text("option", "one"), text("option", "two")],
                recommended: 0,
                rationale: text("rationale", "A reason now removed."),
            },
        )
        .unwrap();
        // When it was taken: now, as the log's times are kept.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let mut n = 0;
        let events: Vec<Event> = seal(&state, effects, now, || {
            n += 1;
            Salt([n; 16])
        })
        .into_iter()
        .map(Event::redacted)
        .collect();
        let path = self.repo.join(".osiris/store.sqlite");
        let mut store = ris_store_sqlite::SqliteStore::open(&path).unwrap();
        store.append(&events).unwrap();
    }

    /// The document as the library builds it, built at the time 7.
    fn decisions(&self) -> Value {
        let p = ris::project::Project::open(&self.repo).unwrap();
        let doc = ris::render::decisions(&p.load().unwrap(), 7);
        let doc = serde_json::to_value(doc).unwrap();
        common::validate_page("decisions", &doc);
        doc
    }
}

#[test]
fn the_document_holds_every_decision_taken_with_its_case() {
    let s = Scratch::new("taken");
    let heron = Some("heron");
    s.ok(None, &["phase", "open", "the work now"]);
    s.ok(None, &["item", "add", "The work."]);
    s.ok(heron, &["claim", "I-1"]);
    // D-1: mechanical, taken as it is raised.
    s.ok(
        heron,
        &[
            "decision",
            "raise",
            "--about",
            "I-1",
            "--question",
            "Which name?",
            "--option",
            "short",
            "--option",
            "long",
            "--rationale",
            "Short reads better.",
        ],
    );
    // D-2: substantive, with a case attached, then taken by the person.
    s.ok(
        heron,
        &[
            "decision",
            "raise",
            "--substantive",
            "--about",
            "I-1",
            "--question",
            "Which store?",
            "--option",
            "files",
            "--option",
            "a database",
        ],
    );
    s.ok(
        heron,
        &[
            "decision",
            "explain",
            "D-2",
            "--summary",
            "Where the work is kept.",
            "--pro",
            "0: simple",
            "--con",
            "1: a dependency",
            "--why",
            "Simple is enough.",
        ],
    );
    // D-3: answered outside its options.
    s.ok(
        None,
        &[
            "decision",
            "raise",
            "--substantive",
            "--question",
            "Which colour?",
            "--option",
            "red",
            "--option",
            "blue",
        ],
    );
    s.ok(
        None,
        &[
            "decide",
            "D-2",
            "--choose",
            "1",
            "--rationale",
            "It will grow.",
        ],
    );
    s.ok(
        None,
        &[
            "decide",
            "D-3",
            "--other",
            "green",
            "--rationale",
            "Neither fits.",
        ],
    );
    // D-4: taken, its text removed from the log.
    s.decided_and_removed();
    // D-5: still open, which the document leaves out.
    s.ok(
        None,
        &[
            "decision",
            "raise",
            "--substantive",
            "--question",
            "Not yet?",
            "--option",
            "yes",
            "--option",
            "no",
        ],
    );

    let doc = s.decisions();
    assert_eq!(
        doc["line"],
        "4 decision(s) taken, the newest first: 2 substantive, 2 mechanical"
    );
    assert_eq!(doc["built_at"], 7);
    assert_eq!(doc["look_error"], Value::Null);
    let taken = doc["decisions"].as_array().unwrap();
    let ids: Vec<&str> = taken
        .iter()
        .map(|t| t["decision"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["D-4", "D-3", "D-2", "D-1"]);

    // Each is what `ris eli5` gives of it, and says when it was taken.
    for t in taken {
        let id = t["decision"]["id"].as_str().unwrap();
        let case = s.json(&["eli5", id]);
        assert_eq!(t["decision"], case["decision"], "{id}");
        assert_eq!(t["explanation"], case["explanation"], "{id}");
        assert!(t["taken_at"].as_u64() > Some(0), "{id}");
    }
    let by_id = |id: &str| taken.iter().find(|t| t["decision"]["id"] == id).unwrap();
    assert_eq!(
        by_id("D-2")["explanation"]["summary"],
        "Where the work is kept."
    );
    assert_eq!(by_id("D-2")["decision"]["chosen"], 1);
    assert_eq!(by_id("D-3")["decision"]["other"], "green");
    assert_eq!(by_id("D-1")["explanation"], Value::Null);
    let removed = &by_id("D-4")["decision"];
    assert_eq!(removed["question"], "[text removed]");
    assert_eq!(
        removed["options"],
        json!(["[text removed]", "[text removed]"])
    );
    assert_eq!(removed["rationale"], "[text removed]");
}

impl Scratch {
    /// A mechanical decision raised, and so taken, by the person.
    fn mechanical(&self, question: &str) {
        self.ok(
            None,
            &[
                "decision",
                "raise",
                "--question",
                question,
                "--option",
                "one",
                "--option",
                "two",
                "--rationale",
                "One is enough.",
            ],
        );
    }
}

/// Each decision carries the phase open when it was taken, and none
/// when none was; the document lists every phase the log has, the
/// newest first, one in which nothing was decided as well.
#[test]
fn each_decision_carries_the_phase_open_when_it_was_taken() {
    let s = Scratch::new("phases");
    // Closing a phase reads the repository's head: give it one.
    let git = Command::new("git")
        .args(["commit", "-q", "--allow-empty", "-m", "start"])
        .current_dir(&s.repo)
        .envs(common::GIT_IDENTITY)
        .output()
        .unwrap();
    assert!(git.status.success(), "git commit");
    s.mechanical("Before any phase?");
    s.ok(None, &["phase", "open", "the first work"]);
    s.mechanical("In the first?");
    s.ok(None, &["phase", "close", "--unreviewed"]);
    s.mechanical("Between the two?");
    s.ok(None, &["phase", "open", "the second work"]);
    s.mechanical("In the second?");
    s.ok(None, &["phase", "close", "--unreviewed"]);
    s.ok(None, &["phase", "open", "the third work"]);

    let doc = s.decisions();
    let phases: Vec<(&Value, &Value)> = doc["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (&t["decision"]["id"], &t["phase"]))
        .collect();
    assert_eq!(
        phases,
        [
            (&json!("D-4"), &json!("P-2")),
            (&json!("D-3"), &Value::Null),
            (&json!("D-2"), &json!("P-1")),
            (&json!("D-1"), &Value::Null),
        ]
    );
    let heads: Vec<(&Value, &Value, &Value)> = doc["phases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (&p["id"], &p["goal"], &p["state"]))
        .collect();
    assert_eq!(
        heads,
        [
            (&json!("P-3"), &json!("the third work"), &json!("open")),
            (&json!("P-2"), &json!("the second work"), &json!("closed")),
            (&json!("P-1"), &json!("the first work"), &json!("closed")),
        ]
    );
}

#[test]
fn with_nothing_taken_the_document_says_so() {
    let s = Scratch::new("none");
    s.ok(
        None,
        &[
            "decision",
            "raise",
            "--substantive",
            "--question",
            "Open still?",
            "--option",
            "yes",
            "--option",
            "no",
        ],
    );
    let doc = s.decisions();
    assert_eq!(doc["line"], "no decisions taken yet");
    assert_eq!(doc["decisions"], json!([]));
}
