use super::*;

fn seat(runner: Option<&str>) -> AgentConfig {
    AgentConfig {
        role: Role::Builder,
        runner: runner.map(str::to_owned),
        model: None,
        start: true,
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

/// A seat's runs are read by its adapter. A seat naming a runner with
/// no adapter was never started as that, so its runs read as the
/// default tool's.
#[test]
fn a_seat_s_runs_are_read_by_its_adapter() {
    assert_eq!(reading(&seat(None)).name(), "claude");
    assert_eq!(reading(&seat(Some("claude"))).name(), "claude");
    assert_eq!(reading(&seat(Some("another-tool"))).name(), "claude");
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
        ]
    );
}
