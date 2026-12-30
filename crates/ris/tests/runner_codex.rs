//! A seat whose `runner` is `codex` is started on the OpenAI agent CLI
//! with osiris's limits as one of that tool's permissions profiles. A
//! stand-in program named `codex` prints what it was given: no test
//! here needs the tool, an account or the network.
//!
//! Every command runs with a PATH of one directory this test makes,
//! holding `git` and, once the test puts it there, the stand-in: the
//! tool is found or not found by what the test did, whatever the
//! machine has installed.

use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use serde_json::Value;

use crate::common;
use common::Run;

/// `git` as this test's own PATH finds it.
fn find_git() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("git"))
        .find(|g| g.is_file())
        .expect("git is on PATH")
}

struct World {
    repo: PathBuf,
    bin: PathBuf,
    home: PathBuf,
}

impl World {
    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Output {
        common::ris_command(&self.repo, Some(agent.unwrap_or("person")))
            .args(args)
            .env("PATH", &self.bin)
            .env("HOME", &self.home)
            // The tool's own setup is the one under this home, never the
            // machine's.
            .env_remove("CODEX_HOME")
            .run()
    }

    fn ok(&self, args: &[&str]) -> String {
        common::printed(args, self.ris(None, args))
    }

    /// What the hook's `command` prints when the tool asks it about the
    /// shell command `asked`, in the documented shape. The hook runs as
    /// the tool would run it: outside any project, with no seat given,
    /// given the call on standard input. It succeeds whatever it says.
    fn hook_answer(&self, command: &str, asked: &str) -> String {
        let words: Vec<&str> = command.split(' ').collect();
        assert_eq!(words[0], "ris", "{command}");
        // Mutable by interface: `std::process::ChildStdin` is taken from the child to write the call and close its input.
        let mut hook = common::ris_command(&self.home, None)
            .args(&words[1..])
            .env("PATH", &self.bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let call = serde_json::json!({
            "session_id": "s", "cwd": self.repo, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_use_id": "t",
            "tool_input": { "command": asked },
        });
        hook.stdin
            .take()
            .unwrap()
            .write_all(call.to_string().as_bytes())
            .unwrap();
        let out = common::finish(hook, command);
        assert!(out.status.success(), "the hook answers: {asked}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
}

/// The project every [`World`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "runner-codex",
    make: project,
};

/// A repository on `main` whose one commit holds a README and the
/// project's own rules, AGENTS.md; a project in it with rook, a builder,
/// and wren, an attended auditor, both on the second tool; and its phase
/// open.
fn project(repo: &Path) {
    common::built::repository(
        repo,
        &[("README", "base\n"), ("AGENTS.md", "# rules\n")],
        common::built::Init::Local,
    );
    common::built::configure(
        repo,
        "[runner]\nwrite = [\"~/.cargo\"]\nnetwork = [\"index.crates.io\"]\npreflight = false\n\
         [runner.allow]\nbuilder = [\"Bash(cargo *)\"]\n\
         [agents.rook]\nrole = \"builder\"\nrunner = \"codex\"\nmodel = \"some-model\"\n\
         [agents.wren]\nrole = \"auditor\"\nrunner = \"codex\"\nstart = false\n",
    );
    common::built::person(repo, &["phase", "open", "second tool"]);
}

fn world(name: &str) -> World {
    let base = common::scratch(name);
    let w = World {
        repo: PROJECT.copy_to(&base.join("repo")),
        bin: base.join("bin"),
        home: base.join("home"),
    };
    for d in [&w.bin, &w.home] {
        fs::create_dir_all(d).unwrap();
    }
    std::os::unix::fs::symlink(find_git(), w.bin.join("git")).unwrap();
    w
}

/// The stand-in for the tool: it prints who and where it is, a line a
/// reader of the first tool's output would hide, and every argument,
/// using only what the shell has built in.
fn install_stand_in(bin: &Path) {
    common::stand_in(
        &bin.join("codex"),
        "printf 'AGENT %s\\n' \"$RIS_AGENT\"\nprintf 'DIR %s\\n' \"$PWD\"\n\
         printf '%s\\n' '{\"type\":\"system\"}'\n\
         for a in \"$@\"; do printf 'ARG %s\\n' \"$a\"; done\n",
    );
}

/// The arguments the stand-in printed.
fn args_in(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| l.strip_prefix("ARG "))
        .collect()
}

/// The profile the stand-in was given, parsed as the tool parses the
/// value of `-c`: as TOML.
fn profile_in(args: &[&str]) -> toml::Table {
    let value = args
        .iter()
        .find_map(|a| a.strip_prefix("permissions.osiris="))
        .unwrap_or_else(|| panic!("a profile is given: {args:?}"));
    format!("v = {value}").parse::<toml::Table>().unwrap()["v"]
        .as_table()
        .unwrap()
        .clone()
}

/// The command of the hook the stand-in was given, from the hooks
/// setting parsed as the tool parses the value of `-c`: as TOML.
fn hook_in(args: &[&str]) -> String {
    let value = args
        .iter()
        .find_map(|a| a.strip_prefix("hooks="))
        .unwrap_or_else(|| panic!("a hook is given: {args:?}"));
    format!("v = {value}").parse::<toml::Table>().unwrap()["v"]["PreToolUse"][0]["hooks"][0]
        ["command"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The paths of a profile's filesystem table that are given as `how`.
fn given(profile: &toml::Table, how: &str) -> Vec<String> {
    profile["filesystem"]
        .as_table()
        .unwrap()
        .iter()
        .filter(|(_, v)| v.as_str() == Some(how))
        .map(|(k, _)| k.clone())
        .collect()
}

#[test]
fn up_refuses_a_seat_whose_tool_is_not_on_path_before_anything_changes() {
    let w = world("codex-absent");
    // The preflight looks for it, so it is on for this project.
    common::built::reconfigure(&w.repo, |c| c.replace("preflight = false\n", ""));
    // Looked for on the PATH the process is given; the words are
    // `ris::preflight::seats::render`'s, tested beside it.
    let out = w.ris(None, &["up", "rook"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("`codex` is not on PATH"), "{said}");
    // Nothing was made or started for it.
    assert!(!w.repo.with_file_name("repo-rook").exists());
    let log = w.ok(&["log"]);
    assert!(!log.contains("run_started"), "{log}");
}

/// `ris up` does not start a seat on this tool that has no command to
/// read files with, and says so with the command that lists them; the
/// other seats start. Nothing is recorded for the seat left alone.
#[test]
fn up_names_a_seat_with_nothing_to_read_with_and_starts_the_others() {
    let w = world("codex-unread");
    install_stand_in(&w.bin);
    common::built::reconfigure(&w.repo, |was| {
        format!(
            "{was}[agents.finch]\nrole = \"builder\"\nrunner = \"codex\"\n\
             allow_read = [\"Bash(cat *)\"]\n"
        )
    });
    // Which seats have nothing to read with, and the words for each, are
    // `cannot_read`'s, tested beside it.
    let out = w.ok(&["up", "rook", "finch"]);
    assert!(
        out.lines().any(|l| l.starts_with("rook: not started: ")),
        "{out}"
    );
    assert!(
        out.lines().any(|l| l.starts_with("finch: started")),
        "{out}"
    );
    assert!(
        !out.lines().any(|l| l.starts_with("rook: started")),
        "{out}"
    );
    let log = w.ok(&["log"]);
    assert!(
        !log.lines()
            .any(|l| l.contains("run_started") && l.contains("\"rook\"")),
        "{log}"
    );
}

/// A seat that loads the person's own setup for the tool is refused
/// before it starts when that setup sets `sandbox_mode`, which would turn
/// its permissions profile off; nothing is recorded. Set not to load it,
/// the seat starts, with the person's config left out.
#[test]
fn a_seat_that_would_load_a_sandbox_mode_is_refused_before_it_starts() {
    let w = world("codex-setup");
    install_stand_in(&w.bin);
    w.ok(&["worktree", "rook"]);
    let codex_home = w.home.join(".codex");
    fs::create_dir_all(&codex_home).unwrap();
    fs::write(
        codex_home.join("config.toml"),
        "model = \"theirs\"\nsandbox_mode = \"danger-full-access\"\n",
    )
    .unwrap();

    // The setup is read from the home the process is given; the words of
    // the refusal are `refuse_setup_undoing_limits`', tested beside it.
    let out = w.ris(None, &["seat", "start", "rook"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("sandbox_mode in its config.toml turns the permissions profile off"),
        "{said}"
    );
    assert!(!String::from_utf8_lossy(&out.stdout).contains("ARG "));
    assert!(!w.ok(&["log"]).contains("run_started"));

    w.ok(&["seat", "set", "rook", "--person-setup", "false"]);
    let text = w.ok(&["seat", "start", "rook"]);
    assert!(args_in(&text).contains(&"--ignore-user-config"), "{text}");
}

#[test]
fn a_seat_on_the_second_tool_runs_under_a_profile_of_its_limits() {
    let w = world("codex-run");
    install_stand_in(&w.bin);
    w.ok(&["worktree", "rook"]);
    let text = w.ok(&["seat", "start", "rook"]);
    let args = args_in(&text);
    assert!(text.contains("AGENT rook"), "{text}");
    assert!(
        text.lines()
            .any(|l| l.starts_with("DIR ") && l.ends_with("/repo-rook")),
        "it runs in its worktree: {text}"
    );

    // An unattended run, with the person's settings loaded, since the
    // config says nothing of them, and none of the first tool's
    // arguments.
    assert_eq!(args[0], "exec");
    for flag in ["--json", "--ephemeral"] {
        assert!(args.contains(&flag), "{flag} in {args:?}");
    }
    assert!(!args.contains(&"--ignore-user-config"), "{args:?}");
    let model = args.iter().position(|a| *a == "-m").unwrap();
    assert_eq!(args[model + 1], "some-model");
    assert!(args.contains(&"approval_policy=\"never\""), "{args:?}");
    assert!(args.contains(&"default_permissions=\"osiris\""), "{args:?}");
    for theirs in ["--allowedTools", "--settings", "--permission-mode"] {
        assert!(!args.contains(&theirs), "{theirs} in {args:?}");
    }
    // The hook is loaded with no review by hand, and its command, run as
    // the tool runs it, answers in the tool's shape. Which commands a
    // role's list with the project's `[runner.allow]` lets through is
    // the hook's deciding, tested beside it (tests/hook.rs).
    assert!(
        args.contains(&"--dangerously-bypass-hook-trust"),
        "{args:?}"
    );
    let hook = hook_in(&args);
    assert_eq!(w.hook_answer(&hook, "cargo build -p ris"), "");
    let refused: Value = serde_json::from_str(&w.hook_answer(&hook, "curl example.org")).unwrap();
    assert_eq!(
        refused["hookSpecificOutput"]["permissionDecision"], "deny",
        "{refused}"
    );
    assert_eq!(
        refused["hookSpecificOutput"]["hookEventName"], "PreToolUse",
        "{refused}"
    );
    assert!(
        refused["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("not a command a builder seat may run"),
        "{refused}"
    );
    let prompt = args.last().unwrap();
    assert!(prompt.contains("RIS_AGENT is set to rook"), "{prompt}");
    assert!(prompt.contains("`ris rules`"), "{prompt}");

    let profile = profile_in(&args);
    let write = given(&profile, "write");
    let read = given(&profile, "read");
    // The store, what a commit needs in the git directory and never the
    // directory whole, and `[runner] write` under the home directory.
    for w_ in [
        "/repo/.osiris",
        "/repo/.git/objects",
        "/repo/.git/refs",
        "/repo/.git/worktrees/repo-rook",
    ] {
        assert!(write.iter().any(|x| x.ends_with(w_)), "{w_} in {write:?}");
    }
    assert!(!write.iter().any(|x| x.ends_with(".git")), "{write:?}");
    assert!(
        write.contains(&w.home.join(".cargo").display().to_string()),
        "{write:?}"
    );
    // Its own directory, through the workspace entry.
    let files = profile["filesystem"].as_table().unwrap();
    assert_eq!(files[":workspace_roots"]["."].as_str(), Some("write"));
    assert_eq!(files[":workspace_roots"][".codex"].as_str(), Some("read"));
    // The files that set its limits, read-only inside what is writable:
    // the configuration, every rules file either tool loads, in the
    // main checkout and its own directory, and what git runs.
    for f in [
        "/repo/.osiris/config.toml",
        "/repo/.osiris/checks.toml",
        "/repo/AGENTS.md",
        "/repo-rook/AGENTS.md",
        "/repo-rook/AGENTS.override.md",
        "/repo-rook/OSIRIS.md",
        "/repo-rook/CLAUDE.md",
        "/repo/.git/hooks",
        "/repo/.git/config",
        "/repo-rook/.git",
    ] {
        assert!(read.iter().any(|x| x.ends_with(f)), "{f} in {read:?}");
        assert!(!write.iter().any(|x| x.ends_with(f)), "{f} in {write:?}");
    }
    // The listed host and no other, with the proxy that enforces it.
    assert_eq!(profile["network"]["enabled"].as_bool(), Some(true));
    let hosts = profile["network"]["domains"].as_table().unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts["index.crates.io"].as_str(), Some("allow"));
    let enable = args.iter().position(|a| *a == "--enable").unwrap();
    assert_eq!(args[enable + 1], "network_proxy");

    // The run's record gives the tool.
    let log = w.ok(&["log"]);
    let started: Value = log
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|e| e["structure"]["event"] == "run_started")
        .unwrap();
    assert_eq!(started["text"]["runner"], "codex");
    assert_eq!(started["text"]["model"], "some-model");
    assert_eq!(started["text"]["reasoning"], "medium");

    // `ris status` gives what holds each seat on the tool, and the model
    // its binding asks for; the words are `seat_lines`', tested beside it.
    let json: Value = serde_json::from_str(&w.ok(&["--json", "status"])).unwrap();
    let rook = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap();
    assert_eq!(rook["runner"], "codex");
    assert_eq!(rook["model"], "some-model");
    assert_eq!(rook["held_by"].as_array().unwrap().len(), 3);

    // Its run is shown as the tool printed it, and still is once the
    // seat is moved to the first tool, whose reader would hide the
    // bookkeeping line: a run is read as the tool that wrote it.
    let shown = w.ok(&["logs", "rook"]);
    assert!(shown.contains("{\"type\":\"system\"}"), "{shown}");
    let config = w.repo.join(common::built::CONFIG_FILE);
    let was = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        was.replace(
            "role = \"builder\"\nrunner = \"codex\"",
            "role = \"builder\"",
        ),
    )
    .unwrap();
    let shown = w.ok(&["logs", "rook"]);
    assert!(shown.contains("{\"type\":\"system\"}"), "{shown}");
    let json: Value = serde_json::from_str(&w.ok(&["--json", "status"])).unwrap();
    let rook = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap()
        .clone();
    assert_eq!(rook["stopped"]["reason"], "no_result", "{rook}");
    fs::write(&config, was).unwrap();

    // An auditor never writes the tree: its directory is not writable,
    // the store is.
    let text = w.ok(&["seat", "start", "wren"]);
    let profile = profile_in(&args_in(&text));
    assert!(
        !profile["filesystem"]
            .as_table()
            .unwrap()
            .contains_key(":workspace_roots"),
        "{profile:?}"
    );
    let write = given(&profile, "write");
    assert!(write.iter().any(|x| x.ends_with("/repo/.osiris")));
    assert!(!write.iter().any(|x| x.contains(".git")), "{write:?}");
}

/// A run of the tool kept as a fixture: one that picks up by the rules,
/// edits, fails a check and stops on a usage limit.
const LIMIT_RUN: &str = include_str!("fixtures/codex/limit.jsonl");

/// A stand-in for the tool that prints `run` as its output, a line at a
/// time with only what the shell has built in. The run is kept in a
/// file beside the stand-in's directory, which the test makes.
fn install_playing(bin: &Path, run: &str) {
    let transcript = bin.with_file_name("run.jsonl");
    fs::write(&transcript, run).unwrap();
    common::stand_in(
        &bin.join("codex"),
        &format!(
            "while IFS= read -r l; do printf '%s\\n' \"$l\"; done < '{}'\n",
            transcript.display()
        ),
    );
}

#[test]
fn a_run_on_the_second_tool_is_read_as_a_run_on_the_first_is() {
    let w = world("codex-read");
    install_playing(&w.bin, LIMIT_RUN);
    w.ok(&["worktree", "rook"]);
    w.ok(&["seat", "start", "rook", "--quiet"]);

    // `ris logs` shows what was said, each command and change, and how
    // the turn ended, with the tool's bookkeeping left out.
    let shown = w.ok(&["logs", "rook"]);
    for said in [
        "→ Bash ris inbox",
        "→ Bash ris claim I-1",
        "Claimed I-1; adding the function it asks for.",
        "→ Edit src/lib.rs (update)",
        "→ Bash cargo test (failed, exit 101)",
        "== turn failed: You’ve hit your usage limit. Try again at 3:20 PM. ==",
    ] {
        assert!(shown.contains(said), "{said} in {shown}");
    }
    assert!(!shown.contains("thread.started"), "{shown}");

    // `ris status` says why it stopped, in the tool's words for when.
    let json: Value = serde_json::from_str(&w.ok(&["--json", "status"])).unwrap();
    let rook = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap();
    assert_eq!(rook["stopped"]["reason"], "usage_limit", "{rook}");
    assert_eq!(rook["stopped"]["resets"], "3:20 PM", "{rook}");

    // The cold-start drill finds the commands the run made, in its log as
    // the runner keeps it, read by the adapter that wrote it.
    let runs: Vec<PathBuf> = fs::read_dir(w.repo.join(".osiris/runs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let log = fs::read_to_string(&runs[0]).unwrap();
    let reads = ris::adapter::named(Some("codex")).unwrap();
    let uses = reads.tool_uses(&log);
    assert_eq!(uses[0].command(), Some("ris inbox"));
    assert_eq!(ris::drill::cold_start(&uses), Vec::<String>::new());
}

#[test]
fn up_says_what_holds_a_seat_it_starts_on_the_second_tool() {
    let w = world("codex-up");
    install_stand_in(&w.bin);
    // A seat on this tool starts once it has a command to read with.
    w.ok(&["seat", "allow", "--add-read", "Bash(cat *)"]);
    let said = w.ok(&["up", "rook"]);
    let lines: Vec<&str> = said.lines().collect();
    let started = lines
        .iter()
        .position(|l| l.starts_with("rook: started"))
        .unwrap_or_else(|| panic!("rook started: {said}"));
    assert!(
        lines[started + 1]
            .starts_with("rook: on codex: held by the tool's sandbox, and by a hook that refuses"),
        "{said}"
    );
    assert!(
        lines.iter().any(|l| l.contains("experimental")),
        "the hosts rest on an experimental feature: {said}"
    );
}

/// The stand-in for the tool with an app server: run as `codex
/// app-server`, it reads the `initialize` request and answers it, then
/// reads the two lines ris writes after that answer and prints `answer`;
/// run as an agent, it ends once ris has noted asking the app server, so
/// that the run outlasts the asking, and fails at the tests' deadline
/// where no note comes.
fn install_app_server(bin: &Path, answer: &str) {
    let noted = common::until_ready(
        "[ -f \"$RIS_ROOT/.osiris/usage/$RIS_AGENT.asked.json\" ]",
        "ris to note asking the app server",
    );
    common::stand_in(
        &bin.join("codex"),
        &format!(
            "if [ \"$1\" = app-server ]; then read a; printf '%s\\n' '{{\"id\":0,\"result\":{{}}}}'; \
             read b; read c; printf '%s\\n' '{answer}'; exit 0; fi\n{noted}"
        ),
    );
}

/// rook as `ris status --json` gives it in the world `w`.
fn rook_status(w: &World) -> Value {
    let json: Value = serde_json::from_str(&w.ok(&["--json", "status"])).unwrap();
    json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .cloned()
        .unwrap()
}

#[test]
fn a_seat_on_the_second_tool_has_its_usage_asked_of_the_tools_app_server() {
    let w = world("codex-app-server");
    install_app_server(
        &w.bin,
        r#"{"id":1,"result":{"rateLimits":{"primary":{"usedPercent":42,"windowDurationMins":300,"resetsAt":1798143000},"secondary":{"usedPercent":7,"windowDurationMins":10080,"resetsAt":1798700000}}}}"#,
    );
    w.ok(&["worktree", "rook"]);
    w.ok(&["seat", "start", "rook", "--quiet"]);
    let rook = rook_status(&w);
    let windows: Vec<(&str, f64, u64)> = rook["usage"]["windows"]
        .as_array()
        .unwrap_or_else(|| panic!("rook has a report: {rook}"))
        .iter()
        .map(|w| {
            (
                w["name"].as_str().unwrap(),
                w["used"].as_f64().unwrap(),
                w["length_mins"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        windows,
        [("primary", 0.42, 300), ("secondary", 0.07, 10080)]
    );
    assert_eq!(rook["usage_unread"], Value::Null);
}

#[test]
fn an_app_server_that_answers_with_an_error_leaves_no_report_and_status_says_so() {
    let w = world("codex-app-server-error");
    install_app_server(&w.bin, r#"{"id":1,"error":{"message":"not logged in"}}"#);
    w.ok(&["worktree", "rook"]);
    w.ok(&["seat", "start", "rook", "--quiet"]);
    let rook = rook_status(&w);
    assert_eq!(rook["usage"], Value::Null);
    assert!(
        rook["usage_unread"]
            .as_str()
            .is_some_and(|words| words.contains("not logged in")),
        "{rook}"
    );
    assert!(
        w.ok(&["status"])
            .contains("usage could not be read from its tool: the tool answered with an error"),
        "status says why there is no report"
    );
}
