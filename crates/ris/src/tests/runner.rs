use itertools::Itertools;

use super::*;

use crate::adapter::claude::{Claude, deny_edits};

/// The last activity of a run as Claude Code writes it.
fn last_activity(text: &str, width: usize) -> Option<String> {
    super::last_activity(&Claude, text, width)
}

/// The last activity is the last thing a run did, skipping
/// bookkeeping records, and is cut to one short line.
#[test]
fn the_last_activity_is_the_last_thing_said_or_run() {
    let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"claiming I-3"},{"type":"tool_use","name":"Bash","input":{"command":"ris claim I-3"}}]}}"#;
    let user = r#"{"type":"user","message":{}}"#;
    let run = format!("{said}\n{user}\n");
    assert_eq!(
        last_activity(&run, 80).as_deref(),
        Some("→ Bash ris claim I-3")
    );
    assert_eq!(last_activity(&run, 8).as_deref(), Some("→ Bash …"));
    assert_eq!(last_activity(user, 80), None);
    assert_eq!(last_activity("", 80), None);
}

/// A record still being written at the end of a live run file is
/// not shown: the activity is the last complete record's.
#[test]
fn a_half_written_last_record_is_not_the_activity() {
    let said = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ris claim I-3"}}]}}"#;
    let partial = r#"{"type":"assistant","message":{"content":[{"ty"#;
    let run = format!("{said}\n{partial}");
    assert_eq!(
        last_activity(&run, 80).as_deref(),
        Some("→ Bash ris claim I-3")
    );
    assert_eq!(last_activity(partial, 80), None);
}

/// What a seat last did is the last line of its rendered record with
/// anything on it, trimmed; a record of blank lines has none.
#[test]
fn the_last_shown_line_skips_blank_lines_and_trims() {
    assert_eq!(
        last_shown_line("→ Bash ls\n  exit 0  \n\n   \n"),
        Some("exit 0")
    );
    assert_eq!(last_shown_line("\n  \n\t\n"), None);
    assert_eq!(last_shown_line(""), None);
}

/// A seat's latest run is its highest-numbered run file; another
/// seat's files, and names that only start the same, are not it.
#[test]
fn the_latest_run_is_the_highest_numbered() {
    let dir = crate::scratch::dir("latest-run");
    assert_eq!(latest_run(&dir, "rook"), None);
    for f in [
        "rook-2.jsonl",
        "rook-10.jsonl",
        "rooky-99.jsonl",
        "heron-50.jsonl",
    ] {
        std::fs::write(dir.join(f), "").unwrap();
    }
    assert_eq!(latest_run(&dir, "rook"), Some(dir.join("rook-10.jsonl")));
    assert_eq!(latest_run(&dir.join("absent"), "rook"), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A line that reaches the file in two writes is read once, whole,
/// after its second write; a last line without a newline is read
/// only when the writer has finished.
#[test]
fn a_line_written_in_two_parts_is_read_once_whole() {
    let line = r#"{"type":"result","subtype":"success"}"#;
    let (half, rest) = line.split_at(10);
    // The file as it stands after each write.
    let first = format!("first\n{half}");
    let (got, at) = lines_from(&first, 0, false);
    assert_eq!(got, ["first"]);
    assert_eq!(at, 6);
    let whole = format!("{first}{rest}\n");
    let (got, at) = lines_from(&whole, at, false);
    assert_eq!(got, [line]);
    assert_eq!(at, whole.len());
    assert_eq!(lines_from(&whole, at, false), (vec![], whole.len()));
    // The writer stopped mid-line: the end is read as it is.
    let cut = format!("{whole}cut");
    assert_eq!(lines_from(&cut, at, false).0, Vec::<&str>::new());
    assert_eq!(lines_from(&cut, at, true), (vec!["cut"], cut.len()));
}

/// The model a run's output gives, beside what its binding asked for
/// where that differs or was none; alone where the run's record cannot
/// be read; nothing where the output gives none.
#[test]
fn the_model_line_says_what_was_used_beside_what_was_asked() {
    let used = Some("claude-opus-5-5");
    assert_eq!(
        model_line(used, Some(Some("claude-opus-5-5"))).as_deref(),
        Some("model: claude-opus-5-5")
    );
    assert_eq!(
        model_line(used, Some(Some("opus"))).as_deref(),
        Some("model: claude-opus-5-5 (its binding asked for opus)")
    );
    assert_eq!(
        model_line(used, Some(None)).as_deref(),
        Some("model: claude-opus-5-5 (the tool's default: its binding gives none)")
    );
    assert_eq!(
        model_line(used, None).as_deref(),
        Some("model: claude-opus-5-5")
    );
    assert_eq!(model_line(None, Some(Some("opus"))), None);
    assert_eq!(model_line(None, Some(None)), None);
}

/// `ris logs` puts the model and what the run loaded of the person's
/// setup at the top of a run, once, however the run's lines arrive; a
/// run whose output has not given them yet has neither. A run of a tool
/// whose output gives neither says so at its top.
#[test]
fn a_run_that_names_its_model_shows_it_first_and_once() {
    let init = r#"{"type":"system","subtype":"init","model":"claude-fable-5-2","plugins":[{"name":"notes","path":"cache/notes"}],"mcp_servers":[]}"#;
    let said =
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"claiming I-3"}]}}"#;
    let (first, named) = shown_lines(&Claude, &[init, said], Some(None), false);
    assert_eq!(
        first,
        [
            "model: claude-fable-5-2 (the tool's default: its binding gives none)",
            "plugins: notes; MCP servers: none",
            "claiming I-3"
        ]
    );
    assert!(named);
    let (later, _) = shown_lines(&Claude, &[said], Some(None), named);
    assert_eq!(later, ["claiming I-3"]);

    // A run whose output gives none shows only its lines, and leaves
    // the top to be shown should a later line give it.
    let (shown, named) = shown_lines(&Claude, &[said], Some(Some("opus")), false);
    assert_eq!(shown, ["claiming I-3"]);
    assert!(!named);
    let (shown, named) = shown_lines(&Claude, &[], None, named);
    assert_eq!(shown, Vec::<String>::new());
    assert!(!named);

    // The other tool's output gives neither, and says so once.
    let codex = crate::adapter::named(Some("codex")).unwrap();
    let ran = r#"{"type":"item.completed","item":{"id":"0","type":"agent_message","text":"done"}}"#;
    let (shown, named) = shown_lines(codex, &[ran], Some(None), false);
    assert_eq!(
        shown,
        [
            "plugins and MCP servers: not listed in this tool's output",
            "done"
        ]
    );
    assert!(named);
    assert_eq!(shown_lines(codex, &[ran], Some(None), named).0, ["done"]);
}

/// The setup line lists each plugin and MCP server, or none of either.
#[test]
fn the_setup_line_names_what_was_loaded() {
    let setup = crate::adapter::Setup {
        plugins: vec!["a".into(), "b".into()],
        mcp_servers: vec!["docs".into()],
    };
    assert_eq!(setup_line(Some(&setup)), "plugins: a, b; MCP servers: docs");
    assert_eq!(
        setup_line(Some(&crate::adapter::Setup::default())),
        "plugins: none; MCP servers: none"
    );
}

#[test]
fn the_files_that_set_limits_are_denied_by_absolute_path() {
    let p = protected(
        Path::new("/r"),
        Path::new("/r/.osiris/OSIRIS.md"),
        Path::new("/r-rook"),
    );
    let d = deny_edits(&p);
    for want in [
        "Edit(//r/.osiris/config.toml)",
        "Edit(//r/.osiris/checks.toml)",
        "Edit(//r/.osiris/tools.toml)",
        "Edit(//r/.osiris/OSIRIS.md)",
        "Edit(//r-rook/CLAUDE.local.md)",
        "Edit(//r/.osiris/after-merge)",
        "Edit(//r/.osiris/after-merge-cargo)",
        "Edit(//r/.osiris/.cargo)",
    ] {
        assert!(d.contains(&want.to_owned()), "{want} in {d:?}");
    }
    // Every rules file an agent loads, in both places, whatever the
    // rules path is and whether or not the files exist.
    let p = protected(
        Path::new("/r"),
        Path::new("/r/OSIRIS.md"),
        Path::new("/r-rook"),
    );
    for base in ["/r", "/r-rook"] {
        for f in crate::adapter::rules_files() {
            let want = Path::new(base).join(f);
            assert!(p.contains(&want), "{} in {p:?}", want.display());
        }
    }
    assert!(p.contains(&PathBuf::from("/r/.osiris/OSIRIS.md")));
    let unique: Vec<_> = p.iter().cloned().dedup().collect();
    assert_eq!(unique, p, "each path once");
}

#[test]
fn what_cargo_reads_as_configuration_in_its_home_is_denied() {
    let home = Path::new("/h/.cargo");
    let d = deny_edits(&cargo_protected(home));
    for want in [
        "Edit(//h/.cargo/config.toml)",
        "Edit(//h/.cargo/config)",
        "Edit(//h/.cargo/credentials.toml)",
        "Edit(//h/.cargo/credentials)",
        "Edit(//h/.cargo/bin)",
        "Edit(//h/.cargo/env)",
        "Edit(//h/.cargo/env.fish)",
        "Edit(//h/.cargo/env.nu)",
        "Edit(//h/.cargo/env.tcsh)",
        "Edit(//h/.cargo/env.ps1)",
        "Edit(//h/.cargo/env.xsh)",
    ] {
        assert!(d.contains(&want.to_owned()), "{want} in {d:?}");
    }
    // The build cache beside them is not.
    assert!(!d.iter().any(|e| e.contains("registry")), "{d:?}");
}

#[test]
fn cargo_s_home_is_where_its_variable_says_else_under_the_home_directory() {
    let home = Some(Path::new("/h"));
    assert_eq!(
        cargo_home(Some("/c".into()), home),
        Some(PathBuf::from("/c"))
    );
    assert_eq!(cargo_home(None, home), Some(PathBuf::from("/h/.cargo")));
    // Set to nothing, it gives no directory.
    assert_eq!(
        cargo_home(Some("".into()), home),
        Some(PathBuf::from("/h/.cargo"))
    );
    assert_eq!(cargo_home(None, None), None);
}

#[test]
fn each_role_is_told_when_to_stop() {
    for role in Role::ALL.iter().copied() {
        let p = prompt("rook", role);
        assert!(p.contains("RIS_AGENT is set to rook"), "{p}");
        // What the cold-start drill (crate::drill) holds a seat to.
        assert!(
            p.contains("`ris inbox`, `ris ready` and `ris report`, run first"),
            "{p}"
        );
        // Each of them on its own, so a seat reads what each printed.
        assert!(
            p.contains(
                "run first, each as a command of its own and not joined to \
                 another with `;`, `&&` or a pipe"
            ),
            "{p}"
        );
        assert!(p.contains("refused because you are paused"), "{p}");
        assert!(!p.contains("person action"), "{p}");
    }
    // A seat that takes work stops for want of it only on its queue's
    // word, read from the command run alone.
    for role in [Role::Lead, Role::Builder] {
        let p = prompt("rook", role);
        assert!(
            p.contains(
                "Stop for want of work only when `ris decision follow-ups` lists \
                 nothing for you to take and `ris ready`, run as a command \
                 of its own, says `nothing ready`"
            ),
            "{p}"
        );
        assert!(!p.contains("nothing left for you"), "{p}");
    }
    assert!(
        prompt("wren", Role::Auditor)
            .contains("only when `ris audit`, run as a command of its own, lists nothing")
    );
    assert!(prompt("wren", Role::Auditor).contains("Never write to the tree"));
    assert!(prompt("kite", Role::Advisor).contains("never write to the tree"));
}

/// Every seat but the auditor reads the follow-up queue and follows up
/// what no seat is following; the auditor's queue is `ris audit`.
#[test]
fn the_seats_that_follow_decisions_up_are_told_the_queue() {
    for role in [Role::Lead, Role::Builder, Role::Advisor] {
        let p = prompt("rook", role);
        assert!(p.contains("`ris decision follow-ups`"), "{p}");
        assert!(
            p.contains("follow up each taken decision no seat is following up"),
            "{p}"
        );
    }
    for role in [Role::Lead, Role::Builder] {
        let p = prompt("rook", role);
        assert!(p.contains("When you start and between items"), "{p}");
        assert!(p.contains("`ris item add --carries`"), "{p}");
        assert!(p.contains("`ris decision followed`"), "{p}");
    }
    assert!(!prompt("wren", Role::Auditor).contains("follow-ups"));
}

#[test]
fn writers_are_told_the_decision_rule_and_the_auditor_its_scope() {
    for role in [Role::Lead, Role::Builder] {
        let p = prompt("rook", role);
        assert!(
            p.contains("(a new event, a new JSON key) is mechanical"),
            "{p}"
        );
        assert!(p.contains("renaming"), "{p}");
        // The four-step process: a queued decision waits for the
        // review and never stops the seat.
        assert!(p.contains("never stops you: take another item"), "{p}");
        assert!(p.contains("person's review"), "{p}");
    }
    // No prompt sends a seat to wait for a check-in.
    for role in Role::ALL.iter().copied() {
        assert!(!prompt("rook", role).contains("check-in"));
    }
    let p = prompt("wren", Role::Auditor);
    assert!(p.contains("the open phase's items"), "{p}");
}

#[test]
fn an_advisor_reads_and_runs_ris_and_nothing_more() {
    let g = GitDirs {
        common: PathBuf::from("/r/.git"),
        own: None,
    };
    let w = writable(Path::new("/r"), Role::Advisor, Some(&g));
    assert_eq!(w, vec![PathBuf::from("/r/.osiris")]);
    for role in Role::ALL.iter().copied() {
        assert_eq!(Role::parse(role.as_str()), Some(role));
    }
}

#[test]
fn a_writing_seat_writes_what_git_commits_need_and_never_hooks_or_config() {
    let g = GitDirs {
        common: PathBuf::from("/r/.git"),
        own: Some(PathBuf::from("/r/.git/worktrees/r-rook")),
    };
    let w = writable(Path::new("/r"), Role::Builder, Some(&g));
    for want in [
        "/r/.git/objects",
        "/r/.git/refs",
        "/r/.git/logs",
        "/r/.git/packed-refs.lock",
        "/r/.git/worktrees/r-rook",
    ] {
        assert!(w.contains(&PathBuf::from(want)), "{want} in {w:?}");
    }
    assert!(
        !w.contains(&g.common),
        "never the git directory whole: {w:?}"
    );
    for w in &w {
        assert!(
            !w.starts_with("/r/.git/hooks")
                && !w.starts_with("/r/.git/config")
                && !w.starts_with("/r/.git/info")
                && !w.starts_with("/r/.git/worktrees/r-heron"),
            "{} is writable",
            w.display()
        );
    }
    let d = git_protected(&g, Path::new("/r-rook"));
    for want in [
        "/r/.git/hooks",
        "/r/.git/config",
        "/r/.git/info",
        "/r/.git/worktrees/r-rook/commondir",
        "/r/.git/worktrees/r-rook/gitdir",
        "/r/.git/worktrees/r-rook/config.worktree",
        "/r-rook/.git",
    ] {
        assert!(d.contains(&PathBuf::from(want)), "{want} in {d:?}");
    }
    // In the main checkout there is no worktree entry to protect.
    let main = GitDirs {
        common: PathBuf::from("/r/.git"),
        own: None,
    };
    assert!(!git_protected(&main, Path::new("/r")).contains(&PathBuf::from("/r/.git")));
}
