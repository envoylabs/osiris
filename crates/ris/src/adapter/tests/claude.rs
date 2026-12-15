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

/// One line of a model message as Claude Code writes it: the message's
/// id, model and usage, which every line of the message repeats, and
/// one content block, a tool use where `tool` is given.
fn message_line(id: &str, model: &str, usage: [u64; 4], tool: Option<&str>) -> String {
    let [input, output, read, write] = usage;
    let content = match tool {
        Some(name) => json!([{"type": "tool_use", "name": name, "input": {}}]),
        None => json!([{"type": "text", "text": "thinking it over"}]),
    };
    json!({
        "type": "assistant",
        "message": {
            "id": id,
            "model": model,
            "content": content,
            "usage": {
                "input_tokens": input,
                "output_tokens": output,
                "cache_read_input_tokens": read,
                "cache_creation_input_tokens": write
            }
        }
    })
    .to_string()
}

/// A result line closing a stretch of a run: its own turns, and the
/// session's use so far for one model.
fn result_line(turns: u64, model: &str, usage: [u64; 4], cost: f64) -> String {
    let [input, output, read, write] = usage;
    json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "num_turns": turns,
        "total_cost_usd": cost,
        "modelUsage": {model: {
            "inputTokens": input,
            "outputTokens": output,
            "cacheReadInputTokens": read,
            "cacheCreationInputTokens": write,
            "costUSD": cost
        }}
    })
    .to_string()
}

#[test]
fn a_run_with_two_results_gives_the_last_ones_totals_and_the_turns_summed() {
    let run = [
        message_line("m1", "opus", [2, 1, 100, 50], Some("Bash")),
        message_line("m1", "opus", [2, 1, 100, 50], Some("Read")),
        message_line("m1", "opus", [2, 1, 100, 50], None),
        result_line(3, "opus", [2, 40, 100, 50], 0.25),
        message_line("m2", "opus", [3, 1, 300, 10], Some("Bash")),
        result_line(2, "opus", [5, 90, 400, 60], 0.369_678_6),
    ]
    .join("\n");
    let used = run_usage(&run).unwrap();
    assert_eq!(used.models, [Some("opus".to_owned())]);
    let u = used.usage;
    assert!(!u.partial);
    assert_eq!(
        u.models,
        [ModelTokens {
            input: 5,
            output: Some(90),
            cache_read: 400,
            cache_write: 60,
            reasoning_output: None,
            spend_nano_usd: Some(369_678_600),
        }]
    );
    assert_eq!(u.turns, Some(5));
    // m1 is on three lines and counted once.
    assert_eq!(u.messages, 2);
    assert_eq!(u.tool_calls, 3);
    // m2: 3 + 300 + 10, against m1's 2 + 100 + 50.
    assert_eq!(u.largest_prompt, Some(313));
}

#[test]
fn a_run_with_no_result_is_partial_with_no_output_tokens() {
    let run = [
        message_line("m1", "opus", [2, 1, 100, 50], Some("Bash")),
        message_line("m1", "opus", [2, 1, 100, 50], None),
        message_line("m2", "haiku", [1, 1, 10, 5], None),
        message_line("m3", "opus", [3, 7, 200, 0], None),
    ]
    .join("\n");
    let used = run_usage(&run).unwrap();
    assert_eq!(
        used.models,
        [Some("opus".to_owned()), Some("haiku".to_owned())]
    );
    let u = used.usage;
    assert!(u.partial);
    assert_eq!(
        u.models,
        [
            ModelTokens {
                input: 5,
                output: None,
                cache_read: 300,
                cache_write: 50,
                reasoning_output: None,
                spend_nano_usd: None,
            },
            ModelTokens {
                input: 1,
                output: None,
                cache_read: 10,
                cache_write: 5,
                reasoning_output: None,
                spend_nano_usd: None,
            }
        ]
    );
    assert_eq!(u.turns, None);
    assert_eq!(u.messages, 3);
    assert_eq!(u.largest_prompt, Some(203));
}

#[test]
fn a_run_with_no_usage_at_all_records_none() {
    let run = [
        json!({"type": "system", "subtype": "init", "model": "opus"}).to_string(),
        "not json".to_owned(),
    ]
    .join("\n");
    assert_eq!(Claude.run_usage(&run), None);
    assert_eq!(Claude.run_usage(""), None);
    // A message and a result that carry no use are not a use of zero.
    let said = [
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}]}})
            .to_string(),
        result(false, "done"),
    ]
    .join("\n");
    assert_eq!(Claude.run_usage(&said), None);
}
