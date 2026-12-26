//! What `ris audit` gives back, against a project of the test's own
//! (`cmd::own`). An auditor's risk judgement on the audit command's own
//! functions: who may record one, of which file, and with which phase
//! open; that a judgement once recorded stands on the map is `map`'s,
//! tested in `crates/ris/src/tests/map_fixture.rs`. And, against a real
//! store and a git repository: a spot check's pick, the findings
//! recorded against it and where each goes, its review, and the review
//! queue, the open phase's unless every phase's is asked for.

use std::collections::BTreeMap;

use clap::Parser;
use ris::project::{CliError, Project};
use ris::render::Output;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::{ReviewKind, RiskLevel};
use serde_json::{Value, json};

use super::{changed_on_map, finding, pick, queue, record, review, risk};
use crate::cmd::own::{self, add, merged, open, run, seat};

/// A failure's words, of any kind of error, where `own::refused` takes
/// those of `CliError::Other` alone.
fn refusal_text(result: Result<Output, CliError>) -> String {
    own::error(result).to_string()
}

/// The open phase's map of a phase that added `src/net.rs`, left
/// `src/store.rs` as it was, changed the README, which is not on the
/// map, and added a test file, which is left off it.
fn map() -> ris::schema::Map {
    let range = ris::map::Range {
        phase: Some(PhaseId(1)),
        base: Some("base".to_owned()),
        tip: "tip".to_owned(),
        tip_ref: "phase/P-1".to_owned(),
    };
    let paths: Vec<String> = ["README.md", "src/net.rs", "src/store.rs", "tests/net.rs"]
        .map(str::to_owned)
        .to_vec();
    let diff: BTreeMap<String, (&'static str, u64, u64)> = [
        ("README.md", "modified", 1, 1),
        ("src/net.rs", "added", 5, 0),
        ("tests/net.rs", "added", 4, 0),
    ]
    .into_iter()
    .map(|(path, status, added, removed)| (path.to_owned(), (status, added, removed)))
    .collect();
    ris::map::document(
        &range,
        &paths,
        &ris::map::Tree::new(),
        &diff,
        &ris::config::MapConfig::default(),
        &BTreeMap::new(),
    )
}

/// A judgement is only of a file the phase changed and the map shows,
/// and the refusal does not repeat what was typed.
#[test]
fn a_judgement_is_only_of_a_changed_file_on_the_map() {
    let map = map();
    assert!(changed_on_map(&map, PhaseId(1), "src/net.rs").is_ok());
    for path in [
        "src/store.rs",
        "README.md",
        "tests/net.rs",
        "src/nowhere.rs",
    ] {
        let err = changed_on_map(&map, PhaseId(1), path)
            .expect_err(path)
            .to_string();
        assert!(
            err.contains("P-1 has no changed file on the map at that path"),
            "{err}"
        );
        assert!(!err.contains(path), "{err}");
    }
}

/// A judgement is a file, a level and a reason, and is not a review of
/// an item: the command line refuses one without the others, or with
/// `--all`.
#[test]
fn a_judgement_names_a_file_a_level_and_a_reason() {
    let parsed = |args: &[&str]| {
        crate::Cli::try_parse_from(["ris"].iter().chain(args))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    };
    assert!(parsed(&["audit", "--file", "src/net.rs"]).contains("--risk"));
    assert!(parsed(&["audit", "--risk", "high"]).contains("--file"));
    assert!(
        parsed(&[
            "audit", "--file", "a.rs", "--risk", "high", "--reason", "w", "--all"
        ])
        .contains("cannot be used")
    );
}

/// A review of a kind over the phase is an auditor's: a lead is refused
/// by its role, and the person by the command, which is an agent's.
#[test]
fn only_an_auditor_records_a_review_of_the_phase() {
    let p = own::project("audit-review");
    let command = crate::Cli::try_parse_from(["ris", "audit", "--review", "simplify"])
        .unwrap()
        .command;
    let heron = seat("heron");
    let forbidden = crate::cmd::role::forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not record a review")
        .to_string();
    assert!(
        forbidden.contains("record a review of the phase: an auditor does, once for each kind"),
        "{forbidden}"
    );
    let wren = seat("wren");
    assert!(crate::cmd::role::forbidden_by_role(&p, &wren, &command).is_ok());
    let person = refusal_text(super::review(
        &p,
        &Actor::Person,
        ris_core::primitives::ReviewKind::Simplify,
        &[],
    ));
    assert!(person.contains("this command is an agent's"), "{person}");
}

/// Only an auditor records one: not a seat that writes the change, and
/// not the person, whose reading the map is for; and with no phase open
/// there is no change set to judge.
#[test]
fn only_an_auditor_judges_and_only_while_a_phase_is_open() {
    let p = own::project("audit-risk");
    let judge = ["ris", "audit", "--file", "src/net.rs", "--risk", "high"]
        .into_iter()
        .chain(["--reason", "opens a socket"]);
    let command = crate::Cli::try_parse_from(judge).unwrap().command;
    let heron = seat("heron");
    let forbidden = crate::cmd::role::forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not judge")
        .to_string();
    assert!(
        forbidden.contains("heron is a lead, and a lead does not record a risk judgement"),
        "{forbidden}"
    );
    let person = refusal_text(risk(
        &p,
        &Actor::Person,
        "src/net.rs",
        Some(RiskLevel::High),
        Some("why"),
    ));
    assert!(person.contains("this command is an agent's"), "{person}");
    let wren = seat("wren");
    let none_open = refusal_text(risk(
        &p,
        &wren,
        "src/net.rs",
        Some(RiskLevel::High),
        Some("why"),
    ));
    assert!(none_open.contains("no phase is open"), "{none_open}");
}

/// A project of the test's own, a git repository, with heron leading
/// and wren auditing.
fn audited(name: &str) -> Project {
    let p = own::seated(
        &own::project(name),
        "[agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    );
    own::git_repo(&p);
    p
}

/// A spot check draws the tracked functions at the tip, each once in a
/// phase, and records the commit it read; a finding about no item goes
/// to the backlog, one about a phase item into the phase, reworking the
/// item only where it is merged; the spot check's review records every
/// finding of the phase, and the phase review reads each pick and
/// finding back. Turned off, the spot check says so.
#[test]
fn spot_picks_record_the_commit_and_route_findings() {
    let p = audited("audit-spot");
    let wren = seat("wren");
    std::fs::write(p.root.join("tracked.rs"), "fn one() {}\nfn two() {}\n").unwrap();
    own::commit(&p, &["tracked.rs"], "source");
    std::fs::write(p.root.join("untracked.rs"), "fn ignored() {}").unwrap();
    open(&p, "sample");
    // I-1 is merged before the pick, so that a finding can be about
    // merged work. Its commit adds no function.
    add(&p, "delivered");
    std::fs::write(p.root.join("note.txt"), "done\n").unwrap();
    let commit = own::commit(
        &p,
        &["note.txt"],
        "feat: delivered\n\nItem: I-1\nAgent: heron",
    );
    merged(&p, 1, &commit);

    let first = pick(&p, &wren).unwrap().json;
    assert_eq!(first["commit"], commit.as_str());
    let places = first["places"].as_array().unwrap().clone();
    assert_eq!(places.len(), 2, "{first}");
    assert!(places.iter().all(|place| place["path"] == "tracked.rs"));
    let second = pick(&p, &wren).unwrap().json;
    assert_eq!(second["places"], json!([]));
    let number = first["pick"].as_u64().unwrap();
    // What the pick stored is read back as the places it drew.
    let kept = ris::spot::recorded(&p.load().unwrap(), number).unwrap();
    assert_eq!(serde_json::to_value(kept).unwrap(), first["places"]);

    let found = |p: &Project, about: Option<u32>| {
        finding(
            p,
            &wren,
            number,
            1,
            about.map(ItemId),
            "clarify the function",
        )
        .unwrap()
        .text
    };
    let item = |p: &Project, id: u32| {
        let i = p.load().unwrap().state.items[&ItemId(id)].clone();
        (i.phase, i.reworks)
    };
    assert_eq!(found(&p, None), "added I-2 to backlog");
    assert_eq!(item(&p, 2), (None, None));
    add(&p, "phase delivery");
    assert_eq!(found(&p, Some(3)), "added I-4 to P-1, about I-3");
    assert_eq!(item(&p, 4), (Some(PhaseId(1)), None));
    assert_eq!(found(&p, Some(1)), "added I-5 to P-1, about I-1");
    assert_eq!(item(&p, 5), (Some(PhaseId(1)), Some(ItemId(1))));

    let report = ris::render::report(&p.load().unwrap(), Styling::PLAIN).text;
    assert!(report.contains("2 place(s), 3 finding item(s)"), "{report}");
    let completion = review(&p, &wren, ReviewKind::SpotCheck, &[]).unwrap();
    assert_eq!(completion.json["raised"], json!(["I-2", "I-4", "I-5"]));

    let read = phase_review(&p);
    assert_eq!(
        read.json["spot_check"],
        json!({ "state": "done", "places": 2, "items": 3, "seat": "wren" })
    );
    let checks = &read.json["spot_checks"];
    assert_eq!(
        [
            &checks[0]["pick"],
            &checks[0]["commit"],
            &checks[0]["places"]
        ],
        [
            &first["pick"],
            &Value::from(commit.as_str()),
            &Value::from(places.clone())
        ]
    );
    assert_eq!(
        [
            &checks[1]["pick"],
            &checks[1]["commit"],
            &checks[1]["places"]
        ],
        [&second["pick"], &Value::from(commit.as_str()), &json!([])]
    );
    let went: Vec<Value> = read.json["spot_findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!([f["item"], f["about"], f["phase"], f["pick"], f["place"]]))
        .collect();
    assert_eq!(
        went,
        [
            json!(["I-2", null, null, number, 1]),
            json!(["I-4", "I-3", "P-1", number, 1]),
            json!(["I-5", "I-1", "P-1", number, 1]),
        ]
    );
    let place = |n: usize| {
        let at = &places[n];
        format!(
            "\n  {}. tracked.rs:{}-{} {}",
            n + 1,
            at["start"],
            at["end"],
            at["function"].as_str().unwrap()
        )
    };
    let lines = format!(
        "\nspot check {number} at {commit}: 2 place(s){}{}\
         \nspot check {} at {commit}: 0 place(s)\
         \n  pick {number} place 1: I-2 in backlog: clarify the function\
         \n  pick {number} place 1: I-4 in P-1: clarify the function\
         \n  pick {number} place 1: I-5 in P-1: clarify the function",
        place(0),
        place(1),
        second["pick"]
    );
    assert!(read.text.contains(&lines), "{}", read.text);

    let off = own::seated(
        &p,
        "[agents.wren]\nrole = \"auditor\"\n[spot_check]\nscope = 'off'\n",
    );
    let said = pick(&off, &wren).unwrap().text;
    assert_eq!(said, "spot check is off in configuration");
    std::fs::remove_dir_all(&off.root).unwrap();
}

/// `ris phase review --json` as the person: nothing is walked, so
/// nothing is written to the terminal.
fn phase_review(p: &Project) -> ris::render::Output {
    // Mutable by interface: `std::io::Write`, which the review writes
    // to as it goes, takes its writer through `&mut`.
    let mut nowhere = std::io::sink();
    ris::review::run(p, &Actor::Person, "", false, &mut nowhere, Styling::PLAIN).unwrap()
}

/// The queue, as ids.
fn queued(p: &Project, actor: &Actor, all: bool) -> Vec<String> {
    queue(p, actor, all, Styling::PLAIN).unwrap().json["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

/// The audit queue is the open phase's done and merged items, for the
/// auditor and the person, and every phase's with `--all`; a review is
/// recorded whatever the item's phase, and with the queue empty the
/// auditor is told the spot check is due.
#[test]
fn the_audit_queue_is_the_open_phases_unless_all_is_asked_for() {
    let p = audited("audit-scope");
    let wren = seat("wren");
    let note = |p: &Project, item: &str| {
        std::fs::write(p.root.join("note.txt"), format!("{item} done\n")).unwrap();
        own::commit(
            p,
            &["note.txt"],
            &format!("feat: a note\n\nItem: {item}\nAgent: heron"),
        )
    };
    // P-1 finishes an item nobody reviews.
    open(&p, "first");
    add(&p, "old work");
    let first = note(&p, "I-1");
    merged(&p, 1, &first);
    run(&p, &Command::PhaseClose);
    // P-2 finishes one of its own.
    open(&p, "second");
    add(&p, "new work");
    let second = note(&p, "I-2");
    merged(&p, 2, &second);

    for actor in [&wren, &Actor::Person] {
        assert_eq!(queued(&p, actor, false), ["I-2"], "{actor:?}");
        assert_eq!(queued(&p, actor, true), ["I-1", "I-2"], "{actor:?}");
    }
    let text = queue(&p, &wren, false, Styling::PLAIN).unwrap().text;
    assert!(
        text.contains("new work") && !text.contains("old work"),
        "{text}"
    );
    record(&p, &wren, ItemId(1)).unwrap();
    record(&p, &wren, ItemId(2)).unwrap();
    assert!(queued(&p, &wren, true).is_empty());
    let text = queue(&p, &wren, false, Styling::PLAIN).unwrap().text;
    assert!(text.contains("spot check due for P-2"), "{text}");
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// The queue is how an auditor takes new work, so an auditor at its
/// threshold is refused it, and shown every phase's with `--all`, which
/// takes nothing; the person is never held back.
#[test]
fn an_auditor_at_its_threshold_is_refused_its_queue() {
    let p = own::seated(
        &own::project("audit-held-back"),
        "[agents.wren]\nrole = \"auditor\"\nhold_back = { seven_day = \"40%\" }\n",
    );
    open(&p, "the phase goal");
    ris::usage_windows::keep(
        &p.root,
        "wren",
        &ris::usage_windows::Report {
            read_at: ris::project::now_millis(),
            windows: vec![ris::usage_windows::Window {
                name: "seven_day".to_owned(),
                used: 0.4,
                resets_at: Some(ris::project::now_millis() + 3_600_000),
                length_mins: None,
            }],
        },
    );
    let wren = seat("wren");
    assert!(matches!(
        own::error(queue(&p, &wren, false, Styling::PLAIN)),
        CliError::HeldBack { .. }
    ));
    assert!(queue(&p, &wren, true, Styling::PLAIN).is_ok());
    assert!(queue(&p, &Actor::Person, false, Styling::PLAIN).is_ok());
}
