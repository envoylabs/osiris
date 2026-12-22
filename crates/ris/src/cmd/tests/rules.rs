//! `ris rules`' own functions, in a directory of the test's own: the
//! starter installed and kept, a rules file rendered by the person alone,
//! and the check, which anyone runs, saying whether the file is current
//! and writing nothing. That the paths are from the project's root
//! wherever `ris` runs is a process's, in `tests/rules_file.rs`.

use std::fs;
use std::path::Path;

use clap::Parser;
use ris::project::CliError;
use ris::render::Output;
use ris_core::ids::{Actor, AgentName};

use super::{check, render, starter};
use crate::cmd::own;

const SOURCE: &str = "docs/project-rules.md";
const RULES_FILE: &str = "AGENTS.md";
const STARTER: &str = include_str!("../../starter-rules.md");

fn seat(name: &str) -> Actor {
    Actor::Agent(AgentName(name.to_owned()))
}

/// What a refused command said.
fn refused(result: Result<Output, CliError>) -> CliError {
    match result {
        Err(e) => e,
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

#[test]
fn the_person_installs_the_starter_where_no_file_is_and_a_seat_is_refused() {
    let root = own::dir("rules-starter");
    let source = Path::new("alternative.md");
    let why = refused(starter(&root, &seat("heron"), source)).to_string();
    assert!(
        why.contains("only the person installs starter rules"),
        "{why}"
    );
    assert!(!root.join(source).exists());

    let out = starter(&root, &Actor::Person, source).unwrap();
    assert_eq!(out.json["created"], true);
    assert_eq!(fs::read_to_string(root.join(source)).unwrap(), STARTER);

    // A file there already is kept.
    fs::write(root.join(source), "Our rule.\n").unwrap();
    let out = starter(&root, &Actor::Person, source).unwrap();
    assert_eq!(out.json["created"], false);
    assert_eq!(
        fs::read_to_string(root.join(source)).unwrap(),
        "Our rule.\n"
    );

    // A starter is never checked: the command line refuses the two
    // together, so nothing runs.
    assert!(crate::Cli::try_parse_from(["ris", "rules", "--starter", "x.md", "--check"]).is_err());
}

#[test]
fn the_person_renders_a_rules_file_and_a_seat_is_refused() {
    // One directory down in the test's own, so that the directory above
    // the project, where the escape below would write, is the test's too.
    let root = own::dir("rules-render").join("project");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join(SOURCE), "# Ours\n\nOne rule of our own.\n").unwrap();
    let (source, to) = (Path::new(SOURCE), Path::new(RULES_FILE));

    // A seat never writes its own rules, whatever its role.
    for name in ["heron", "wren"] {
        let why = refused(render(&root, &seat(name), source, to)).to_string();
        assert!(why.contains("only the person renders"), "{why}");
        assert!(!root.join(RULES_FILE).exists());
    }

    let out = render(&root, &Actor::Person, source, to).unwrap();
    assert!(
        out.text
            .contains("rendered AGENTS.md from the rules and docs/project-rules.md"),
        "{}",
        out.text
    );
    let written = fs::read_to_string(root.join(RULES_FILE)).unwrap();
    assert_eq!(
        written,
        ris::rules_file::render(SOURCE, RULES_FILE, "# Ours\n\nOne rule of our own.\n")
    );
    // The rules ris prints are in it whole, and the project's part.
    assert!(
        written.contains(super::text().text.as_str()),
        "the template, whole"
    );
    assert!(written.ends_with("One rule of our own.\n"), "{written}");

    // Again changes nothing, and says so.
    let again = render(&root, &Actor::Person, source, to).unwrap();
    assert_eq!(again.json["changed"], false);
    assert_eq!(again.json["rendered"], RULES_FILE);

    // A path outside the directory is refused, and nothing is written
    // there. Built from pieces: no rooted path stands in the tree.
    let outside = format!("..{}escaped.md", '/');
    assert!(render(&root, &Actor::Person, source, Path::new(&outside)).is_err());
    assert!(!root.with_file_name("escaped.md").exists());
}

#[test]
fn the_check_says_whether_a_rules_file_is_current_and_writes_nothing() {
    let root = own::dir("rules-check");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join(SOURCE), "# Ours\n\nOne rule of our own.\n").unwrap();
    let (source, to) = (Path::new(SOURCE), Path::new(RULES_FILE));

    // No rules file yet: an error, and the check does not make one.
    assert!(check(&root, source, to).is_err());
    assert!(!root.join(RULES_FILE).exists());

    render(&root, &Actor::Person, source, to).unwrap();
    let current = check(&root, source, to).unwrap();
    assert_eq!(
        current.text,
        "AGENTS.md is what the rules and docs/project-rules.md render"
    );
    assert_eq!(current.json["current"], true);
    assert_eq!(current.json["checked"], RULES_FILE);

    // The project's part changes and the file is not rendered again: the
    // check fails, naming the first line that differs and what renders
    // it, and writes nothing.
    fs::write(root.join(SOURCE), "# Ours\n\nAnother rule.\n").unwrap();
    let before = fs::read_to_string(root.join(RULES_FILE)).unwrap();
    let lines = match refused(check(&root, source, to)) {
        CliError::CheckFailed { lines } => lines.join("\n"),
        other => panic!("expected a failed check, got {other:?}"),
    };
    assert!(
        lines.contains("AGENTS.md is not what the rules and docs/project-rules.md render"),
        "{lines}"
    );
    assert!(
        lines.contains("in the file: \"One rule of our own.\""),
        "{lines}"
    );
    assert!(lines.contains("rendered:    \"Another rule.\""), "{lines}");
    assert!(
        lines.contains("the person runs `ris rules --render docs/project-rules.md --to AGENTS.md`"),
        "{lines}"
    );
    assert_eq!(fs::read_to_string(root.join(RULES_FILE)).unwrap(), before);
}
