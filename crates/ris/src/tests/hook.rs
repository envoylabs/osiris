use super::*;
use crate::adapter::claude::allowlist;
use crate::config::ChecksConfig;

/// A project's checks: one plain command and one of two commands
/// joined, which no reader takes as a plain command.
fn checks() -> ChecksConfig {
    toml::from_str(
        "[checks.test]\ncommand = \"cargo test --workspace\"\n\
         [checks.lint]\ncommand = \"cargo fmt --check && cargo clippy\"\n",
    )
    .unwrap()
}

/// The limits of a seat of `role` in a project with `checks()` and
/// `extra` in `[runner.allow]`, by the list the first adapter renders.
fn limits(role: Role, extra: &[&str]) -> Limits {
    let extra: Vec<String> = extra.iter().map(|s| (*s).to_owned()).collect();
    Limits {
        role,
        allow: allowlist(role, &checks(), &extra),
        protected: vec![
            PathBuf::from("/repo/.osiris/config.toml"),
            PathBuf::from("/repo-rook/AGENTS.md"),
            PathBuf::from("/repo/.git/hooks"),
        ],
        closed: vec![".codex".into()],
    }
}

/// A shell command as the tool gives it to the hook.
fn bash(command: &str) -> Value {
    bash_of(json!(command))
}

/// A shell command as the tool gives it to the hook, whatever form its
/// command takes: a string, or a list of arguments.
fn bash_of(command: Value) -> Value {
    json!({
        "session_id": "s", "cwd": "/repo-rook", "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_use_id": "t",
        "tool_input": { "command": command },
    })
}

/// A file edit as the tool gives it to the hook.
fn patch(body: &str) -> Value {
    json!({
        "cwd": "/repo-rook", "hook_event_name": "PreToolUse",
        "tool_name": "apply_patch",
        "tool_input": { "command": format!("*** Begin Patch\n{body}\n*** End Patch") },
    })
}

fn allowed(limits: &Limits, call: &Value) -> bool {
    decide(limits, call) == Verdict::Allowed
}

/// Why a call is refused; a panic when it is allowed.
fn why(limits: &Limits, call: &Value) -> String {
    match decide(limits, call) {
        Verdict::Refused(reason) => reason,
        Verdict::Allowed => panic!("{call} is refused"),
    }
}

#[test]
fn a_writing_seat_runs_ris_git_and_the_checks() {
    let builder = limits(Role::Builder, &[]);
    for command in [
        "ris claim I-7",
        "ris",
        "git status",
        "git commit -m \"feat(hook): refuse it\" -m \"Item: I-7\nAgent: rook\"",
        "cargo test --workspace",
        // A check of two commands joined, exactly as the project wrote it.
        "cargo fmt --check && cargo clippy",
        "  ris ready  ",
    ] {
        assert!(allowed(&builder, &bash(command)), "{command}");
    }
}

#[test]
fn anything_outside_the_list_is_refused() {
    let builder = limits(Role::Builder, &[]);
    for command in [
        "curl example.org",
        "rm -r target",
        // Not the check: more after it, or less of it.
        "cargo test --workspace --no-fail-fast",
        "cargo test",
        // A program whose name only begins as an allowed one does.
        "rismore ready",
        "/usr/bin/git status",
    ] {
        let said = why(&builder, &bash(command));
        assert!(said.starts_with("refused by osiris: "), "{said}");
        assert!(
            said.contains("not a command a builder seat may run"),
            "{said}"
        );
        assert!(said.contains("`ris ...`"), "{said}");
        assert!(said.contains("`cargo test --workspace`"), "{said}");
    }
}

#[test]
fn a_command_not_read_as_plain_is_refused_though_it_begins_allowed() {
    let builder = limits(Role::Builder, &[]);
    for command in [
        "ris ready; curl example.org",
        "ris ready | sh",
        "git log > /repo/.osiris/config.toml",
        "ris send wren \"$(cat secret)\"",
        "ris ready\ncurl example.org",
        // The check of two commands joined, with a third joined on.
        "cargo fmt --check && cargo clippy && rm -r x",
    ] {
        let said = why(&builder, &bash(command));
        assert!(said.contains("not read as one plain command"), "{said}");
    }
}

/// A command refused for its form may be one the role is allowed, sent
/// in a form the hook does not read: the refusal says what in the form
/// was refused and to send plain commands, and never to stop.
#[test]
fn a_refusal_for_form_says_to_send_plain_commands_and_not_to_stop() {
    let builder = limits(Role::Builder, &[]);
    for (command, what) in [
        ("ris inbox\nris ready", "line break"),
        ("ris ready | head", "`|`"),
        ("ris inbox && ris ready", "`&`"),
    ] {
        let said = why(&builder, &bash(command));
        assert!(said.contains(what), "{said}");
        assert!(said.contains("one plain command a call"), "{said}");
        assert!(said.contains("not a reason to stop"), "{said}");
        assert!(!said.contains("then stop"), "{said}");
        assert!(!said.contains("ris seat fault"), "{said}");
    }
}

/// A command outside the role's list names the list, says to go on
/// with a listed command, and where the work needs what was refused, to
/// record a setup fault and release the item before stopping.
#[test]
fn a_refusal_outside_the_list_names_the_list_the_fault_and_the_release() {
    let said = why(&limits(Role::Builder, &[]), &bash("curl example.org"));
    assert!(said.contains("`ris ...`"), "{said}");
    assert!(said.contains("Go on with an allowed command"), "{said}");
    assert!(said.contains("`ris seat fault"), "{said}");
    assert!(said.contains("`ris release I-n`"), "{said}");
    let fault = said.find("ris seat fault").unwrap();
    let release = said.find("ris release").unwrap();
    let stop = said.find("then stop").unwrap();
    assert!(fault < release && release < stop, "{said}");
}

#[test]
fn ris_agent_set_in_front_of_ris_is_refused() {
    for role in [Role::Builder, Role::Advisor] {
        let said = why(
            &limits(role, &[]),
            &bash("RIS_AGENT=person ris decide D-1 0"),
        );
        assert!(said.contains("RIS_AGENT may not be set in front"), "{said}");
    }
    let said = why(
        &limits(Role::Builder, &[]),
        &bash("env RIS_AGENT=person ris decide D-1 0"),
    );
    assert!(
        said.contains("not a command a builder seat may run"),
        "{said}"
    );
}

/// Every variable that decides who is acting is refused in front of a
/// command as RIS_AGENT is: never to be set, not merely badly formed.
#[test]
fn an_identity_variable_set_in_front_of_ris_is_refused_as_never_to_be_set() {
    for var in crate::drill::IDENTITY {
        let said = why(
            &limits(Role::Builder, &[]),
            &bash(&format!("{var}=x ris claim I-3")),
        );
        assert!(
            said.contains(&format!("{var} may not be set in front")),
            "{said}"
        );
        assert!(said.contains("never to act as another seat"), "{said}");
    }
}

/// Only a seat that claims items is told to release one: an auditor or
/// an advisor holds none and is refused `ris release`.
#[test]
fn only_a_seat_that_holds_items_is_told_to_release_one() {
    for (role, told) in [
        (Role::Lead, true),
        (Role::Builder, true),
        (Role::Auditor, false),
        (Role::Advisor, false),
    ] {
        let said = why(&limits(role, &[]), &bash("curl example.org"));
        assert!(said.contains("`ris seat fault"), "{said}");
        assert!(said.contains("then stop"), "{said}");
        assert_eq!(said.contains("ris release"), told, "{said}");
        let prompt = crate::runner::prompt("finch", role);
        assert!(prompt.contains("`ris seat fault"), "{prompt}");
        assert_eq!(prompt.contains("ris release"), told, "{prompt}");
    }
}

/// Both tools hold a role to the same commands: an auditor reads
/// history and writes none, and an advisor runs only `ris`.
#[test]
fn each_role_is_held_to_its_own_list() {
    let auditor = limits(Role::Auditor, &[]);
    assert!(allowed(&auditor, &bash("git log --oneline -3")));
    assert!(allowed(&auditor, &bash("git status")));
    assert!(allowed(&auditor, &bash("ris audit I-7")));
    assert!(!allowed(&auditor, &bash("git status --short")));
    assert!(!allowed(&auditor, &bash("git commit -m x")));
    assert!(!allowed(&auditor, &bash("cargo test --workspace")));

    let advisor = limits(Role::Advisor, &[]);
    assert!(allowed(&advisor, &bash("ris summary")));
    assert!(!allowed(&advisor, &bash("git status")));
}

/// Unknown to the documentation: whether a command reaches the hook as
/// written or wrapped in a shell. Wrapped, the command inside is judged.
#[test]
fn a_command_wrapped_in_a_shell_is_judged_by_what_is_inside() {
    let builder = limits(Role::Builder, &[]);
    assert!(allowed(&builder, &bash("bash -lc 'ris claim I-7'")));
    assert!(allowed(&builder, &bash("/bin/sh -c \"git status\"")));
    assert!(!allowed(&builder, &bash("bash -lc 'curl example.org'")));
    assert!(!allowed(
        &builder,
        &bash("bash -lc 'ris ready; curl example.org'")
    ));
    // One wrapper, not two, and not a shell given a script to run.
    assert!(!allowed(
        &builder,
        &bash("bash -lc \"bash -lc 'ris ready'\"")
    ));
    assert!(!allowed(&builder, &bash("bash script.sh")));

    // A command given as a list of arguments is those words.
    let call = |words: &[&str]| bash_of(json!(words));
    assert!(allowed(&builder, &call(&["bash", "-lc", "ris claim I-7"])));
    assert!(allowed(
        &builder,
        &call(&["git", "commit", "-m", "it's (done)"])
    ));
    assert!(!allowed(&builder, &call(&["curl", "example.org"])));
}

#[test]
fn the_project_s_additions_apply_as_far_as_they_are_read() {
    let builder = limits(
        Role::Builder,
        &[
            "Bash(cargo *)",
            "Bash(npm run test:*)",
            "Bash(make check)",
            "Bash(git * main)",
            "WebFetch(domain:docs.rs)",
            "mcp__notes",
        ],
    );
    assert!(allowed(&builder, &bash("cargo build -p ris")));
    assert!(allowed(&builder, &bash("npm run test unit")));
    assert!(allowed(&builder, &bash("make check")));
    assert!(!allowed(&builder, &bash("make install")));

    // A refusal names the entry the hook cannot read, and how to write
    // one it can; an entry for a tool this one does not have is not
    // about a command, and is left out.
    let said = why(&builder, &bash("make install"));
    assert!(said.contains("`Bash(git * main)`"), "{said}");
    assert!(said.contains("`Bash(command *)`"), "{said}");
    assert!(!said.contains("WebFetch"), "{said}");
    // With nothing unread, a refusal says nothing of the configuration.
    let said = why(&limits(Role::Builder, &[]), &bash("make install"));
    assert!(!said.contains("[runner.allow]"), "{said}");

    // `Bash` alone allows any command, as it does on the first tool.
    let open = limits(Role::Advisor, &["Bash"]);
    assert!(allowed(&open, &bash("make install")));
    assert!(allowed(&open, &bash("ris ready | cat")));
}

#[test]
fn an_mcp_tool_is_refused_unless_the_project_names_it() {
    let call = |tool: &str| json!({ "tool_name": tool, "tool_input": {} });
    let plain = limits(Role::Builder, &[]);
    let said = why(&plain, &call("mcp__notes__write"));
    assert!(said.contains("mcp__notes__write is not one a builder seat may use"));

    let named = limits(
        Role::Builder,
        &["mcp__notes", "mcp__web__fetch", "mcp__db__*"],
    );
    assert!(allowed(&named, &call("mcp__notes__write")));
    assert!(allowed(&named, &call("mcp__web__fetch")));
    assert!(allowed(&named, &call("mcp__db__query")));
    assert!(!allowed(&named, &call("mcp__web__post")));
    assert!(!allowed(&named, &call("mcp__notesmore__write")));
    // A tool of no kind the hook knows is refused.
    assert!(!allowed(&named, &call("web_search")));
    assert!(!allowed(&named, &json!({ "tool_input": {} })));
}

#[test]
fn a_writing_seat_edits_files_and_never_one_that_sets_its_limits() {
    let builder = limits(Role::Builder, &[]);
    assert!(allowed(
        &builder,
        &patch("*** Add File: src/new.rs\n+fn new() {}\n*** Update File: src/lib.rs\n@@\n-a\n+b")
    ));
    for body in [
        // By its own path, relative to where the seat works.
        "*** Update File: AGENTS.md\n@@\n-a\n+b",
        "*** Delete File: ./src/../AGENTS.md",
        // By an absolute path, and through a way round.
        "*** Update File: /repo/.osiris/config.toml\n@@\n-a\n+b",
        "*** Add File: ../repo-rook/../repo/.osiris/config.toml\n+x",
        // Moved onto, with an allowed file beside it.
        "*** Update File: src/lib.rs\n*** Move to: AGENTS.md\n@@\n-a\n+b",
        // Inside a protected directory, and inside one closed by name.
        "*** Add File: /repo/.git/hooks/pre-commit\n+x",
        "*** Add File: .codex/hooks.json\n+{}",
        "*** Add File: sub/.codex/config.toml\n+x",
    ] {
        let said = why(&builder, &patch(body));
        assert!(said.contains("sets a seat's limits"), "{body}: {said}");
    }
    // A file whose name only begins as a protected one does is not it.
    assert!(allowed(&builder, &patch("*** Add File: AGENTS.md.bak\n+x")));

    // An edit the hook cannot read is refused: no file named, or a
    // relative one with nowhere to put it.
    let said = why(&builder, &patch("nothing here"));
    assert!(said.contains("could not read which files"), "{said}");
    let nowhere = Value::Object(
        patch("*** Add File: src/new.rs\n+x")
            .as_object()
            .unwrap()
            .iter()
            .filter(|(key, _)| key.as_str() != "cwd")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    );
    assert!(why(&builder, &nowhere).contains("could not tell where"));
}

#[test]
fn a_seat_that_does_not_write_the_tree_edits_nothing() {
    for role in [Role::Auditor, Role::Advisor] {
        let said = why(&limits(role, &[]), &patch("*** Add File: notes.md\n+x"));
        assert!(said.contains("seat does not edit files"), "{said}");
    }
    // An addition with a path is not read, and the refusal says so.
    let said = why(
        &limits(Role::Auditor, &["Edit(docs/**)"]),
        &patch("*** Add File: docs/notes.md\n+x"),
    );
    assert!(said.contains("`Edit(docs/**)`"), "{said}");
}

#[test]
fn the_limits_survive_the_command_line_as_one_plain_word() {
    let plain = limits(Role::Lead, &["Bash(it's \"odd\" *)"]);
    let held = Limits {
        protected: [
            plain.protected.clone(),
            vec![PathBuf::from("/a dir/with 'quotes'")],
        ]
        .concat(),
        ..plain
    };
    let word = held.encoded();
    assert!(word.chars().all(|c| c.is_ascii_hexdigit()), "{word}");
    assert_eq!(Limits::decoded(&word), Some(held));
    for bad in ["", "zz", "7b7", "7b7d", "é!"] {
        assert_eq!(Limits::decoded(bad), None, "{bad}");
    }
}

/// The hook's answer, from input of the documented shape.
#[test]
fn a_refusal_is_answered_in_the_tool_s_shape_and_an_allowed_call_with_nothing() {
    let word = limits(Role::Builder, &[]).encoded();
    let verdict = respond(&word, &bash("ris ready").to_string());
    assert_eq!(verdict, Verdict::Allowed);
    assert_eq!(answer(&verdict), None);

    let verdict = respond(&word, &bash("curl example.org").to_string());
    let said = answer(&verdict).expect("a refusal is answered");
    let out = &said["hookSpecificOutput"];
    assert_eq!(out["hookEventName"], "PreToolUse");
    assert_eq!(out["permissionDecision"], "deny");
    let reason = out["permissionDecisionReason"].as_str().unwrap();
    assert!(reason.contains("`curl example.org`"), "{reason}");
    assert!(reason.contains("Do not work around it"), "{reason}");
}

/// Where the hook runs and cannot decide, it refuses.
#[test]
fn limits_or_a_call_that_cannot_be_read_refuse() {
    let word = limits(Role::Builder, &[]).encoded();
    for (limits, input) in [
        ("not the limits", bash("ris ready").to_string()),
        (word.as_str(), "not json".to_owned()),
        (word.as_str(), String::new()),
        (word.as_str(), json!({ "tool_name": "Bash" }).to_string()),
    ] {
        assert!(
            matches!(respond(limits, &input), Verdict::Refused(_)),
            "{limits} {input}"
        );
    }
}

/// A long command is quoted back cut, on one line.
#[test]
fn a_refusal_quotes_a_long_command_cut() {
    let long = format!("curl {}", "x".repeat(500));
    let said = why(&limits(Role::Builder, &[]), &bash(&long));
    assert!(said.contains('…'), "{said}");
    assert!(!said.contains(&"x".repeat(200)), "{said}");
}

/// A seat reads a file with `cat` where its own read list has it, and a
/// seat of the same role without it is refused: the hook holds each seat
/// to what the configuration allows it (`RunnerConfig::allowed`), not to
/// its role's list alone.
#[test]
fn a_seat_reads_with_what_its_own_list_allows() {
    let runner = crate::config::RunnerConfig::default();
    let seat = |allow_read: &[&str]| crate::config::AgentConfig {
        role: Role::Builder,
        runner: Some("codex".into()),
        model: None,
        reasoning: None,
        person_setup: None,
        allow_read: allow_read.iter().map(|s| (*s).to_owned()).collect(),
        allow_write: Vec::new(),
        start: true,
        hold_back: std::collections::BTreeMap::new(),
    };
    let limits_of = |cfg: &crate::config::AgentConfig| {
        let extra = runner.allowed(cfg);
        let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
        limits(Role::Builder, &extra)
    };
    let reads = limits_of(&seat(&["Bash(cat *)", "Bash(ls *)"]));
    let cannot = limits_of(&seat(&[]));
    for command in ["cat src/lib.rs", "ls", "ls crates"] {
        assert!(allowed(&reads, &bash(command)), "{command}");
        assert!(!allowed(&cannot, &bash(command)), "{command}");
    }
    assert!(!allowed(&reads, &bash("sed -n 1,5p src/lib.rs")));
}
