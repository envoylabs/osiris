//! The progress page's document, built from a real project's log: each
//! part `ris summary --json` or the person's `ris inbox --json` also
//! carries is the same there, the rest says what happened, and the
//! whole fits `page.progress` of the committed schema with every object
//! closed. A stand-in agent program on PATH lets a seat start and stop.
//! And `ris ui`, which shows it in the window on the work, refuses a
//! seat, refuses a second window while one is open, and in a ris built
//! without a window refuses the person; no test opens one.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// An agent that stops as soon as it starts.
const AGENT: &str = "#!/bin/sh\nexit 0\n";

/// A git repository with a project in it, in a directory of the test's
/// own named in its canonical form, and a stand-in agent beside it.
struct Scratch {
    base: PathBuf,
    repo: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("ris-progress-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("repo")).unwrap();
        fs::create_dir_all(base.join("bin")).unwrap();
        let base = fs::canonicalize(&base).unwrap();
        let fake = base.join("bin/fake-agent");
        fs::write(&fake, AGENT).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let s = Self {
            repo: base.join("repo"),
            base,
        };
        s.git(&["init", "-q", "-b", "main"]);
        fs::write(s.repo.join("README"), "base\n").unwrap();
        s.git(&["add", "-A"]);
        s.git(&["commit", "-q", "-m", "base"]);
        s.ok(None, &["init", "--local"]);
        fs::write(
            s.repo.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\ndocs_item = false\nphase_branches = false\n\
             [runner]\nprogram = \"fake-agent\"\npreflight = false\n\
             [agents.heron]\nrole = \"lead\"\n[agents.rook]\nrole = \"builder\"\n\
             [agents.wren]\nrole = \"auditor\"\n",
        )
        .unwrap();
        s
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.repo)
            .envs(common::GIT_IDENTITY)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {}", args.join(" "));
    }

    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.base.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(args)
            .current_dir(&self.repo)
            .envs(common::GIT_IDENTITY)
            .env_remove("RIS_ROOT")
            .env("RIS_AGENT", agent.unwrap_or("person"))
            .env("NO_COLOR", "1")
            .env("PATH", path)
            .output()
            .unwrap()
    }

    fn ok(&self, agent: Option<&str>, args: &[&str]) {
        let out = self.ris(agent, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A check that fails: exit status 3.
    fn check_fails(&self, agent: Option<&str>, args: &[&str]) {
        let out = self.ris(agent, args);
        assert_eq!(out.status.code(), Some(3), "ris {}", args.join(" "));
    }

    /// `ris --json <args>` as the person: its data.
    fn json(&self, args: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(args);
        let out = self.ris(None, &all);
        assert!(out.status.success(), "ris {}", all.join(" "));
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["data"].clone()
    }

    /// The document as the library builds it, given what `ris summary`
    /// is given. No stand-in agent is left running when this is read,
    /// so no seat's run is alive.
    fn progress(&self) -> Value {
        let p = ris::project::Project::open(&self.repo).unwrap();
        let l = p.load().unwrap();
        let seats = ris::status::summary_seats(&p, &l, &|_| false);
        let reviewed = ris::review::stands(&l, ris::review::tip(&p, &l).as_ref());
        let doc = ris::render::progress(&l, &[], seats, reviewed, 0);
        serde_json::to_value(doc).unwrap()
    }
}

/// The ids of a list of records, by `key`.
fn ids(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v[key].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_document_carries_the_phase_its_items_seats_decisions_checks_and_events() {
    let s = Scratch::new("phase");
    let (heron, rook, wren) = (Some("heron"), Some("rook"), Some("wren"));
    fs::write(
        s.repo.join(".osiris/checks.toml"),
        "[checks.fixed]\ncommand = \"test -f fixed\"\n[checks.bad]\ncommand = \"false\"\n",
    )
    .unwrap();
    s.ok(None, &["phase", "open", "show the progress"]);
    let long = "a goal with no full stop that runs on and on ".repeat(4);
    for (goal, check) in [
        ("The work. With more said after it.", "fixed"),
        (long.trim(), ""),
        ("cannot pass", "bad"),
    ] {
        let mut args = vec!["item", "add", goal];
        args.extend(match check {
            "" => vec!["--no-checks"],
            c => vec!["--check", c],
        });
        s.ok(None, &args);
    }
    s.ok(
        None,
        &[
            "item",
            "add",
            "after I-3",
            "--depends",
            "I-3",
            "--no-checks",
        ],
    );
    s.ok(None, &["item", "add", "not wanted", "--no-checks"]);
    s.ok(None, &["item", "retire", "I-5", "--reason", "not wanted"]);

    // A failed run on each of I-1 and I-3; I-2 set aside on a decision;
    // a mechanical decision, taken as it is raised.
    s.ok(heron, &["claim", "I-1"]);
    s.check_fails(heron, &["done", "I-1"]);
    s.ok(heron, &["claim", "I-3"]);
    s.check_fails(heron, &["done", "I-3"]);
    s.ok(rook, &["claim", "I-2"]);
    let raise = |agent, about: &str, class: &[&str]| {
        let mut args = vec![
            "decision",
            "raise",
            "--about",
            about,
            "--question",
            "which?",
            "--option",
            "a",
            "--option",
            "b",
            "--recommend",
            "0",
            "--rationale",
            "a is simpler",
        ];
        args.extend_from_slice(class);
        s.ok(agent, &args);
    };
    raise(rook, "I-2", &["--substantive"]);
    raise(heron, "I-3", &[]);

    // I-1's check passes once fixed, and I-1 merges; a merge runs every
    // declared check, so the one that cannot pass goes first.
    fs::write(s.repo.join("fixed"), "").unwrap();
    s.git(&["add", "-A"]);
    s.git(&[
        "commit",
        "-q",
        "-m",
        "feat: the work",
        "-m",
        "Item: I-1\nAgent: heron",
    ]);
    s.ok(heron, &["done", "I-1"]);
    fs::write(
        s.repo.join(".osiris/checks.toml"),
        "[checks.fixed]\ncommand = \"test -f fixed\"\n",
    )
    .unwrap();
    s.ok(heron, &["merge", "I-1"]);
    s.ok(wren, &["audit", "I-1"]);
    s.ok(
        wren,
        &[
            "send", "heron", "--kind", "finding", "--about", "I-1", "a nit",
        ],
    );
    s.ok(None, &["seat", "start", "wren", "--quiet"]);

    let doc = s.progress();
    common::validate_page("progress", &doc);

    // What the summary and the person's inbox carry too is the same.
    let summary = s.json(&["summary"]);
    for key in ["phase_state", "seats", "graph"] {
        assert_eq!(doc[key], summary[key], "{key}");
    }
    assert_eq!(doc["decisions"], s.json(&["inbox"])["decisions"]);
    assert_eq!(ids(&doc["decisions"], "id"), ["D-1"]);
    assert_eq!(doc["phase"]["id"], "P-1");
    assert_eq!(doc["phase"]["goal"], "show the progress");
    assert_eq!(doc["next_phase"], Value::Null);

    // The retired item is left out; each other one says where it is.
    let items = &doc["items"];
    assert_eq!(ids(items, "id"), ["I-1", "I-2", "I-3", "I-4"]);
    let row = |n: usize| {
        let i = &items[n];
        json!([i["state"], i["seat"], i["waits_on"], i["audited_by"]])
    };
    assert_eq!(row(0), json!(["merged", "heron", [], ["wren"]]));
    assert_eq!(row(1), json!(["blocked", null, ["D-1"], []]));
    assert_eq!(row(2), json!(["claimed", "heron", [], []]));
    assert_eq!(row(3), json!(["waiting", null, ["I-3"], []]));
    assert_eq!(items[0]["goal_start"], "The work.");
    let cut = items[1]["goal_start"].as_str().unwrap();
    assert_eq!(cut.chars().count(), ris::render::GOAL_START);
    assert!(cut.ends_with('…') && long.starts_with(cut.trim_end_matches('…')));

    // Failed runs, newest first: I-1's has passed since, I-3's has not.
    let failed = &doc["failed_checks"];
    assert_eq!(
        json!([
            [
                failed[0]["item"],
                failed[0]["check"],
                failed[0]["passed_since"]
            ],
            [
                failed[1]["item"],
                failed[1]["check"],
                failed[1]["passed_since"]
            ],
        ]),
        json!([["I-3", "bad", false], ["I-1", "fixed", true]])
    );
    assert_eq!(failed.as_array().unwrap().len(), 2);
    assert!(failed[0]["at"].as_u64().unwrap() >= failed[1]["at"].as_u64().unwrap());

    // The events the page lists, newest first, each in words.
    let events = doc["events"].as_array().unwrap();
    let lines: Vec<&str> = events.iter().map(|e| e["line"].as_str().unwrap()).collect();
    assert_eq!(
        lines,
        [
            "wren stopped",
            "wren started",
            "wren sent heron a finding about I-1",
            "heron merged I-1",
            "heron took D-2: option 0",
            "heron raised D-2 (mechanical) about I-3",
            "rook raised D-1 (substantive) about I-2",
            "rook claimed I-2",
            "heron claimed I-3",
            "heron claimed I-1",
        ]
    );
    assert_eq!(
        ids(&doc["events"], "kind"),
        [
            "seat_stopped",
            "seat_started",
            "finding",
            "merge",
            "decision_taken",
            "decision_raised",
            "decision_raised",
            "claim",
            "claim",
            "claim",
        ]
    );
    for pair in events.windows(2) {
        assert!(pair[0]["seq"].as_u64() > pair[1]["seq"].as_u64());
        assert!(pair[0]["at"].as_u64() >= pair[1]["at"].as_u64());
    }
    assert!(events.iter().all(|e| e["at"].as_u64() > Some(0)));
    assert_eq!(events[4]["decision"], "D-2");
    assert_eq!(events[4]["item"], "I-3");
    assert_eq!(events[4]["by"], json!({"kind": "agent", "seat": "heron"}));
}

#[test]
fn with_no_phase_open_the_document_says_so_and_what_is_tagged_for_the_next() {
    let s = Scratch::new("none");
    s.ok(None, &["item", "add", "--phase", "P-1", "the first work"]);
    s.ok(None, &["item", "add", "in the backlog"]);

    let doc = s.progress();
    common::validate_page("progress", &doc);
    let summary = s.json(&["summary"]);
    for key in ["phase_state", "next_phase", "seats", "graph"] {
        assert_eq!(doc[key], summary[key], "{key}");
    }
    assert_eq!(doc["phase"], Value::Null);
    assert_eq!(doc["phase_state"], Value::Null);
    assert_eq!(doc["next_phase"]["phase"], "P-1");
    assert_eq!(ids(&doc["next_phase"]["items"], "id"), ["I-1"]);
    assert_eq!(doc["items"], json!([]));
    assert_eq!(doc["failed_checks"], json!([]));
    assert_eq!(doc["events"], json!([]));
}

#[test]
fn the_document_carries_only_the_latest_events() {
    let s = Scratch::new("latest");
    s.ok(None, &["phase", "open", "many claims"]);
    s.ok(
        None,
        &["item", "add", "claimed again and again", "--no-checks"],
    );
    let claims = ris::render::PROGRESS_EVENTS + 2;
    for _ in 0..claims {
        s.ok(Some("heron"), &["claim", "I-1"]);
        s.ok(Some("heron"), &["release", "I-1"]);
    }
    let doc = s.progress();
    let events = doc["events"].as_array().unwrap();
    assert_eq!(events.len(), ris::render::PROGRESS_EVENTS);
    // The newest is first: the log's last claim, with only its release
    // after it.
    let p = ris::project::Project::open(&s.repo).unwrap();
    let last = p.load().unwrap().log.len() as u64;
    assert_eq!(events[0]["seq"].as_u64(), Some(last - 1));
}

/// The first line of what a refused command said.
fn refusal(out: &Output) -> String {
    assert!(!out.status.success(), "it was not refused");
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .next()
        .unwrap_or("")
        .to_owned()
}

/// Every seat, whatever its role, is refused the window on the work in
/// the words `ris window` refuses it with, before anything is opened:
/// to start one, on either view, and to be the process that holds one.
#[test]
fn a_seat_is_refused_the_window_on_the_work_as_any_window() {
    let s = Scratch::new("seat");
    s.ok(None, &["phase", "open", "watched"]);
    for seat in ["heron", "rook", "wren"] {
        let refused = refusal(&s.ris(Some(seat), &["ui"]));
        assert_eq!(
            refused, "refused: a window is the person's; a seat never opens one",
            "{seat}"
        );
        for asked in [
            &["ui", "--view", "map"][..],
            &["ui", "--hold"],
            &["window", "page.html"],
        ] {
            assert_eq!(refusal(&s.ris(Some(seat), asked)), refused, "{asked:?}");
        }
    }
    // The command it replaced is gone, for the person too.
    let out = s.ris(None, &["progress"]);
    assert_eq!(out.status.code(), Some(2), "not a command");
}

/// A project has one window: while a process holds the window's lock,
/// the person's `ris ui` says one is open and starts no second. The
/// test holds the lock itself, as the window's process does, so no
/// window is opened here.
#[test]
fn a_second_window_is_refused_while_the_first_one_s_process_lives() {
    let s = Scratch::new("one-window");
    let p = ris::project::Project::open(&s.repo).unwrap();
    let lock = ris::ui::lock_file(&p);
    let first = ris::ui::take(&lock).unwrap().expect("no window is open");
    for asked in [&["ui"][..], &["ui", "--view", "map"]] {
        let out = s.ris(None, asked);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(
            said.starts_with("refused: a window on this project is already open"),
            "{said}"
        );
        assert!(said.contains("next: use that one"), "{said}");
    }
    drop(first);
    wait_until_free(&lock);
}

/// How long a dropped lock may stay held before a test fails: far past
/// any transient holder, so only a lock that is never let go reaches it.
const LOCK_DEADLINE: Duration = Duration::from_secs(10);

/// Wait until no process holds the lock on `file`, failing past
/// `LOCK_DEADLINE` with how long it was held.
///
/// Dropping the test's lock does not free it at once when another
/// thread of this test binary is spawning a process: the child gets a
/// copy of every descriptor of the binary, the lock's among them, and
/// holds it until it execs and its close-on-exec descriptors are
/// closed. Measured on macOS with four threads spawning `git` as these
/// tests do, a dropped lock was found still held in about one round in
/// 270, for up to about 1.3 ms. So the test waits for the condition, not
/// for a time.
fn wait_until_free(file: &std::path::Path) {
    let started = Instant::now();
    while ris::ui::held(file) {
        assert!(
            started.elapsed() < LOCK_DEADLINE,
            "the first gone, the lock is still held after {:?}: last seen held at {:?}",
            LOCK_DEADLINE,
            started.elapsed()
        );
        std::thread::yield_now();
    }
}

/// Once the first window's process has gone, `ris ui` is no longer
/// refused as a second: nothing was left for the person to clear. In a
/// ris built without a window that is as far as it gets: it says so,
/// and how to build one. (With the window feature on, the person's
/// `ris ui` then opens a window, which no test does.)
#[cfg(not(feature = "window"))]
#[test]
fn with_the_first_gone_a_window_is_allowed_and_without_one_built_says_how_to_build_it() {
    let s = Scratch::new("no-window");
    let p = ris::project::Project::open(&s.repo).unwrap();
    let lock = ris::ui::lock_file(&p);
    drop(ris::ui::take(&lock).unwrap());
    wait_until_free(&lock);
    let out = s.ris(None, &["ui"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(!said.contains("already open"), "{said}");
    assert!(said.contains("built without a window"), "{said}");
    assert!(said.contains("--features window"), "{said}");
    assert!(said.contains("`ris summary`"), "{said}");
}
