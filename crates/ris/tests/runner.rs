//! `ris seat start`: the runner starts a seat's agent in its own
//! directory, as that seat, refused rather than asked outside the
//! role's allowlist, sandboxed, and records its start and stop. A fake
//! agent program on PATH stands in for the agent tool and prints what
//! it was given.

use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::Value;

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;

/// The project the tests after the first start from, built once and
/// copied: a repository on `main` with one commit, a project in it, its
/// phase open and one item, I-1. Each test writes the configuration of
/// its own seats.
const PROJECT: common::Build = common::Build {
    name: "runner",
    make: project,
};

/// What [`PROJECT`] is built by.
fn project(repo: &Path) {
    common::built::repository(repo, common::built::README, common::built::Init::Local);
    common::built::configure(repo, "");
    common::built::person(repo, &["phase", "open", "runner"]);
    common::built::person(repo, &["item", "add", "the item the run works"]);
}

/// A copy of [`PROJECT`] in a directory named for `tag`, its `config`
/// written, and a directory beside it for the stand-ins: the repository
/// and that directory.
fn copied(tag: &str, config: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let base = common::scratch(&format!("runner-{tag}"));
    let repo = PROJECT.copy_to(&base.join("repo"));
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    common::built::configure(&repo, config);
    (repo, bin)
}

/// `ris <args>` in `dir` as `agent`, with `bin`, which holds the fake
/// agent, first on PATH.
fn ris(dir: &Path, bin: &Path, agent: &str, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    common::ris_command(dir, Some(agent))
        .args(args)
        .env("PATH", path)
        .run()
}

#[test]
fn a_seat_runs_in_its_directory_as_itself_within_its_role() {
    let base = common::fresh("runner");
    let repo = base.join("repo");
    let bin = base.join("bin");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&bin).unwrap();
    // The fake agent: prints who and where it is and every argument,
    // then exits 3 so the status is seen to be carried through.
    common::stand_in(
        &bin.join(AGENT_PROGRAM),
        "printf 'AGENT %s\\n' \"$RIS_AGENT\"\nprintf 'DIR %s\\n' \"$(basename \"$PWD\")\"\n\
         printf 'RIS %s\\n' \"$(command -v ris)\"\n\
         for a in \"$@\"; do printf 'ARG %s\\n' \"$a\"; done\nexit 3\n",
    );

    // The project's own rules are AGENTS.md, imported by CLAUDE.md.
    common::built::committed(
        &repo,
        &[
            ("README", "base\n"),
            ("AGENTS.md", "# rules\n"),
            ("CLAUDE.md", "@AGENTS.md\n"),
        ],
    );
    let r = |agent: &str, args: &[&str]| ris(&repo, &bin, agent, args);
    assert!(r("person", &["init", "--local"]).status.success());
    fs::write(
        repo.join(common::built::CHECKS_FILE),
        "[checks.test]\ncommand = \"cargo test --workspace\"\n",
    )
    .unwrap();
    common::built::configure(
        &repo,
        &format!(
            "[runner]\nprogram = \"{AGENT_PROGRAM}\"\nwrite = [\"~/.cargo\"]\n\
         [runner.allow]\nbuilder = [\"Bash(cargo *)\"]\n\
         read = [\"WebFetch(domain:docs.example.com)\"]\n\
         [agents.rook]\nrole = \"builder\"\nmodel = \"some-model\"\n\
         [agents.wren]\nrole = \"auditor\"\n"
        ),
    );
    assert!(r("person", &["phase", "open", "runner"]).status.success());

    // A builder needs its worktree first.
    let out = r("person", &["seat", "start", "rook"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("ris worktree rook"));
    assert!(r("person", &["worktree", "rook"]).status.success());

    // Only the person starts a seat.
    assert_eq!(r("rook", &["seat", "start", "rook"]).status.code(), Some(2));

    let out = r("person", &["seat", "start", "rook"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let args: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("ARG "))
        .collect();
    let after = |flag: &str| {
        args.iter()
            .position(|a| *a == flag)
            .map(|i| args[i + 1])
            .unwrap_or_else(|| panic!("{flag} missing: {text}"))
    };
    assert!(text.contains("AGENT rook"), "{text}");
    assert!(
        text.contains("DIR repo-rook"),
        "it runs in its worktree: {text}"
    );
    // `ris` on the seat's PATH is the ris that started it, so the
    // `Bash(ris *)` rule matches the seat's loop commands.
    let found = text
        .lines()
        .find_map(|l| l.strip_prefix("RIS "))
        .unwrap_or_default();
    assert!(!found.is_empty(), "ris is on the seat's PATH: {text}");
    assert_eq!(
        fs::canonicalize(found).unwrap(),
        fs::canonicalize(common::RIS).unwrap()
    );
    // What the arguments are made of, from the seat's binding, its role,
    // the checks and the configuration, is `agent_args`' and the
    // adapter's, tested beside them (cmd/tests/seat.rs,
    // adapter/tests/claude.rs). What only this process shows is the
    // configuration read from its file, and the places git gives for the
    // repository and the seat's worktree.
    assert_eq!(after("--model"), "some-model");
    let allow = after("--allowedTools");
    for t in [
        "Bash(cargo test --workspace)",
        "Bash(cargo *)",
        "WebFetch(domain:docs.example.com)",
    ] {
        assert!(allow.split(',').any(|a| a == t), "{t} in {allow}");
    }
    let settings: Value = serde_json::from_str(after("--settings")).unwrap();
    let write: Vec<&str> = settings["sandbox"]["filesystem"]["allowWrite"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(write.iter().any(|w| w.ends_with("/.osiris")), "{write:?}");
    // What a commit needs in the git directory, never the directory
    // whole: its hooks and config run outside the sandbox the next time
    // git runs as the person.
    assert!(!write.iter().any(|w| w.ends_with(".git")), "{write:?}");
    for w in [
        ".git/objects",
        ".git/refs",
        ".git/logs",
        ".git/worktrees/repo-rook",
    ] {
        assert!(write.iter().any(|x| x.ends_with(w)), "{w} in {write:?}");
    }
    assert!(
        !write
            .iter()
            .any(|w| w.contains(".git/hooks") || w.contains(".git/config")),
        "{write:?}"
    );
    assert!(write.contains(&"~/.cargo"), "{write:?}");
    // The files that set its limits are denied, at both levels.
    let deny_write: Vec<&str> = settings["sandbox"]["filesystem"]["denyWrite"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    // The files that set its limits, at the places git gives: in the
    // main checkout, the seat's worktree and the git directories. Which
    // files are denied is the adapter's (`tests/adapter.rs`,
    // `tests/runner.rs`).
    let denied = after("--disallowedTools");
    for f in [
        ".osiris/config.toml",
        "repo/AGENTS.md",
        "repo-rook/AGENTS.md",
        ".git/hooks",
        ".git/config",
        ".git/info",
        ".git/worktrees/repo-rook/commondir",
        ".git/worktrees/repo-rook/gitdir",
        "repo-rook/.git",
    ] {
        assert!(
            deny_write.iter().any(|w| w.ends_with(f)),
            "{f} in {deny_write:?}"
        );
        assert!(
            denied
                .split(',')
                .any(|d| d.starts_with("Edit(//") && d.ends_with(&format!("/{f})"))),
            "{f} in {denied}"
        );
    }
    assert!(text.contains("rook stopped (exit 3)"), "{text}");

    // The start and stop are in the log, with the binding as text.
    let log = String::from_utf8(r("person", &["log"]).stdout).unwrap();
    let events: Vec<Value> = log
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let started = events
        .iter()
        .find(|e| e["structure"]["event"] == "run_started")
        .unwrap();
    assert_eq!(started["structure"]["seat"], "rook");
    assert_eq!(started["text"]["runner"], "claude");
    assert_eq!(started["text"]["model"], "some-model");
    assert_eq!(started["text"]["reasoning"], "medium");
    let stopped = events
        .iter()
        .find(|e| e["structure"]["event"] == "run_stopped")
        .unwrap();
    assert_eq!(stopped["structure"]["status"], 3);
    // The output is kept, under .osiris/runs/.
    let runs: Vec<_> = fs::read_dir(repo.join(".osiris/runs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    assert_eq!(runs.len(), 1);
    let kept = fs::read_to_string(&runs[0]).unwrap();
    assert!(kept.contains("AGENT rook"));

    // An auditor runs in the main checkout. What its role allows is the
    // adapter's allowlist, tested beside it.
    let out = r("person", &["seat", "start", "wren", "--quiet"]);
    assert!(out.status.success());
    let kept: String = fs::read_dir(repo.join(".osiris/runs"))
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .filter(|s| s.contains("AGENT wren"))
        .collect();
    assert!(kept.contains("DIR repo"), "{kept}");

    // A tool that is not there: refused, and not left recorded as running.
    common::built::reconfigure(&repo, |c| c.replace(AGENT_PROGRAM, "no-such-agent-tool"));
    let out = r("person", &["seat", "start", "rook"]);
    assert!(!out.status.success());
    let status: Value = serde_json::from_slice(&r("person", &["--json", "status"]).stdout).unwrap();
    let seats = status["data"]["seats"].as_array().unwrap();
    assert!(seats.iter().all(|s| s["running"] == false), "{status}");
}

/// An agent tool may run each command in a shell that replays the
/// person's shell startup, which sets RIS_AGENT=person. The seat's
/// commands stay the seat's: the stand-in runs ris through a child
/// shell that exports RIS_AGENT=person, and its claim is recorded as
/// the seat's while a person's command is refused.
#[test]
fn a_seats_commands_are_its_own_in_a_shell_that_says_it_is_the_person() {
    let (repo, bin) = copied(
        "shell",
        &format!(
            "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
         [agents.rook]\nrole = \"builder\"\n"
        ),
    );
    common::stand_in(
        &bin.join(AGENT_PROGRAM),
        "exec sh -c 'RIS_AGENT=person; export RIS_AGENT; \
         printf \"AGENT %s\\n\" \"$RIS_AGENT\"; ris claim I-1 2>&1; ris phase close 2>&1'\n",
    );
    let r = |agent: &str, args: &[&str]| ris(&repo, &bin, agent, args);
    assert!(r("person", &["worktree", "rook"]).status.success());

    let out = r("person", &["seat", "start", "rook"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("AGENT person"),
        "the shell says person: {text}"
    );
    assert!(text.contains("claimed I-1"), "{text}");
    let shown = String::from_utf8(r("person", &["show", "I-1"]).stdout).unwrap();
    assert!(shown.contains("held by: rook"), "{shown}");
    // The person's command, from the seat, is the seat's and refused.
    assert!(text.contains("refused"), "{text}");
    let log = String::from_utf8(r("person", &["log"]).stdout).unwrap();
    assert!(!log.contains("phase_closed"), "{log}");
}

/// `ris status` names each seat's runner and the model its binding asks
/// for, or the tool's default; `ris logs` names the model a run's output
/// says it used at the top of the run, beside what the binding asked
/// for, and a run whose output names none has no such line. The
/// stand-in prints lines of the shape Claude Code writes.
#[test]
fn status_names_each_seats_model_and_logs_the_one_a_run_used() {
    let (repo, bin) = copied(
        "model",
        &format!(
            "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
         [agents.wren]\nrole = \"auditor\"\nmodel = \"opus\"\nreasoning = \"high\"\n\
         [agents.kite]\nrole = \"advisor\"\n"
        ),
    );
    let fake = bin.join(AGENT_PROGRAM);
    let agent = |init: bool| {
        let starts = if init {
            "printf '%s\\n' '{\"type\":\"system\",\"subtype\":\"init\",\
             \"session_id\":\"s-1\",\"model\":\"claude-fable-5-2\",\
             \"plugins\":[{\"name\":\"notes\",\"path\":\"cache/notes\"}],\
             \"mcp_servers\":[{\"name\":\"docs\",\"status\":\"connected\"}]}'\n"
        } else {
            ""
        };
        let says = "printf '%s\\n' '{\"type\":\"assistant\",\"message\":{\"content\":\
             [{\"type\":\"text\",\"text\":\"nothing for me\"}]}}'\n\
             printf '%s\\n' '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}'\n";
        common::stand_in(&fake, &format!("{starts}{says}"));
    };
    agent(true);
    let r = |args: &[&str]| common::printed(args, ris(&repo, &bin, "person", args));

    // Before any run: the binding's model and level, or the tool's
    // default model and medium, read from the file. The words `ris
    // status` says them in are `seat_lines`' (status tests,
    // `every_seat_says_its_runner_and_its_model`).
    let json: Value = serde_json::from_str(&r(&["--json", "status"])).unwrap();
    let seat = |name: &str| {
        json["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(seat("wren")["model"], "opus");
    assert_eq!(seat("wren")["runner"], "claude");
    assert_eq!(seat("wren")["reasoning"], "high");
    assert_eq!(seat("kite")["model"], Value::Null);
    assert_eq!(seat("kite")["runner"], "claude");
    assert_eq!(seat("kite")["reasoning"], "medium");

    // A run names the model it used, first, beside what was asked for.
    // Its record says the level it was given.
    r(&["seat", "start", "wren"]);
    r(&["seat", "start", "kite"]);
    let levels: Vec<String> = r(&["log"])
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|e| e["structure"]["event"] == "run_started")
        .map(|e| e["text"]["reasoning"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(levels, ["high", "medium"]);
    let shown = r(&["logs", "wren"]);
    assert_eq!(
        shown.lines().collect::<Vec<_>>(),
        [
            "model: claude-fable-5-2 (its binding asked for opus)",
            "plugins: notes; MCP servers: docs",
            "nothing for me",
            "== success =="
        ],
        "{shown}"
    );
    let shown = r(&["logs", "kite"]);
    assert_eq!(
        shown.lines().next(),
        Some("model: claude-fable-5-2 (the tool's default: its binding names none)"),
        "{shown}"
    );
    // The model line's words are `runner::model_line`'s and the lines of
    // every seat's output, each with its seat in front, `ris logs`'s
    // (tests/up.rs, `every_seat_is_watched_in_one_stream_and_a_quiet_one_is_marked`).

    // A run whose output names no model starts with what it said.
    agent(false);
    r(&["seat", "start", "wren"]);
    let shown = r(&["logs", "wren"]);
    assert_eq!(shown.lines().next(), Some("nothing for me"), "{shown}");
    assert!(!shown.contains("model:"), "{shown}");
}

/// A project with one open phase, one item, an auditor seat `wren` and a
/// builder seat `yew`, whose agents are a stand-in that prints the file
/// at `output`: what a test writes there is the run's output.
struct UsageProject {
    repo: std::path::PathBuf,
    bin: std::path::PathBuf,
    output: std::path::PathBuf,
}

impl UsageProject {
    fn new(tag: &str) -> UsageProject {
        UsageProject::with_wren(tag, "")
    }

    /// The project, with `wren` given the further lines of its binding
    /// in `wren_lines`.
    fn with_wren(tag: &str, wren_lines: &str) -> UsageProject {
        let (repo, bin) = copied(
            tag,
            &format!(
                "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
             [agents.wren]\nrole = \"auditor\"\n{wren_lines}\
             [agents.yew]\nrole = \"builder\"\n"
            ),
        );
        // The stand-in prints the run the test wrote, so its JSON needs
        // no quoting for the shell.
        let output = bin.with_file_name("output.jsonl");
        common::stand_in(
            &bin.join(AGENT_PROGRAM),
            &format!("cat '{}'\n", output.display()),
        );
        UsageProject { repo, bin, output }
    }

    /// Run ris as the person, which must succeed, and give its output.
    fn ris(&self, args: &[&str]) -> String {
        common::printed(args, ris(&self.repo, &self.bin, "person", args))
    }

    /// The events of `kind` in the log.
    fn events(&self, kind: &str) -> Vec<Value> {
        self.ris(&["log"])
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == kind)
            .collect()
    }
}

#[test]
fn a_run_whose_model_name_is_refused_is_still_recorded_as_stopped() {
    let p = UsageProject::new("refused-model");
    // The model's name is on the project's denylist; the test assembles
    // it from pieces so this file does not hold it whole.
    let name = ["example", "client"].join(" ");
    let result = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "num_turns": 1,
        "modelUsage": {name.clone(): {"inputTokens": 3, "outputTokens": 40,
                                      "cacheReadInputTokens": 0,
                                      "cacheCreationInputTokens": 0},
                       "a-model": {"inputTokens": 1, "outputTokens": 7,
                                   "cacheReadInputTokens": 0,
                                   "cacheCreationInputTokens": 0}}
    });
    fs::write(&p.output, format!("{result}\n")).unwrap();

    p.ris(&["seat", "start", "wren"]);
    assert_eq!(p.events("run_stopped").len(), 1, "the stop is recorded");
    let used = p.events("run_used");
    assert_eq!(used.len(), 1, "the use is recorded");
    // The order of the models is the adapter's: find each by its output.
    let at = |output: u64| {
        used[0]["structure"]["usage"]["models"]
            .as_array()
            .unwrap()
            .iter()
            .position(|m| m["output"] == output)
            .unwrap()
    };
    let (refused, passed) = (at(40), at(7));
    assert_eq!(
        used[0]["text"].get(format!("model.{refused}")),
        None,
        "the name is left out"
    );
    assert_eq!(used[0]["text"][format!("model.{passed}")], "a-model");
    assert_eq!(
        used[0]["structure"]["left_out"],
        serde_json::json!([refused]),
        "the log says the name was left out, not that none was given"
    );
    assert!(!p.ris(&["log"]).contains(&name));
    let status: Value = serde_json::from_str(&p.ris(&["--json", "status"])).unwrap();
    let wren = status["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "wren")
        .unwrap();
    let models = &wren["last_run"]["models"];
    assert_eq!(models[refused]["model"], Value::Null, "{wren}");
    assert_eq!(models[refused]["left_out"], true, "{wren}");
    assert_eq!(models[passed]["model"], "a-model", "{wren}");
    assert_eq!(models[passed]["left_out"], false, "{wren}");
    let shown = p.ris(&["logs", "wren"]);
    assert!(
        shown.contains("model's name left out: the text checks refused it"),
        "{shown}"
    );
    assert!(!shown.contains(&name), "{shown}");
    // The seat is not left running: it starts again.
    p.ris(&["seat", "start", "wren"]);
    assert_eq!(p.events("run_stopped").len(), 2);
}

#[test]
fn a_run_started_holding_an_item_gives_it_the_runs_tokens_with_no_claim() {
    let p = UsageProject::new("holding");
    // yew claimed I-1 in an earlier run, which stopped holding it; this
    // run carries on with it and claims nothing.
    let claimed = ris(&p.repo, &p.bin, "yew", &["claim", "I-1"]);
    assert!(
        claimed.status.success(),
        "{}",
        String::from_utf8_lossy(&claimed.stderr)
    );
    let message = serde_json::json!({
        "type": "assistant",
        "message": {"id": "m1", "model": "a-model",
                    "content": [{"type": "text", "text": "carrying on"}],
                    "usage": {"input_tokens": 2, "output_tokens": 1,
                              "cache_read_input_tokens": 100,
                              "cache_creation_input_tokens": 50}}
    });
    let result = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "num_turns": 1,
        "modelUsage": {"a-model": {"inputTokens": 2, "outputTokens": 40,
                                   "cacheReadInputTokens": 100,
                                   "cacheCreationInputTokens": 50, "costUSD": 0.5}}
    });
    fs::write(&p.output, format!("{message}\n{result}\n")).unwrap();

    p.ris(&["worktree", "yew"]);
    p.ris(&["seat", "start", "yew"]);
    let started = &p.events("run_started")[0];
    assert_eq!(started["structure"]["holding"], serde_json::json!(["I-1"]));
    let used = p.events("run_used");
    let shares = &used[0]["structure"]["usage"]["shares"];
    assert_eq!(shares.as_array().unwrap().len(), 1, "{shares}");
    assert_eq!(shares[0]["to"], serde_json::json!({"item": "I-1"}));
    assert_eq!(shares[0]["models"][0]["output"], 40);

    // wren holds nothing: its start names nothing, and its run's tokens
    // are overhead.
    p.ris(&["seat", "start", "wren"]);
    let started = &p.events("run_started")[1];
    assert_eq!(started["structure"].get("holding"), None);
    let used = p.events("run_used");
    assert_eq!(
        used[1]["structure"]["usage"]["shares"][0]["to"],
        serde_json::json!("overhead")
    );
}

#[test]
fn a_runs_use_is_recorded_once_when_it_stops_and_shown_by_status_and_logs() {
    let p = UsageProject::new("usage");
    let output = &p.output;
    // One message on two lines, each with a block of its own and the
    // same usage, as Claude Code writes one.
    let message = |block: Value| {
        serde_json::json!({
            "type": "assistant",
            "message": {"id": "m1", "model": "a-model", "content": [block],
                        "usage": {"input_tokens": 2, "output_tokens": 1,
                                  "cache_read_input_tokens": 100,
                                  "cache_creation_input_tokens": 50}}
        })
    };
    let said = message(serde_json::json!({"type": "text", "text": "checking"}));
    let ran = message(serde_json::json!({"type": "tool_use", "name": "Bash", "input": {}}));
    // Before it, a message that claims I-1, and the claim's result: the
    // message is overhead, and m1 is I-1's.
    let claims = serde_json::json!({
        "type": "assistant",
        "message": {"id": "m0", "model": "a-model",
                    "content": [{"type": "tool_use", "id": "u0", "name": "Bash",
                                 "input": {"command": "ris claim I-1"}}],
                    "usage": {"input_tokens": 1, "output_tokens": 1,
                              "cache_read_input_tokens": 10,
                              "cache_creation_input_tokens": 0}}
    });
    let claimed = serde_json::json!({
        "type": "user",
        "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "u0", "content": "claimed I-1",
             "is_error": false}]}
    });
    let result = serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false, "num_turns": 4,
        "modelUsage": {"a-model": {"inputTokens": 3, "outputTokens": 40,
                                   "cacheReadInputTokens": 110,
                                   "cacheCreationInputTokens": 50, "costUSD": 0.5}}
    });
    fs::write(
        output,
        format!("{claims}\n{claimed}\n{said}\n{ran}\n{result}\n"),
    )
    .unwrap();

    let r = |args: &[&str]| p.ris(args);
    let events = |kind: &str| p.events(kind);
    let last_run = || -> Value {
        let json: Value = serde_json::from_str(&r(&["--json", "status"])).unwrap();
        json["data"]["seats"][0]["last_run"].clone()
    };
    assert_eq!(last_run(), Value::Null, "no run has stopped");

    r(&["seat", "start", "wren"]);
    let used = events("run_used");
    assert_eq!(used.len(), 1, "one record of the run's use");
    let started = &events("run_started")[0];
    assert_eq!(used[0]["structure"]["run"], started["seq"]);
    assert_eq!(used[0]["text"]["model.0"], "a-model");
    let usage = &used[0]["structure"]["usage"];
    assert_eq!(usage["partial"], false);
    assert_eq!(usage["turns"], 4);
    assert_eq!(usage["messages"], 2, "a message on two lines is one");
    assert_eq!(usage["largest_prompt"], 152);
    assert_eq!(usage["models"][0]["output"], 40);
    assert_eq!(usage["models"][0]["spend_nano_usd"], 500_000_000);
    let to: Vec<&Value> = usage["shares"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["to"])
        .collect();
    assert_eq!(
        to,
        [
            &serde_json::json!({"item": "I-1"}),
            &serde_json::json!({"shared": ["I-1"]}),
            &serde_json::json!("overhead"),
        ]
    );

    // The item's tokens: m1's input and cache tokens exactly; the one
    // stretch's output and spend, which crossed into the claim's message,
    // shared.
    let show: Value = serde_json::from_str(&r(&["--json", "show", "I-1"])).unwrap();
    let tokens = &show["data"]["tokens"];
    assert_eq!(tokens.as_array().unwrap().len(), 1, "{tokens}");
    assert_eq!(tokens[0]["seat"], "wren");
    assert_eq!(tokens[0]["model"], "a-model");
    let exact = &tokens[0]["exact"];
    assert_eq!(
        (
            &exact["input"],
            &exact["cache_read"],
            &exact["cache_write"],
            &exact["output"]
        ),
        (
            &Value::from(2),
            &Value::from(100),
            &Value::from(50),
            &Value::from(0)
        )
    );
    assert_eq!(tokens[0]["shared"][0]["items"], serde_json::json!(["I-1"]));
    assert_eq!(tokens[0]["shared"][0]["tokens"]["output"], 40);
    // How `ris show` says them is its render's (render/tests/show.rs).

    let shown = last_run();
    assert_eq!(shown["run"], started["seq"]);
    assert_eq!(shown["models"][0]["model"], "a-model");
    assert_eq!(shown["models"][0]["tokens"]["cache_read"], 110);
    assert!(shown["length_ms"].is_u64(), "{shown}");
    let logs = r(&["logs", "wren"]);
    let top: Vec<&str> = logs.lines().take(2).collect();
    assert!(
        top[0].starts_with("used: 2 messages, 2 tool calls, 4 turns, largest prompt 152 tokens"),
        "{logs}"
    );
    assert_eq!(
        top[1],
        "  a-model: input 3, output 40, cache read 110, cache write 50, spend $0.5000"
    );

    // A run whose output reports no use records none, not zeros, and
    // status says so of the seat's latest run.
    fs::write(output, "not the tool's output\n").unwrap();
    r(&["seat", "start", "wren"]);
    assert_eq!(events("run_used").len(), 1);
    assert_eq!(last_run(), Value::Null);
    assert!(!r(&["logs", "wren"]).contains("used:"));
}

#[test]
fn a_seats_usage_windows_are_its_tools_latest_report_shown_by_status() {
    let p = UsageProject::new("usage-windows");
    let event = |windows: Value| {
        serde_json::json!({
            "type": "rate_limit_event",
            "rate_limit_info": {"status": "allowed", "resetsAt": 1_798_143_000_u64,
                                "rateLimitType": "five_hour", "unifiedWindows": windows}
        })
    };
    let earlier = event(serde_json::json!({
        "five_hour": {"utilization": 0.2, "resetsAt": 1_798_143_000_u64, "status": "allowed"}
    }));
    let later = event(serde_json::json!({
        "five_hour": {"utilization": 0.37, "resetsAt": 1_798_143_000_u64, "status": "allowed"},
        "seven_day": {"utilization": 0.33, "resetsAt": 1_798_574_400_u64, "status": "allowed"}
    }));
    // An event with no windows, after them, leaves the report as it was.
    let bare = serde_json::json!({
        "type": "rate_limit_event",
        "rate_limit_info": {"status": "allowed", "rateLimitType": "five_hour"}
    });
    let result = serde_json::json!({"type": "result", "subtype": "success", "is_error": false});
    fs::write(&p.output, format!("{earlier}\n{later}\n{bare}\n{result}\n")).unwrap();

    let usage = |seat: &str| -> Value {
        let json: Value = serde_json::from_str(&p.ris(&["--json", "status"])).unwrap();
        json["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == seat)
            .unwrap()["usage"]
            .clone()
    };
    assert_eq!(usage("wren"), Value::Null, "no run has reported");

    p.ris(&["seat", "start", "wren"]);
    let reported = usage("wren");
    assert_eq!(
        reported["windows"],
        serde_json::json!([
            {"name": "five_hour", "used": 0.37, "resets_at": 1_798_143_000_000_u64},
            {"name": "seven_day", "used": 0.33, "resets_at": 1_798_574_400_000_u64}
        ]),
        "{reported}"
    );
    assert!(reported["read_at"].is_u64(), "{reported}");
    let status = p.ris(&["status"]);
    assert!(
        status.contains(
            "five_hour 37% used, resets 2026-12-24 20:10 UTC; \
             seven_day 33% used, resets 2026-12-29 20:00 UTC"
        ),
        "{status}"
    );
    // A seat whose tool reported nothing shows none.
    assert_eq!(usage("yew"), Value::Null);
    // A seat with no threshold records no hold on its stop.
    let stops = p.events("run_stopped");
    assert!(
        stops[0]["structure"].get("held_back_until").is_none(),
        "{stops:?}"
    );

    // A later run that reports nothing leaves the seat's report.
    fs::write(&p.output, format!("{result}\n")).unwrap();
    p.ris(&["seat", "start", "wren"]);
    assert_eq!(usage("wren"), reported);
}

/// A run whose tool reports a window at the seat's threshold stops with
/// the time that window resets recorded on its stop, which the
/// supervisor starts the seat again at, and `ris status` shows the seat
/// held back, with the window, the share, the threshold and the reset.
#[test]
fn a_run_that_reports_a_window_at_its_seats_threshold_records_when_it_resets() {
    let p = UsageProject::with_wren("held-back", "hold_back = { five_hour = \"90%\" }\n");
    // 2100-01-01 00:00 UTC, in seconds, as the tool gives it: later
    // than any machine's clock this test runs on.
    let reset = 4_102_444_800_u64;
    let windows = serde_json::json!({
        "type": "rate_limit_event",
        "rate_limit_info": {"status": "allowed_warning", "resetsAt": reset,
                            "rateLimitType": "five_hour", "unifiedWindows": {
            "five_hour": {"utilization": 0.95, "resetsAt": reset, "status": "allowed_warning"}
        }}
    });
    let result = serde_json::json!({"type": "result", "subtype": "success", "is_error": false});
    fs::write(&p.output, format!("{windows}\n{result}\n")).unwrap();

    p.ris(&["seat", "start", "wren"]);
    let stops = p.events("run_stopped");
    assert_eq!(
        stops[0]["structure"]["held_back_until"],
        reset * 1000,
        "{stops:?}"
    );
    let json: Value = serde_json::from_str(&p.ris(&["--json", "status"])).unwrap();
    let wren = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "wren")
        .unwrap()
        .clone();
    assert_eq!(wren["stopped"]["reason"], "held_back", "{wren}");
    assert_eq!(wren["stopped"]["held_back"]["until"], reset * 1000);
    let status = p.ris(&["status"]);
    assert!(
        status.contains(
            "held back near its usage limit: five_hour 95% used, at its threshold of 90%, \
             resets 2100-01-01 00:00 UTC"
        ) && status.contains("holds back at five_hour at 90%"),
        "{status}"
    );
}
