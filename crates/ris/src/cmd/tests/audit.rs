//! An auditor's risk judgement on the audit command's own functions,
//! against a project of the test's own (`cmd::own`): who may record one,
//! of which file, and with which phase open. That a judgement once
//! recorded stands on the map is `map`'s, tested in
//! `crates/ris/src/tests/map_fixture.rs`.

use std::collections::BTreeMap;

use clap::Parser;
use ris::project::CliError;
use ris::render::Output;
use ris_core::ids::{Actor, AgentName, PhaseId};
use ris_core::primitives::RiskLevel;

use super::{changed_on_map, risk};
use crate::cmd::own;

/// A failure's words.
fn refused(result: Result<Output, CliError>) -> String {
    match result {
        Err(e) => e.to_string(),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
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
            "audit", "--file", "a.rs", "--risk", "high", "--why", "w", "--all"
        ])
        .contains("cannot be used")
    );
}

/// A review of a kind over the phase is an auditor's: a lead is refused
/// by its role, and the person by the command, which is an agent's.
#[test]
fn only_an_auditor_records_a_review_of_the_phase() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("audit-review");
    let command = crate::Cli::try_parse_from(["ris", "audit", "--review", "simplify"])
        .unwrap()
        .command;
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let forbidden = crate::cmd::role::forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not record a review")
        .to_string();
    assert!(
        forbidden.contains("record a review of the phase: an auditor does, once for each kind"),
        "{forbidden}"
    );
    let wren = Actor::Agent(AgentName("wren".to_owned()));
    assert!(crate::cmd::role::forbidden_by_role(&p, &wren, &command).is_ok());
    let person = refused(super::review(
        &mut p,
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
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("audit-risk");
    let judge = ["ris", "audit", "--file", "src/net.rs", "--risk", "high"]
        .into_iter()
        .chain(["--why", "opens a socket"]);
    let command = crate::Cli::try_parse_from(judge).unwrap().command;
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let forbidden = crate::cmd::role::forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not judge")
        .to_string();
    assert!(
        forbidden.contains("heron is a lead, and a lead does not record a risk judgement"),
        "{forbidden}"
    );
    let person = refused(risk(
        &mut p,
        &Actor::Person,
        "src/net.rs",
        Some(RiskLevel::High),
        Some("why"),
    ));
    assert!(person.contains("this command is an agent's"), "{person}");
    let wren = Actor::Agent(AgentName("wren".to_owned()));
    let none_open = refused(risk(
        &mut p,
        &wren,
        "src/net.rs",
        Some(RiskLevel::High),
        Some("why"),
    ));
    assert!(none_open.contains("no phase is open"), "{none_open}");
}
