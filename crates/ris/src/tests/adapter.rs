use super::*;

#[test]
fn a_command_that_claims_merges_or_releases_an_item_names_it() {
    let i = |n| ItemId(n);
    assert_eq!(item_call("ris claim I-7"), Some(ItemCall::Claim(i(7))));
    assert_eq!(item_call("ris merge I-7"), Some(ItemCall::End(i(7))));
    assert_eq!(item_call("ris release i7"), Some(ItemCall::End(i(7))));
    assert_eq!(
        item_call("bash -lc 'cd x && ris claim I-12'"),
        Some(ItemCall::Claim(i(12)))
    );
    assert_eq!(
        item_call("bin/ris claim I-3; ris inbox"),
        Some(ItemCall::Claim(i(3)))
    );
    for other in [
        "ris done I-7",
        "ris show I-7",
        "ris claim",
        "echo ris claim D-2",
        "cargo test",
    ] {
        assert_eq!(item_call(other), None, "{other}");
    }
}

fn seat(runner: Option<&str>) -> AgentConfig {
    AgentConfig {
        role: Role::Builder,
        runner: runner.map(str::to_owned),
        model: None,
        reasoning: None,
        person_setup: None,
        allow_read: Vec::new(),
        allow_write: Vec::new(),
        start: true,
    }
}

/// Every adapter names the folder its tool reads a user's skills from,
/// under the home directory, so `ris skill --install` has somewhere to
/// write for each tool it finds.
#[test]
fn every_adapter_names_its_user_skills_folder() {
    for a in all() {
        let dir = std::path::Path::new(a.skills_dir());
        assert!(
            !a.skills_dir().is_empty(),
            "{} names no skills folder",
            a.name()
        );
        assert!(
            dir.components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "{}: {} is not a folder under the home directory",
            a.name(),
            a.skills_dir()
        );
    }
}

/// A seat that names no runner gets Claude Code's adapter, as does one
/// that names it; a name no adapter has gets none.
#[test]
fn a_seat_s_adapter_is_the_one_its_runner_field_names() {
    assert_eq!(named(None).unwrap().name(), "claude");
    assert_eq!(named(Some("claude")).unwrap().name(), "claude");
    assert!(named(Some("another-tool")).is_none());
    assert!(named(Some("")).is_none());
    // Each adapter is found by its own name, and no two share one.
    for a in ALL {
        assert_eq!(named(Some(a.name())).unwrap().name(), a.name());
        assert_eq!(ALL.iter().filter(|b| b.name() == a.name()).count(), 1);
    }
}

/// With no record of a run to go by, a seat's runs are read by its
/// adapter. A seat naming a runner with no adapter was never started
/// as that, so its runs read as the default tool's.
#[test]
fn a_seat_s_runs_are_read_by_its_adapter() {
    assert_eq!(reading(&seat(None), None).name(), "claude");
    assert_eq!(reading(&seat(Some("claude")), None).name(), "claude");
    assert_eq!(reading(&seat(Some("codex")), None).name(), "codex");
    assert_eq!(reading(&seat(Some("another-tool")), None).name(), "claude");
}

/// A run is read by the adapter its own record names, whatever the
/// seat's runner field says now: a seat moved from one tool to the
/// other has its last run read as the tool that wrote it. A record
/// naming no adapter falls back to the seat's.
#[test]
fn a_run_is_read_by_the_adapter_its_record_names() {
    assert_eq!(
        reading(&seat(Some("codex")), Some("claude")).name(),
        "claude"
    );
    assert_eq!(reading(&seat(None), Some("codex")).name(), "codex");
    assert_eq!(
        reading(&seat(Some("codex")), Some("another-tool")).name(),
        "codex"
    );
}

/// Only a tool that does not hold a seat to the per-role command list
/// says what holds it, and only its seats are looked for on PATH before
/// `ris up` starts anything: the first adapter's seats are as they were.
#[test]
fn the_first_adapter_says_nothing_more_and_is_not_looked_for() {
    let claude = named(None).unwrap();
    assert!(claude.held_by().is_empty());
    assert!(!claude.found_before_start());
    assert_eq!(names(), ["claude", "codex"]);
}

/// The rules files protected and watched are every adapter's, each
/// once, and among them the files osiris itself writes.
#[test]
fn the_rules_files_are_every_adapter_s_each_once() {
    let files = rules_files();
    for a in ALL {
        for f in a.rules_files() {
            assert_eq!(files.iter().filter(|g| *g == f).count(), 1, "{f}");
        }
    }
    assert_eq!(
        files,
        [
            "AGENTS.md",
            "CLAUDE.md",
            ".claude/CLAUDE.md",
            crate::project::LOCAL_IMPORT_FILE,
            crate::project::RULES_FILE,
            "AGENTS.override.md",
        ]
    );
}

/// A seat on a tool that reads by shell command has nothing to read with
/// until a command is listed for it under read; a tool with reading tools
/// of its own needs none. What is said names the seat, the tool, and a
/// command that lists each usual read command.
#[test]
fn a_seat_reading_by_shell_needs_a_command_to_read_with() {
    let claude = named(Some("claude")).unwrap();
    let codex = named(Some("codex")).unwrap();
    assert!(!claude.reads_by_shell());
    assert!(codex.reads_by_shell());
    assert!(!reads_nothing(claude, &[]));
    assert!(reads_nothing(codex, &[]));
    assert!(
        reads_nothing(codex, &["Read", "Grep"]),
        "tools it does not have"
    );
    assert!(!reads_nothing(codex, &["Read", "Bash(cat *)"]));
    let said = reads_nothing_said("finch", "codex");
    assert!(
        said.starts_with(
            "seat finch is on codex, which reads files with shell commands, and nothing it may \
             read with is a command\n  next: `ris seat set finch --add-read 'Bash(cat *)'"
        ),
        "{said}"
    );
    for command in READ_COMMANDS {
        assert!(
            said.contains(&format!("--add-read '{command}'")),
            "{command}"
        );
    }
}
