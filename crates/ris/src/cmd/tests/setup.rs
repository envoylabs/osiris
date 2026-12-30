//! `ris init`'s own function, in a directory of the test's own: the
//! editable starter rules are installed as the project's part and the
//! rules file rendered from it, in either layout, and a part the project
//! has already is kept and rendered.

use std::fs;

use super::init;
use crate::cmd::own;

const STARTER: &str = include_str!("../../starter-rules.md");

#[test]
fn init_renders_editable_starter_rules_in_both_layouts() {
    for (local, source, target) in [
        (false, "docs/project-rules.md", "OSIRIS.md"),
        (true, ".osiris/project-rules.md", ".osiris/OSIRIS.md"),
    ] {
        let dir = own::dir(&format!("init-starter-{local}"));
        init(&dir, local).unwrap();
        assert_eq!(fs::read_to_string(dir.join(source)).unwrap(), STARTER);
        assert_eq!(
            fs::read_to_string(dir.join(target)).unwrap(),
            ris::rules_file::render(source, target, STARTER)
        );
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn init_preserves_and_renders_an_existing_project_source() {
    let dir = own::dir("init-existing");
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs/project-rules.md"), "Our rule.\n").unwrap();
    init(&dir, false).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("docs/project-rules.md")).unwrap(),
        "Our rule.\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("OSIRIS.md")).unwrap(),
        ris::rules_file::render("docs/project-rules.md", "OSIRIS.md", "Our rule.\n")
    );
    fs::remove_dir_all(dir).unwrap();
}

/// The configuration `ris init` writes gives, as read back, a lead, a
/// builder and an auditor, each on claude.
#[test]
fn init_gives_a_lead_a_builder_and_an_auditor() {
    use ris::config::Role;
    let dir = own::dir("init-seats");
    init(&dir, true).unwrap();
    let (config, _) = ris::project::ConfigText::read(&dir)
        .unwrap()
        .parse()
        .unwrap();
    let seats: Vec<(String, Role, Option<String>)> = config
        .agents
        .into_iter()
        .map(|(name, a)| (name, a.role, a.runner))
        .collect();
    let on_claude = |name: &str, role| (name.to_owned(), role, Some("claude".to_owned()));
    assert_eq!(
        seats,
        vec![
            on_claude("heron", Role::Lead),
            on_claude("rook", Role::Builder),
            on_claude("wren", Role::Auditor),
        ]
    );
    fs::remove_dir_all(dir).unwrap();
}

/// `ris init` writes the starter tools file beside the checks file, in
/// either layout, and the project it makes declares no tool, so `ris
/// tool` lists none as for a project with no file.
#[test]
fn init_writes_the_starter_tools_file_declaring_no_tool() {
    use ris::tools::{FILE, ToolsConfig};
    for local in [false, true] {
        let dir = own::dir(&format!("init-tools-{local}"));
        init(&dir, local).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(".osiris").join(FILE)).unwrap(),
            ToolsConfig::TEMPLATE
        );
        assert_eq!(ToolsConfig::read(&dir).unwrap(), ToolsConfig::default());
        fs::remove_dir_all(dir).unwrap();
    }
}

/// `ris init` writes the check of the project file in its directory and
/// says which, and in a directory with no project file writes no check
/// and says that.
#[test]
fn init_writes_the_check_that_fits_the_directory_and_says_which() {
    use ris::config::ChecksConfig;
    let checks = |dir: &std::path::Path| {
        ChecksConfig::parse(&fs::read_to_string(dir.join(".osiris/checks.toml")).unwrap()).unwrap()
    };

    let go = own::dir("init-check-go");
    fs::write(go.join("go.mod"), "module example\n").unwrap();
    let out = init(&go, true).unwrap();
    assert_eq!(checks(&go).checks["test"].command, "go test ./...");
    assert!(
        out.text.contains(
            "check: wrote `test` in .osiris/checks.toml as `go test ./...`, since go.mod is in this directory"
        ),
        "{}",
        out.text
    );
    fs::remove_dir_all(go).unwrap();

    let empty = own::dir("init-check-none");
    let out = init(&empty, true).unwrap();
    assert!(checks(&empty).checks.is_empty());
    assert!(
        out.text
            .contains("check: wrote none in .osiris/checks.toml: no Cargo.toml,"),
        "{}",
        out.text
    );
    fs::remove_dir_all(empty).unwrap();
}

/// A seat's place holding its own worktree, as after a run ended in the
/// middle of a rebase, or something that is no worktree of the
/// repository, is refused, saying what to do and advising removing no
/// worktree; a free place is not.
#[test]
fn a_seat_s_place_taken_is_refused_without_advising_a_worktree_removed() {
    use super::{Place, taken_said};
    assert_eq!(taken_said("rook", "../repo-rook", Place::Free), None);
    let seats = taken_said("rook", "../repo-rook", Place::Seats).unwrap();
    assert_eq!(
        seats,
        "rook's worktree is already at ../repo-rook\n  next: start the agent there"
    );
    let other = taken_said("rook", "../repo-rook", Place::Other).unwrap();
    assert!(
        other.starts_with(
            "../repo-rook exists and is not a worktree of this repository, so rook's worktree \
             cannot go there"
        ),
        "{other}"
    );
    for said in [seats, other] {
        assert!(!said.contains("git worktree remove"), "{said}");
    }
}
