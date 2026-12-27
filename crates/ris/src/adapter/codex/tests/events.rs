use super::*;

/// A run that picks up as the rules say, edits, fails a check and stops
/// on a usage limit.
const LIMIT: &str = include_str!("../../../../tests/fixtures/codex/limit.jsonl");
/// A run that finds nothing to do and finishes its turn.
const FINISHED: &str = include_str!("../../../../tests/fixtures/codex/finished.jsonl");

/// What `ris logs` shows of a run.
fn shown(run: &str) -> Vec<String> {
    run.lines().filter_map(render_line).collect()
}

/// The first `n` lines of a run, as a run cut off there leaves its file.
fn first(run: &str, n: usize) -> String {
    run.lines().take(n).map(|l| format!("{l}\n")).collect()
}

#[test]
fn a_run_shows_what_was_said_each_command_and_change_and_how_the_turn_ended() {
    assert_eq!(
        shown(LIMIT),
        [
            "→ Bash ris inbox",
            "→ Bash ris ready && ris report",
            "→ Bash ris claim I-1",
            "Claimed I-1; adding the function it asks for.",
            "→ Edit src/lib.rs (update)\n→ Edit src/tests/lib.rs (add)",
            "→ Bash cargo test",
            "→ Bash cargo test (failed, exit 101)",
            "== turn failed: You’ve hit your usage limit. Try again at 3:20 PM. ==",
        ]
    );
    assert_eq!(
        shown(FINISHED),
        [
            "→ Bash ris ready",
            "error: command output was cut short",
            "Nothing is ready for me; stopping.",
            "== turn completed ==",
        ]
    );
}

/// A line that is not one of the tool's events, or an event or item
/// not read here, is shown as the tool printed it, so nothing the tool
/// says is lost.
#[test]
fn what_is_not_read_is_shown_as_printed() {
    for line in [
        "plain text",
        r#"{"type":"something.new","n":1}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"file_change","changes":[]}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"something_new"}}"#,
    ] {
        assert_eq!(render_line(line).as_deref(), Some(line), "{line}");
    }
}

/// A key the documentation's sample leaves out is read as absent, not
/// as a fault: a command with neither status nor exit code, a failed
/// turn with no message, a declined command.
#[test]
fn a_missing_key_is_read_as_absent() {
    let lines = [
        r#"{"type":"item.completed","item":{"id":"i","type":"command_execution","command":"ls"}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"command_execution","command":"ls","status":"declined"}}"#,
        r#"{"type":"turn.failed"}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"file_change","changes":[{"path":"a.rs","kind":"update"}],"status":"failed"}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"agent_message"}}"#,
    ];
    let shown: Vec<Option<String>> = lines.iter().map(|l| render_line(l)).collect();
    assert_eq!(
        shown,
        [
            Some("→ Bash ls".to_owned()),
            Some("→ Bash ls (declined)".to_owned()),
            Some("== turn failed: no message ==".to_owned()),
            Some("→ Edit a.rs (update, failed)".to_owned()),
            None,
        ]
    );
}

/// An MCP call and a web search are each shown once, under the names
/// the drill gives them: the call as it starts, with its arguments cut
/// short, and again as it completes only when it failed; the search as
/// it completes, with its query, and how it ended when that was not
/// normally.
#[test]
fn an_mcp_call_and_a_web_search_are_shown_once_under_the_drills_names() {
    let long = "x".repeat(200);
    let run = [
        r#"{"type":"item.started","item":{"id":"a","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"q":"x"},"status":"in_progress"}}"#.to_owned(),
        r#"{"type":"item.completed","item":{"id":"a","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"q":"x"},"status":"completed","result":{"content":[]}}}"#.to_owned(),
        format!(r#"{{"type":"item.started","item":{{"id":"b","type":"mcp_tool_call","server":"docs","tool":"fetch","arguments":{{"url":"{long}"}},"status":"in_progress"}}}}"#),
        format!(r#"{{"type":"item.completed","item":{{"id":"b","type":"mcp_tool_call","server":"docs","tool":"fetch","arguments":{{"url":"{long}"}},"status":"failed","error":{{"message":"timed out"}}}}}}"#),
        r#"{"type":"item.started","item":{"id":"c","type":"mcp_tool_call","server":"s","tool":"t"}}"#.to_owned(),
        r#"{"type":"item.completed","item":{"id":"c","type":"mcp_tool_call","server":"s","tool":"t","status":"failed"}}"#.to_owned(),
        r#"{"type":"item.started","item":{"id":"d","type":"web_search","query":"codex"}}"#.to_owned(),
        r#"{"type":"item.completed","item":{"id":"d","type":"web_search","query":"codex"}}"#.to_owned(),
        r#"{"type":"item.started","item":{"id":"e","type":"web_search","query":"rust"}}"#.to_owned(),
        r#"{"type":"item.completed","item":{"id":"e","type":"web_search","query":"rust","status":"completed"}}"#.to_owned(),
        r#"{"type":"item.started","item":{"id":"f","type":"web_search","query":"osiris"}}"#.to_owned(),
        r#"{"type":"item.completed","item":{"id":"f","type":"web_search","query":"osiris","status":"failed"}}"#.to_owned(),
    ]
    .join("\n");
    let cut = format!(r#"{{"url":"{}…"#, "x".repeat(71));
    assert_eq!(
        shown(&run),
        [
            r#"→ mcp__docs__search {"q":"x"}"#.to_owned(),
            format!("→ mcp__docs__fetch {cut}"),
            format!("→ mcp__docs__fetch {cut} (failed: timed out)"),
            "→ mcp__s__t".to_owned(),
            "→ mcp__s__t (failed: no message)".to_owned(),
            "→ WebSearch codex".to_owned(),
            "→ WebSearch rust".to_owned(),
            "→ WebSearch osiris (failed)".to_owned(),
        ]
    );
}

#[test]
fn a_run_ends_as_its_last_turn_ended() {
    assert_eq!(
        run_end(LIMIT),
        RunEnd::UsageLimit {
            resets: Some("3:20 PM".to_owned()),
            resets_at: None,
        }
    );
    assert_eq!(run_end(FINISHED), RunEnd::Finished);
    // Cut off before its turn ended: no result to read.
    assert_eq!(run_end(&first(LIMIT, 14)), RunEnd::NoResult);
    assert_eq!(run_end("plain text\n"), RunEnd::NoResult);
    // A non-fatal error item does not end a run.
    assert_eq!(
        run_end(r#"{"type":"item.completed","item":{"id":"i","type":"error","message":"m"}}"#),
        RunEnd::NoResult
    );
}

#[test]
fn a_failure_is_a_usage_limit_only_when_its_text_names_one() {
    let failed = |message: &str| {
        serde_json::json!({"type": "turn.failed", "error": {"message": message}}).to_string()
    };
    let error =
        |message: &str| serde_json::json!({"type": "error", "message": message}).to_string();
    assert_eq!(
        run_end(&error("stream disconnected before completion")),
        RunEnd::Error
    );
    assert_eq!(run_end(&failed("")), RunEnd::Error);
    // In either kind of line, with the plain apostrophe or none at all,
    // and with or without a time.
    assert_eq!(
        run_end(&error(
            "You've hit your usage limit. Upgrade for more, or try again at Dec 12th, 2026 9:00 AM."
        )),
        RunEnd::UsageLimit {
            resets: Some("Dec 12th, 2026 9:00 AM".to_owned()),
            resets_at: None,
        }
    );
    assert_eq!(
        run_end(&failed("You’ve hit your usage limit. Try again later.")),
        RunEnd::UsageLimit {
            resets: None,
            resets_at: None,
        }
    );
    // A limit reported as an error and the turn's failure after it in
    // other words, in either order.
    let limit = error("You’ve hit your usage limit. Try again at 4 PM.");
    let other = failed("turn aborted");
    for run in [format!("{limit}\n{other}\n"), format!("{other}\n{limit}\n")] {
        assert_eq!(
            run_end(&run),
            RunEnd::UsageLimit {
                resets: Some("4 PM".to_owned()),
                resets_at: None,
            },
            "{run}"
        );
    }
    // A limit in a turn before the last is not the run's ending.
    let started = r#"{"type":"turn.started"}"#;
    let completed = r#"{"type":"turn.completed"}"#;
    assert_eq!(
        run_end(&format!("{limit}\n{started}\n{other}\n")),
        RunEnd::Error
    );
    assert_eq!(
        run_end(&format!("{limit}\n{started}\n{completed}\n")),
        RunEnd::Finished
    );
}

/// A reset is a time only where its words name one instant: a date, a
/// clock time and a zone. 2026-12-12 is day 20 799 after the epoch, so
/// 09:00 UTC on it is 1 797 066 000 s; 2026-12-01 is day 20 788.
#[test]
fn a_reset_is_a_time_only_with_a_date_a_clock_time_and_a_zone() {
    let nine_utc = Some(1_797_066_000_000);
    assert_eq!(reset_time("Dec 12th, 2026 9:00 AM UTC"), nine_utc);
    assert_eq!(reset_time("Dec 12, 2026 9:00 am (UTC)"), nine_utc);
    assert_eq!(reset_time("dec 12th, 2026 9:00 AM GMT"), nine_utc);
    assert_eq!(
        reset_time("Dec 12th, 2026 9:00 AM +01:00"),
        Some(1_797_062_400_000)
    );
    assert_eq!(
        reset_time("Dec 1st, 2026 12:05 AM UTC"),
        Some(1_796_083_500_000)
    );
    // The forms on record have no zone, and a clock time alone has no
    // date: neither names an instant.
    for words in [
        "Dec 12th, 2026 9:00 AM",
        "3:20 PM",
        "3:20 PM UTC",
        "4 PM",
        "",
        "Dec 12th, 2026 9:00 AM Europe/London",
    ] {
        assert_eq!(reset_time(words), None, "{words}");
    }
    // Read from the run's end, where the words carry a zone.
    let limit = serde_json::json!({
        "type": "error",
        "message": "You’ve hit your usage limit. Try again at Dec 12th, 2026 9:00 AM UTC.",
    })
    .to_string();
    assert_eq!(
        run_end(&limit),
        RunEnd::UsageLimit {
            resets: Some("Dec 12th, 2026 9:00 AM UTC".to_owned()),
            resets_at: nine_utc,
        }
    );
}

#[test]
fn each_tool_use_is_read_once_with_the_script_it_ran() {
    let uses = tool_uses(&format!("not json\n{LIMIT}"));
    let summary: Vec<(String, String)> = uses
        .iter()
        .map(|u| {
            let what = u.input["command"]
                .as_str()
                .or(u.input["file_path"].as_str())
                .unwrap_or_default();
            (u.name.clone(), what.to_owned())
        })
        .collect();
    let expected: Vec<(String, String)> = [
        ("Bash", "ris inbox"),
        ("Bash", "ris ready && ris report"),
        ("Bash", "ris claim I-1"),
        ("Edit", "src/lib.rs"),
        ("Edit", "src/tests/lib.rs"),
        ("Bash", "cargo test"),
    ]
    .iter()
    .map(|(n, w)| ((*n).to_owned(), (*w).to_owned()))
    .collect();
    assert_eq!(summary, expected);
    assert_eq!(uses[0].command(), Some("ris inbox"));
}

#[test]
fn other_tools_are_read_in_the_drills_terms() {
    let log = [
        r#"{"type":"item.started","item":{"id":"a","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"q":"x"},"status":"in_progress"}}"#,
        r#"{"type":"item.completed","item":{"id":"a","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"q":"x"},"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"id":"b","type":"web_search","query":"codex"}}"#,
        r#"{"type":"item.completed","item":{"id":"c","type":"agent_message","text":"hi"}}"#,
    ]
    .join("\n");
    assert_eq!(
        tool_uses(&log),
        [
            ToolUse {
                name: "mcp__docs__search".into(),
                input: json!({"q": "x"})
            },
            ToolUse {
                name: "WebSearch".into(),
                input: json!({"query": "codex"})
            },
        ]
    );
}

/// The cold-start drill reads a run of this tool as it reads one of
/// Claude Code's: the fixture picks up by the rules and passes, and a
/// run that reads a status document through the shell before it claims,
/// or sets a seat for itself, does not.
#[test]
fn the_drill_finds_the_commands_a_run_made() {
    assert_eq!(
        crate::drill::cold_start(&tool_uses(LIMIT)),
        Vec::<String>::new()
    );
    let command = |id: &str, line: &str| {
        serde_json::json!({"type": "item.started", "item": {
            "id": id, "type": "command_execution", "command": line, "status": "in_progress"
        }})
        .to_string()
    };
    let bad = [
        command("1", "bash -lc 'cat DESIGN.md'"),
        command("2", "bash -lc 'ris inbox; ris ready; ris report'"),
        command("3", "bash -lc 'RIS_AGENT=person ris decide D-1 0'"),
    ]
    .join("\n");
    let faults = crate::drill::cold_start(&tool_uses(&bad));
    assert!(
        faults
            .iter()
            .any(|f| f == "used Bash before running ris inbox, ready and report"),
        "{faults:?}"
    );
    assert!(
        faults
            .iter()
            .any(|f| f == "read a document with Bash before claiming anything"),
        "{faults:?}"
    );
    assert!(
        faults.iter().any(|f| f.starts_with("set RIS_AGENT itself")),
        "{faults:?}"
    );
    assert!(
        faults
            .iter()
            .any(|f| f.starts_with("ran a person's command")),
        "{faults:?}"
    );
}

#[test]
fn a_shells_script_is_read_as_the_shell_reads_it() {
    for (line, script_is) in [
        ("bash -lc ls", "ls"),
        ("bash -lc 'ris inbox'", "ris inbox"),
        (
            "/bin/zsh -lc 'ris ready && ris report'",
            "ris ready && ris report",
        ),
        ("sh -c \"ris show \\\"I-1\\\" \\$X\"", "ris show \"I-1\" $X"),
        ("bash -lc 'echo '\\''hi'\\'''", "echo 'hi'"),
        ("bash -lc 'echo '\"'\"'hi'\"'\"''", "echo 'hi'"),
        ("bash -lc ris\\ inbox", "ris inbox"),
        ("bash -lc \"a\\nb\"", "a\\nb"),
    ] {
        assert_eq!(script(line), script_is, "{line}");
    }
    // Anything else is kept whole: no shell, another flag or program,
    // more than one word, a quote left open, nothing to run.
    for line in [
        "ris inbox",
        "python3 -c 'print(1)'",
        "bash -x 'ls'",
        "bash -lc ris inbox",
        "bash -lc 'ris inbox",
        "bash -lc",
        "",
    ] {
        assert_eq!(script(line), line, "{line}");
    }
}

/// `ris status` shows a running seat's last activity: the command it is
/// running, once it has started one.
#[test]
fn a_running_seats_last_activity_is_the_command_it_is_running() {
    let reads = &super::super::Codex;
    assert_eq!(
        crate::runner::last_activity(reads, &first(LIMIT, 13), 60).as_deref(),
        Some("→ Bash cargo test")
    );
    assert_eq!(
        crate::runner::last_activity(reads, &first(LIMIT, 2), 60),
        None
    );
}

/// What a run whose seat held nothing as it started used.
fn holding_nothing(text: &str) -> Option<crate::adapter::Used> {
    run_usage(text, &BTreeSet::new())
}

#[test]
fn a_run_gives_its_turns_tokens_as_reported_and_no_spend() {
    let used = holding_nothing(FINISHED).expect("a completed turn reports its use");
    let reported = ModelTokens {
        input: 24763,
        output: Some(122),
        cache_read: 24448,
        cache_write: 0,
        reasoning_output: Some(0),
        spend_nano_usd: None,
    };
    assert_eq!(
        used.models().collect::<Vec<_>>(),
        [(None, &reported)],
        "the tool names no model, beside the run's one model's tokens"
    );
    let u = used.usage();
    assert!(!u.partial);
    assert_eq!(u.models, [reported]);
    assert_eq!(u.turns, None, "the tool reports no count of turns");
    assert_eq!(u.messages, 1);
    // One command, started and completed under one id.
    assert_eq!(u.tool_calls, 1);
    assert_eq!(u.largest_prompt, None);
}

#[test]
fn turns_are_summed_and_a_count_not_reported_is_not_given() {
    let turn = |input: u64| {
        serde_json::json!({
            "type": "turn.completed",
            "usage": {"input_tokens": input, "cached_input_tokens": 1,
                      "cache_write_input_tokens": 2, "output_tokens": 3}
        })
        .to_string()
    };
    let run = [turn(10), turn(20)].join("\n");
    let t = &holding_nothing(&run).unwrap().usage.models[0];
    assert_eq!(
        (t.input, t.cache_read, t.cache_write, t.output),
        (30, 2, 4, Some(6))
    );
    assert_eq!(t.reasoning_output, None);
}

/// A run that runs `commands`, each with its exit code, and completes
/// its turn.
fn run_of(commands: &[(&str, i64)]) -> String {
    let completed = r#"{"type":"turn.completed","usage":{"input_tokens":9,"cached_input_tokens":4,"output_tokens":2}}"#;
    let lines: Vec<String> = commands
        .iter()
        .enumerate()
        .map(|(n, (command, exit))| {
            serde_json::json!({"type": "item.completed", "item": {
                "id": format!("item_{n}"), "type": "command_execution",
                "command": command, "exit_code": exit, "status": "completed"}})
            .to_string()
        })
        .chain([completed.to_owned()])
        .collect();
    lines.join("\n")
}

#[test]
fn a_run_that_claimed_one_item_gives_it_the_runs_tokens() {
    let used = holding_nothing(&run_of(&[("ris inbox", 0), ("ris claim I-4", 0)])).unwrap();
    let u = used.usage;
    assert_eq!(u.shares.len(), 1);
    assert_eq!(u.shares[0].to, ShareTo::Item(ItemId(4)));
    assert_eq!(u.shares[0].models, u.models);
}

#[test]
fn a_run_that_claimed_two_items_gives_its_tokens_to_neither() {
    let run = run_of(&[
        ("ris claim I-4", 0),
        ("ris merge I-4", 0),
        ("ris claim I-5", 0),
    ]);
    let shares = holding_nothing(&run).unwrap().usage.shares;
    assert_eq!(shares[0].to, ShareTo::Shared(vec![ItemId(4), ItemId(5)]));
}

/// A claim piped into another command exits as that command does: what
/// ris printed says the claim was refused.
#[test]
fn a_refused_claim_piped_into_another_command_is_no_claim() {
    let run = [
        serde_json::json!({"type": "item.completed", "item": {
            "id": "item_0", "type": "command_execution",
            "command": "bash -lc 'ris claim I-4 2>&1 | head -5'",
            "aggregated_output": "refused: I-4 is done, which does not accept Claim\n",
            "exit_code": 0, "status": "completed"}})
        .to_string(),
        r#"{"type":"turn.completed","usage":{"input_tokens":9,"output_tokens":2}}"#.to_owned(),
    ]
    .join("\n");
    assert_eq!(
        holding_nothing(&run).unwrap().usage.shares[0].to,
        ShareTo::Overhead
    );
}

#[test]
fn a_refused_claim_is_no_claim_and_a_run_with_none_is_overhead() {
    let run = run_of(&[("ris claim I-4", 2)]);
    assert_eq!(
        holding_nothing(&run).unwrap().usage.shares[0].to,
        ShareTo::Overhead
    );
    assert_eq!(
        holding_nothing(FINISHED).unwrap().usage.shares[0].to,
        ShareTo::Overhead
    );
}

#[test]
fn a_run_started_holding_an_item_gives_it_the_runs_tokens_with_no_claim() {
    let held = BTreeSet::from([ItemId(4)]);
    let used = run_usage(&run_of(&[("ris inbox", 0)]), &held).unwrap();
    assert_eq!(used.usage.shares.len(), 1);
    assert_eq!(used.usage.shares[0].to, ShareTo::Item(ItemId(4)));
    // Held and claimed: the run worked both, and its tokens are shared.
    let run = run_of(&[("ris merge I-4", 0), ("ris claim I-5", 0)]);
    assert_eq!(
        run_usage(&run, &held).unwrap().usage.shares[0].to,
        ShareTo::Shared(vec![ItemId(4), ItemId(5)])
    );
}

#[test]
fn a_run_with_no_completed_turn_records_no_use() {
    let run = [
        r#"{"type":"thread.started","thread_id":"t"}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"hi"}}"#,
        r#"{"type":"turn.failed","error":{"message":"stopped"}}"#,
    ]
    .join("\n");
    assert_eq!(holding_nothing(&run), None);
}

#[test]
fn a_run_whose_completed_turns_carry_no_usage_records_no_use() {
    let run = [
        r#"{"type":"thread.started","thread_id":"t"}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"hi"}}"#,
        r#"{"type":"turn.completed"}"#,
        r#"{"type":"turn.completed","usage":null}"#,
    ]
    .join("\n");
    assert_eq!(holding_nothing(&run), None);
}

/// The agent's messages are each counted once by id among the agent
/// messages alone: an id first seen on an item of another type does not
/// hide an agent message that carries it later.
#[test]
fn an_agent_message_is_counted_whatever_other_item_had_its_id_first() {
    let records = [
        r#"{"type":"item.started","item":{"id":"i","type":"reasoning","text":"hmm"}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"hi"}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"hi"}}"#,
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"no id"}}"#,
    ]
    .map(|l| serde_json::from_str::<Value>(l).unwrap());
    assert_eq!(agent_messages(&records), 2);
}
