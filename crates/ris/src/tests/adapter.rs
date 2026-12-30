use super::*;

#[test]
fn json_lines_parses_each_json_line_in_order_and_skips_the_rest() {
    let text = "{\"n\":1}\nnot json\n\n{\"n\":2}\n[3]\n";
    let all: Vec<serde_json::Value> = json_lines(text).collect();
    assert_eq!(
        all,
        [
            serde_json::json!({"n": 1}),
            serde_json::json!({"n": 2}),
            serde_json::json!([3])
        ]
    );
    assert_eq!(json_lines(text).next_back(), Some(serde_json::json!([3])));
    assert_eq!(json_lines("").next(), None);
}

#[test]
fn a_command_that_claims_merges_or_releases_an_item_names_it() {
    let i = |n| ItemId(n);
    assert_eq!(item_calls("ris claim I-7"), [ItemCall::Claim(i(7))]);
    assert_eq!(item_calls("ris merge I-7"), [ItemCall::Merge(i(7))]);
    assert_eq!(item_calls("ris release i7"), [ItemCall::Release(i(7))]);
    assert_eq!(
        item_calls("bash -lc 'cd x && ris claim I-12'"),
        [ItemCall::Claim(i(12))]
    );
    assert_eq!(
        item_calls("bin/ris claim I-3; ris inbox"),
        [ItemCall::Claim(i(3))]
    );
    assert_eq!(
        item_calls("ris merge I-7 2>&1 | tail -3"),
        [ItemCall::Merge(i(7))]
    );
    assert_eq!(
        item_calls("RIS_X=1 ris --json claim I-7"),
        [ItemCall::Claim(i(7))]
    );
    for other in [
        "ris done I-7",
        "ris show I-7",
        "ris claim",
        "echo ris claim D-2",
        "echo ris claim I-2",
        "cargo test",
        "ris claim 'I-7",
    ] {
        assert_eq!(item_calls(other), [], "{other}");
    }
}

/// A flag with a value may stand before the item id as well as after
/// it: the id is the first word after the verb that is one.
#[test]
fn a_flag_with_a_value_before_the_id_leaves_the_call_seen() {
    let merge = [ItemCall::Merge(ItemId(7))];
    assert_eq!(item_calls("ris merge --commit 1f677ac I-7"), merge);
    assert_eq!(item_calls("ris merge I-7 --commit 1f677ac"), merge);
    assert_eq!(item_calls("ris --json merge --commit 1f677ac I-7"), merge);
    // A value that is not an item id and no id after it: no call.
    assert_eq!(item_calls("ris merge --commit 1f677ac"), []);
}

/// Every call in a line is taken, in order: a merge and the next claim
/// written together are both seen.
#[test]
fn every_call_in_a_command_line_is_taken_in_order() {
    let i = |n| ItemId(n);
    assert_eq!(
        item_calls("ris merge I-1 && ris inbox && ris claim I-2"),
        [ItemCall::Merge(i(1)), ItemCall::Claim(i(2))]
    );
    assert_eq!(
        item_calls("ris merge I-1\nris claim I-2"),
        [ItemCall::Merge(i(1)), ItemCall::Claim(i(2))]
    );
}

/// Words inside quotes are an argument: a commit message or a message's
/// text that quotes a call makes none.
#[test]
fn a_call_named_inside_a_quoted_argument_is_none() {
    for line in [
        r#"git commit -m "fix: ris merge I-1 now refuses""#,
        "ris send rook --kind finding 'run ris claim I-4 next'",
        r#"git commit -m "a; ris merge I-1""#,
    ] {
        assert_eq!(item_calls(line), [], "{line}");
    }
}

/// What ris printed decides whether a call succeeded, before the tool's
/// flag, which is the last program's status when ris is piped.
#[test]
fn a_call_succeeded_as_what_ris_printed_says() {
    let merge = ItemCall::Merge(ItemId(265));
    let refused = "I-265: check test failed (E-1)\n\
                   I-265 not merged: 1 check(s) failed\n  next: read the evidence";
    assert!(!merge.succeeded(refused, false), "piped into tail");
    assert!(merge.succeeded("I-265: check test passed (E-1)\nI-265 merged at abc", false));
    assert!(!merge.succeeded("refused: I-265 conflicts with work merged", false));
    // Output cut short by what it was piped into: the flag decides.
    assert!(merge.succeeded("I-265: check build passed (E-1)", false));
    assert!(!merge.succeeded("", true));

    let claim = ItemCall::Claim(ItemId(7));
    assert!(claim.succeeded("claimed I-7\nrules: ...", false));
    assert!(!claim.succeeded("refused: I-7 is done, which does not accept Claim", false));
    assert!(!claim.succeeded("refused: rook is paused by the person", false));
    assert!(!ItemCall::Claim(ItemId(70)).succeeded("claimed I-7", true));
    let release = ItemCall::Release(ItemId(7));
    assert!(release.succeeded("released I-7; it is ready again", true));
}

/// The lines ris prints when a merge fails, a check of it failing or the
/// merge refused, by the core or by the command, are read as failed
/// whatever the tool's flag says: each is the error's own text, as
/// `ris merge` prints it.
#[test]
fn the_lines_a_failed_merge_prints_are_read_as_failed() {
    use crate::project::CliError;
    let item = ItemId(265);
    let merge = ItemCall::Merge(item);
    // The stage `cmd/check.rs` gives the checks of a merge.
    let check = CliError::ChecksFailed {
        item,
        stage: ris_core::primitives::CheckStage::Merge,
        failed: Vec::new(),
        lines: vec!["I-265: check test failed (E-1)".into()],
    };
    let refused = CliError::Refused(ris_core::Refusal::UnknownItem(item));
    let by_command = CliError::refused("I-265 conflicts with work merged before it");
    for printed in [
        check.to_string(),
        refused.to_string(),
        by_command.to_string(),
    ] {
        assert!(!merge.succeeded(&printed, false), "{printed}");
    }
}

/// Checks that fail print what the item did not become, by their stage,
/// and the line of `ris done`'s checks failing is not read as a merge
/// that failed: the two stages are told apart.
#[test]
fn only_a_failed_merge_s_checks_are_read_as_a_failed_merge() {
    use crate::project::CliError;
    use ris_core::primitives::CheckStage;
    let item = ItemId(265);
    let failed = |stage| {
        CliError::ChecksFailed {
            item,
            stage,
            failed: Vec::new(),
            lines: Vec::new(),
        }
        .to_string()
    };
    assert!(failed(CheckStage::Merge).starts_with("I-265 not merged: "));
    assert!(failed(CheckStage::Done).starts_with("I-265 not done: "));
    assert!(ItemCall::Merge(item).succeeded(&failed(CheckStage::Done), false));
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
        hold_back: std::collections::BTreeMap::new(),
    }
}

/// Every adapter gives the folder its tool reads a user's skills from,
/// under the home directory, so `ris skill --install` has somewhere to
/// write for each tool it finds.
#[test]
fn every_adapter_names_its_user_skills_folder() {
    for a in all() {
        let dir = std::path::Path::new(a.skills_dir());
        assert!(
            !a.skills_dir().is_empty(),
            "{} gives no skills folder",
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

/// A seat that gives no runner gets Claude Code's adapter, as does one
/// that gives it; a name no adapter has gets none.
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
/// adapter. A seat giving a runner with no adapter was never started
/// as that, so its runs read as the default tool's.
#[test]
fn a_seat_s_runs_are_read_by_its_adapter() {
    assert_eq!(reading(&seat(None), None).name(), "claude");
    assert_eq!(reading(&seat(Some("claude")), None).name(), "claude");
    assert_eq!(reading(&seat(Some("codex")), None).name(), "codex");
    assert_eq!(reading(&seat(Some("another-tool")), None).name(), "claude");
}

/// A run is read by the adapter its own record gives, whatever the
/// seat's runner field says now: a seat moved from one tool to the
/// other has its last run read as the tool that wrote it. A record
/// giving no adapter falls back to the seat's.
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
/// says what holds it: the first adapter's seats are as they were.
#[test]
fn the_first_adapter_says_nothing_more_of_what_holds_a_seat() {
    let claude = named(None).unwrap();
    assert!(claude.held_by().is_empty());
    assert_eq!(names(), ["claude", "codex"]);
}

/// The first tool is asked whether it is signed in only as the program
/// called `claude`, by a bare name or a path: another program given in
/// its place is not known to take the command. The second tool has no
/// such command confirmed and is never asked.
#[test]
fn only_a_tool_with_a_confirmed_command_is_asked_whether_it_is_signed_in() {
    let claude = named(None).unwrap();
    let asked = SignIn {
        status: &["auth", "status"],
        signed_out: 1,
        signs_in: &["auth", "login"],
    };
    assert_eq!(claude.sign_in("claude"), Some(asked));
    assert_eq!(claude.sign_in("tools/bin/claude"), Some(asked));
    assert_eq!(claude.sign_in("fake-agent"), None);
    assert_eq!(claude.sign_in("tools/claude-wrapper"), None);
    let codex = named(Some("codex")).unwrap();
    assert_eq!(codex.sign_in("codex"), None);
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
/// of its own needs none. What is said gives the seat, the tool, and a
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

#[test]
fn a_use_holds_each_models_name_beside_its_own_tokens() {
    let tokens = |input| ModelTokens {
        input,
        ..ModelTokens::default()
    };
    // The use given holds other tokens; the models given replace them.
    let usage = RunUsage {
        models: vec![tokens(1)],
        ..RunUsage::default()
    };
    let used = Used::new(
        usage,
        [
            (Some("a-model".to_owned()), tokens(10)),
            (None, tokens(20)),
            (Some("c-model".to_owned()), tokens(30)),
        ],
    );
    assert_eq!(
        used.models().collect::<Vec<_>>(),
        [
            (Some("a-model"), &tokens(10)),
            (None, &tokens(20)),
            (Some("c-model"), &tokens(30)),
        ]
    );
    assert_eq!(used.usage().models, [tokens(10), tokens(20), tokens(30)]);
}
