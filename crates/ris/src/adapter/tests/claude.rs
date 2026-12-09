use super::*;

fn checks() -> ChecksConfig {
    ChecksConfig::parse("[checks.test]\ncommand = \"cargo test\"\n").unwrap()
}

/// A result record as Claude Code writes it, with only the keys read.
fn result(is_error: bool, said: &str) -> String {
    serde_json::json!({
        "type": "result",
        "subtype": "success",
        "is_error": is_error,
        "result": said,
    })
    .to_string()
}

#[test]
fn a_run_s_end_is_read_from_its_last_result_record() {
    let start = r#"{"type":"system","subtype":"init"}"#;
    // The usage limit, with when it resets in the tool's own words.
    let limit = result(true, "You've hit your 5-hour limit · resets 3:20am (UTC)");
    assert_eq!(
        run_end(&format!("{start}\n{limit}\n")),
        RunEnd::UsageLimit {
            resets: Some("3:20am (UTC)".into())
        }
    );
    // Said without a time, it is still the limit.
    assert_eq!(
        run_end(&result(true, "Usage limit reached.")),
        RunEnd::UsageLimit { resets: None }
    );
    assert_eq!(run_end(&result(true, "API Error: 500")), RunEnd::Error);
    // A finished run, though its text mentions a limit.
    assert_eq!(
        run_end(&result(
            false,
            "I stopped: you've hit your limit of patience"
        )),
        RunEnd::Finished
    );
    // The last result counts; output after it that is not JSON is
    // passed over.
    let done = result(false, "nothing left");
    assert_eq!(
        run_end(&format!("{limit}\n{done}\nplain text\n")),
        RunEnd::Finished
    );
    // Cut off before any result, or a program that writes none.
    assert_eq!(run_end(&format!("{start}\n")), RunEnd::NoResult);
    assert_eq!(run_end("hello from rook\n"), RunEnd::NoResult);
}

#[test]
fn an_auditor_cannot_edit_and_a_builder_can_run_its_checks() {
    let a = allowlist(Role::Auditor, &checks(), &[]);
    assert!(a.contains(&"Bash(ris *)".to_owned()));
    assert!(
        !a.iter()
            .any(|t| t == "Edit" || t == "Write" || t == "Bash(git *)")
    );
    assert!(!a.contains(&"Bash(cargo test)".to_owned()));
    let b = allowlist(Role::Builder, &checks(), &["Bash(cargo *)".to_owned()]);
    for t in [
        "Edit",
        "Write",
        "Bash(git *)",
        "Bash(cargo test)",
        "Bash(cargo *)",
    ] {
        assert!(b.contains(&t.to_owned()), "{t}");
    }
    // Additions add; they never duplicate.
    let again = allowlist(Role::Builder, &checks(), &["Edit".to_owned()]);
    assert_eq!(again.iter().filter(|t| *t == "Edit").count(), 1);
}

#[test]
fn an_advisor_reads_and_runs_ris_and_nothing_more() {
    let a = allowlist(Role::Advisor, &checks(), &[]);
    assert_eq!(a, READ.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
}

#[test]
fn the_sandbox_has_no_way_out() {
    let s: serde_json::Value =
        serde_json::from_str(&sandbox_settings(&["x".into()], &["y".into()], &[])).unwrap();
    assert_eq!(s["sandbox"]["filesystem"]["denyWrite"], json!(["y"]));
    assert_eq!(s["sandbox"]["enabled"], true);
    assert_eq!(s["sandbox"]["failIfUnavailable"], true);
    assert_eq!(s["sandbox"]["allowUnsandboxedCommands"], false);
    assert_eq!(s["sandbox"]["network"]["allowedDomains"], json!([]));
}

#[test]
fn claude_is_refused_rather_than_asked() {
    let args = claude_args(
        "go",
        &["Read".into(), "Bash(ris *)".into()],
        &["Edit(//r/c)".into()],
        "{}",
        Some("m"),
    );
    assert!(
        args.windows(2)
            .any(|w| w[0] == "--disallowedTools" && w[1] == "Edit(//r/c)")
    );
    let has = |a: &str, b: &str| args.windows(2).any(|w| w[0] == a && w[1] == b);
    assert!(has("-p", "go"));
    assert!(has("--permission-mode", "dontAsk"));
    assert!(has("--permission-prompts", "none"));
    assert!(has("--allowedTools", "Read,Bash(ris *)"));
    assert!(has("--settings", "{}"));
    assert!(has("--model", "m"));
    assert!(!args.iter().any(|a| a.contains("skip-permissions")));
}

#[test]
fn a_stream_reads_as_what_was_said_and_done() {
    let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"claiming I-3"},{"type":"tool_use","name":"Bash","input":{"command":"ris claim I-3"}}]}}"#;
    assert_eq!(
        render_line(said).unwrap(),
        "claiming I-3\n→ Bash ris claim I-3"
    );
    assert_eq!(render_line(r#"{"type":"system","subtype":"init"}"#), None);
    assert_eq!(
        render_line(r#"{"type":"result","subtype":"success"}"#).unwrap(),
        "== success =="
    );
    assert_eq!(render_line("plain text").unwrap(), "plain text");
}

/// The adapter's command line is its parts put together from the
/// inputs every tool is given: nothing is allowed, denied or made
/// writable that the inputs do not say.
#[test]
fn the_command_line_is_built_from_the_inputs_alone() {
    let protected = [PathBuf::from("/r/.osiris/config.toml")];
    let write = ["/r/.osiris".to_owned()];
    let network = ["crates.example".to_owned()];
    let extra = ["Bash(make:*)".to_owned()];
    let args = Claude.args(&Inputs {
        prompt: "go",
        role: Role::Builder,
        checks: &checks(),
        allow: &extra,
        write: &write,
        protected: &protected,
        network: &network,
        model: None,
    });
    assert_eq!(
        args,
        claude_args(
            "go",
            &allowlist(Role::Builder, &checks(), &extra),
            &deny_edits(&protected),
            &sandbox_settings(&write, &["/r/.osiris/config.toml".to_owned()], &network),
            None,
        )
    );
}

/// The adapter's own name, its program from the configuration, and its
/// readers, which are the functions above.
#[test]
fn the_adapter_names_itself_and_takes_its_program_from_the_configuration() {
    assert_eq!(Claude.name(), "claude");
    let mut runner = RunnerConfig::default();
    assert_eq!(Claude.program(&runner), "claude");
    runner.program = "a-stand-in".to_owned();
    assert_eq!(Claude.program(&runner), "a-stand-in");
    let used = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"reading"},{"type":"tool_use","name":"Read","input":{"file_path":"a.rs"}}]}}"#;
    assert_eq!(
        Claude.tool_uses(&format!("not json\n{used}\n")),
        vec![ToolUse {
            name: "Read".to_owned(),
            input: json!({"file_path": "a.rs"}),
        }]
    );
    assert_eq!(
        Claude.render_line(used).as_deref(),
        Some("reading\n→ Read a.rs")
    );
    assert_eq!(Claude.run_end(used), RunEnd::NoResult);
}
