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
            resets: Some("3:20am (UTC)".into()),
            resets_at: None,
        }
    );
    // Said without a time, it is still the limit.
    assert_eq!(
        run_end(&result(true, "Usage limit reached.")),
        RunEnd::UsageLimit {
            resets: None,
            resets_at: None,
        }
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

/// An error result as Claude Code writes it with the kind of error the
/// service gave or the tool met (`api_error`), with only the keys read.
fn api_error(kind: &str, said: &str) -> String {
    serde_json::json!({
        "type": "result",
        "subtype": "success",
        "is_error": true,
        "api_error_status": null,
        "api_error": kind,
        "result": said,
    })
    .to_string()
}

#[test]
fn a_run_that_could_not_reach_its_service_is_told_apart_by_its_result_s_api_error() {
    // The result as seen in this project's run files.
    let said = "API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)";
    assert_eq!(
        run_end(&api_error("connection_failed", said)),
        RunEnd::Unreachable
    );
    // By the field, not the words: the same words under another kind of
    // error, or with none named, are an error of another kind.
    assert_eq!(run_end(&api_error("no_response", said)), RunEnd::Error);
    assert_eq!(run_end(&result(true, said)), RunEnd::Error);
    // A usage limit names its own kind, and stays a usage limit.
    assert!(matches!(
        run_end(&api_error(
            "usage_limit_reached",
            "You've hit your 5-hour limit · resets 3:20am (UTC)"
        )),
        RunEnd::UsageLimit { .. }
    ));
    // The last result counts: a run that went on after such a result and
    // finished is finished.
    let done = result(false, "nothing left");
    assert_eq!(
        run_end(&format!(
            "{}\n{done}\n",
            api_error("connection_failed", said)
        )),
        RunEnd::Finished
    );
}

/// A rate-limit line as Claude Code writes it, with only the keys read.
fn rate_limit(status: &str, resets_at: u64) -> String {
    serde_json::json!({
        "type": "rate_limit_event",
        "rate_limit_info": {"status": status, "resetsAt": resets_at, "rateLimitType": "five_hour"},
    })
    .to_string()
}

#[test]
fn a_usage_limit_s_reset_is_the_last_rejected_rate_limit_s_in_milliseconds() {
    let limit = result(true, "You've hit your 5-hour limit · resets 3:20am (UTC)");
    let run = [
        rate_limit("allowed", 1_794_405_000),
        rate_limit("allowed_warning", 1_794_508_800),
        rate_limit("rejected", 1_794_530_000),
        rate_limit("rejected", 1_794_540_000),
        rate_limit("allowed", 1_794_600_000),
        limit.clone(),
    ]
    .join("\n");
    assert_eq!(
        run_end(&run),
        RunEnd::UsageLimit {
            resets: Some("3:20am (UTC)".into()),
            resets_at: Some(1_794_540_000_000),
        }
    );
    // With no rejected line, the limit has no time to wait for.
    let warned = [rate_limit("allowed_warning", 1_794_508_800), limit].join("\n");
    assert_eq!(
        run_end(&warned),
        RunEnd::UsageLimit {
            resets: Some("3:20am (UTC)".into()),
            resets_at: None,
        }
    );
}

/// A rate-limit line whose `unifiedWindows` holds `windows`, each a
/// name, a utilization and a `resetsAt` in seconds.
fn windows_line(windows: &[(&str, f64, u64)]) -> String {
    let unified: serde_json::Map<String, serde_json::Value> = windows
        .iter()
        .map(|(name, used, resets)| {
            (
                (*name).to_owned(),
                serde_json::json!({"utilization": used, "resetsAt": resets, "status": "allowed"}),
            )
        })
        .collect();
    serde_json::json!({
        "type": "rate_limit_event",
        "rate_limit_info": {"status": "allowed", "resetsAt": 1_798_143_000,
                            "rateLimitType": "five_hour", "unifiedWindows": unified},
    })
    .to_string()
}

#[test]
fn an_accounts_usage_windows_are_read_by_the_tools_names_from_a_rate_limit_line() {
    let window = |name: &str, used: f64, resets_at: Option<u64>| crate::usage_windows::Window {
        name: name.to_owned(),
        used,
        resets_at,
        length_mins: None,
    };
    // Two seats on one tool, on models whose accounts report different
    // windows: each is read as its line gives it, by name.
    let fable = windows_line(&[
        ("seven_day_overage_included", 1.03, 1_798_574_400),
        ("five_hour", 0.37, 1_798_143_000),
        ("seven_day", 0.52, 1_798_574_400),
    ]);
    assert_eq!(
        Claude.usage_windows(&fable),
        Some(vec![
            window("five_hour", 0.37, Some(1_798_143_000_000)),
            window("seven_day", 0.52, Some(1_798_574_400_000)),
            window("seven_day_overage_included", 1.03, Some(1_798_574_400_000)),
        ])
    );
    let opus = windows_line(&[("five_hour", 0.02, 1_798_143_000)]);
    assert_eq!(
        Claude.usage_windows(&opus),
        Some(vec![window("five_hour", 0.02, Some(1_798_143_000_000))])
    );
    // A window with no reset is kept without one; one with no share
    // used is left out.
    let partial = serde_json::json!({
        "type": "rate_limit_event",
        "rate_limit_info": {"unifiedWindows": {"five_hour": {"utilization": 0.5},
                                               "seven_day": {"resetsAt": 1}}},
    })
    .to_string();
    assert_eq!(
        Claude.usage_windows(&partial),
        Some(vec![window("five_hour", 0.5, None)])
    );
    // A rate-limit line with no windows, and every other line, report
    // none.
    assert_eq!(
        Claude.usage_windows(&rate_limit("allowed", 1_794_405_000)),
        None
    );
    assert_eq!(Claude.usage_windows(&windows_line(&[])), None);
    assert_eq!(Claude.usage_windows(&result(false, "done")), None);
    assert_eq!(Claude.usage_windows("plain text"), None);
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
        "max",
        true,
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
    assert!(has("--effort", "max"));
    assert!(!args.iter().any(|a| a.contains("skip-permissions")));
}

/// With the person's setup loaded, nothing leaves it out; with it left
/// out, the user's settings, every MCP server and every skill are, and
/// the rules (CLAUDE.md) and the login are kept: neither `--safe-mode`
/// nor `--bare` is passed.
#[test]
fn the_person_s_setup_is_left_out_only_when_the_seat_says() {
    let args = |person_setup| claude_args("go", &[], &[], "{}", None, "medium", person_setup);
    let loaded = args(true);
    for flag in [
        "--setting-sources",
        "--strict-mcp-config",
        "--disable-slash-commands",
    ] {
        assert!(!loaded.iter().any(|a| a == flag), "{flag} in {loaded:?}");
    }
    let left_out = args(false);
    assert!(
        left_out
            .windows(2)
            .any(|w| w[0] == "--setting-sources" && w[1] == "project,local"),
        "{left_out:?}"
    );
    for flag in ["--strict-mcp-config", "--disable-slash-commands"] {
        assert!(left_out.iter().any(|a| a == flag), "{flag} in {left_out:?}");
    }
    for flag in ["--safe-mode", "--bare", "--mcp-config"] {
        assert!(
            !left_out.iter().any(|a| a == flag),
            "{flag} in {left_out:?}"
        );
    }
    // The rest of the command line is the same either way.
    let rest: Vec<&String> = left_out
        .iter()
        .filter(|a| !WITHOUT_PERSON_SETUP.contains(&a.as_str()))
        .collect();
    assert_eq!(rest, loaded.iter().collect::<Vec<_>>());
}

/// A run names what it loaded of the person's setup on its init line:
/// each plugin and MCP server by name, and nothing of their paths. A
/// run with no such line names nothing; an init line with neither list
/// names none of either.
#[test]
fn a_run_names_its_plugins_and_mcp_servers_on_its_init_line() {
    assert!(Claude.names_setup());
    let init = r#"{"type":"system","subtype":"init","model":"m","plugins":[{"name":"lsp-one","path":"cache/lsp-one/1.0.0","source":"lsp-one@market"},{"name":"notes","path":"cache/notes","source":"notes@market"}],"mcp_servers":[{"name":"docs","status":"connected","source":"plugin"},{"name":"tickets","status":"failed"}]}"#;
    assert_eq!(
        Claude.run_setup(init),
        Some(crate::adapter::Setup {
            plugins: vec!["lsp-one".into(), "notes".into()],
            mcp_servers: vec!["docs".into(), "tickets".into()],
        })
    );
    assert_eq!(
        Claude.run_setup(r#"{"type":"system","subtype":"init"}"#),
        Some(crate::adapter::Setup::default())
    );
    assert_eq!(
        Claude.run_setup(r#"{"type":"assistant","message":{"content":[]}}"#),
        None
    );
}

/// The levels a binding may name for this tool are the ones its help
/// lists for `--effort`, medium among them.
#[test]
fn the_reasoning_levels_are_those_effort_takes() {
    assert_eq!(
        Claude.reasoning_levels(),
        Some(&["low", "medium", "high", "xhigh", "max"][..])
    );
    assert!(
        Claude
            .reasoning_levels()
            .unwrap()
            .contains(&crate::adapter::DEFAULT_REASONING)
    );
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

/// A run names its model on its first line, the `system` line of
/// subtype `init`, in the shape Claude Code writes it (keys from a run
/// in this project, with the ones that hold a path or an account left
/// out). A run with no such line, or one naming no model, names none.
#[test]
fn a_run_names_its_model_on_its_init_line() {
    assert!(Claude.names_model());
    let init = r#"{"type":"system","subtype":"init","session_id":"s-1","model":"claude-fable-5-2","permissionMode":"dontAsk","claude_code_version":"2.1.322"}"#;
    let said = r#"{"type":"assistant","message":{"model":"claude-fable-5-2","content":[{"type":"text","text":"claiming I-3"}]}}"#;
    let run = format!("{init}\n{said}\n");
    assert_eq!(Claude.run_model(&run).as_deref(), Some("claude-fable-5-2"));
    // The model an assistant line carries is not the run's record.
    assert_eq!(Claude.run_model(said), None);
    assert_eq!(
        Claude.run_model(r#"{"type":"system","subtype":"init"}"#),
        None
    );
    assert_eq!(Claude.run_model("plain text\n"), None);
}

/// Rate-limit lines of the shape Claude Code prints, kept from runs:
/// while the limit allows the run they are bookkeeping, so a seat's
/// last activity is what it did before them.
const RATE_LIMITS_ALLOWED: &str =
    include_str!("../../../tests/fixtures/claude/rate_limits_allowed.jsonl");
/// A warning that a limit is near, then the limit reached.
const RATE_LIMITS_NEAR: &str =
    include_str!("../../../tests/fixtures/claude/rate_limits_near.jsonl");

#[test]
fn a_rate_limit_that_allows_the_run_is_bookkeeping() {
    let shown: Vec<String> = RATE_LIMITS_ALLOWED
        .lines()
        .filter_map(render_line)
        .collect();
    assert_eq!(shown, ["Running the checks.\n→ Bash cargo test"]);
    assert_eq!(
        crate::runner::last_activity(&Claude, RATE_LIMITS_ALLOWED, 60).as_deref(),
        Some("→ Bash cargo test")
    );
    assert_eq!(run_end(RATE_LIMITS_ALLOWED), RunEnd::NoResult);
}

#[test]
fn a_rate_limit_near_or_reached_is_said_in_words() {
    let shown: Vec<String> = RATE_LIMITS_NEAR.lines().filter_map(render_line).collect();
    assert_eq!(
        shown,
        [
            "→ Bash ris done I-3",
            "! near the usage limit: 91% of the five-hour limit used",
            "! usage limit reached: the five-hour limit",
        ]
    );
    // A status not seen yet is shown by its own name, not hidden.
    let other = |info: &str| {
        render_line(&format!(
            r#"{{"type":"rate_limit_event","rate_limit_info":{info}}}"#
        ))
    };
    assert_eq!(
        other(r#"{"status":"something_new","rateLimitType":"seven_day"}"#).as_deref(),
        Some("! rate limit something_new: the seven-day limit")
    );
    assert_eq!(
        other(r#"{"status":"allowed_warning"}"#).as_deref(),
        Some("! near the usage limit: the usage limit")
    );
    assert_eq!(
        other("{}").as_deref(),
        Some("! rate limit with no status: the usage limit")
    );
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
        reasoning: "low",
        person_setup: false,
    });
    assert_eq!(
        args,
        claude_args(
            "go",
            &allowlist(Role::Builder, &checks(), &extra),
            &deny_edits(&protected),
            &sandbox_settings(&write, &["/r/.osiris/config.toml".to_owned()], &network),
            None,
            "low",
            false,
        )
    );
}

/// The adapter's own name, its program from the configuration, and its
/// readers, which are the functions above.
#[test]
fn the_adapter_names_itself_and_takes_its_program_from_the_configuration() {
    assert_eq!(Claude.name(), "claude");
    assert_eq!(Claude.program(&RunnerConfig::default()), "claude");
    let stand_in = RunnerConfig {
        program: "a-stand-in".to_owned(),
        ..RunnerConfig::default()
    };
    assert_eq!(Claude.program(&stand_in), "a-stand-in");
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
