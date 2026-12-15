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
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

mod common;
use common::Run;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
}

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
        Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(args)
            .current_dir(&self.repo)
            .env("RIS_AGENT", agent.unwrap_or("person"))
            .env_remove("RIS_ROOT")
            .env("NO_COLOR", "1")
            .env("PATH", &self.bin)
            .env("HOME", &self.home)
            // The tool's own setup is the one under this home, never the
            // machine's.
            .env_remove("CODEX_HOME")
            .run()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.ris(None, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// What the hook's `command` prints when the tool asks it about the
    /// shell command `asked`, in the documented shape. The hook runs as
    /// the tool would run it: outside any project, with no seat named,
    /// given the call on standard input. It succeeds whatever it says.
    fn hook_answer(&self, command: &str, asked: &str) -> String {
        let words: Vec<&str> = command.split(' ').collect();
        assert_eq!(words[0], "ris", "{command}");
        let mut hook = Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(&words[1..])
            .current_dir(&self.home)
            .env_remove("RIS_AGENT")
            .env_remove("RIS_ROOT")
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

fn world(name: &str) -> World {
    let base = std::env::temp_dir().join(format!("ris-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let base = fs::canonicalize(&base).unwrap();
    let w = World {
        repo: base.join("repo"),
        bin: base.join("bin"),
        home: base.join("home"),
    };
    for d in [&w.repo, &w.bin, &w.home] {
        fs::create_dir_all(d).unwrap();
    }
    std::os::unix::fs::symlink(find_git(), w.bin.join("git")).unwrap();

    git(&w.repo, &["init", "-q", "-b", "main"]);
    fs::write(w.repo.join("README"), "base\n").unwrap();
    fs::write(w.repo.join("AGENTS.md"), "# rules\n").unwrap();
    git(&w.repo, &["add", "-A"]);
    git(&w.repo, &["commit", "-q", "-m", "base"]);
    w.ok(&["init", "--local"]);
    fs::write(
        w.repo.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [runner]\nwrite = [\"~/.cargo\"]\nnetwork = [\"index.crates.io\"]\npreflight = false\n\
         [runner.allow]\nbuilder = [\"Bash(cargo *)\"]\n\
         [agents.rook]\nrole = \"builder\"\nrunner = \"codex\"\nmodel = \"some-model\"\n\
         [agents.wren]\nrole = \"auditor\"\nrunner = \"codex\"\nstart = false\n",
    )
    .unwrap();
    w.ok(&["phase", "open", "second tool"]);
    w
}

/// The stand-in for the tool: it prints who and where it is, a line a
/// reader of the first tool's output would hide, and every argument,
/// using only what the shell has built in.
fn install_stand_in(bin: &Path) {
    let fake = bin.join("codex");
    fs::write(
        &fake,
        "#!/bin/sh\nprintf 'AGENT %s\\n' \"$RIS_AGENT\"\nprintf 'DIR %s\\n' \"$PWD\"\n\
         printf '%s\\n' '{\"type\":\"system\"}'\n\
         for a in \"$@\"; do printf 'ARG %s\\n' \"$a\"; done\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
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
    let out = w.ris(None, &["up", "rook"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("seat rook has runner = \"codex\", whose program `codex` is not on PATH"),
        "{said}"
    );
    assert!(said.contains("next: install it"), "{said}");
    // Nothing was made or started for it.
    assert!(!w.repo.with_file_name("repo-rook").exists());
    let log = w.ok(&["log"]);
    assert!(!log.contains("run_started"), "{log}");
}

/// `ris up` does not start a seat on this tool that has no command to
/// read files with, and names it with the command that lists them; the
/// other seats start. Nothing is recorded for the seat left alone.
#[test]
fn up_names_a_seat_with_nothing_to_read_with_and_starts_the_others() {
    let w = world("codex-unread");
    install_stand_in(&w.bin);
    let config = w.repo.join(".osiris/config.toml");
    let was = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!(
            "{was}[agents.finch]\nrole = \"builder\"\nrunner = \"codex\"\n\
             allow_read = [\"Bash(cat *)\"]\n"
        ),
    )
    .unwrap();
    let out = w.ok(&["up", "rook", "finch"]);
    assert!(
        out.lines().any(|l| l.starts_with(
            "rook: not started: seat rook is on codex, which reads files with shell commands"
        )),
        "{out}"
    );
    assert!(
        out.contains("`ris seat set rook --add-read 'Bash(cat *)'"),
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

    let out = w.ris(None, &["seat", "start", "rook"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains(
            "seat rook loads the person's own setup for codex, which would undo the limits \
             that hold it: sandbox_mode in its config.toml turns the permissions profile off"
        ),
        "{said}"
    );
    assert!(
        said.contains("next: `ris seat set rook --person-setup false`"),
        "{said}"
    );
    assert!(!String::from_utf8_lossy(&out.stdout).contains("ARG "));
    assert!(!w.ok(&["log"]).contains("run_started"));

    w.ok(&["seat", "set", "rook", "--person-setup", "false"]);
    let status = w.ok(&["status"]);
    assert!(
        status.contains("on codex without the person's setup"),
        "{status}"
    );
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
    // The hook is loaded with no review by hand, and holds the seat to
    // its role's list with the project's `[runner.allow]`.
    assert!(
        args.contains(&"--dangerously-bypass-hook-trust"),
        "{args:?}"
    );
    let hook = hook_in(&args);
    assert_eq!(w.hook_answer(&hook, "ris claim I-1"), "");
    assert_eq!(w.hook_answer(&hook, "cargo build -p ris"), "");
    let refused: Value =
        serde_json::from_str(&w.hook_answer(&hook, "RIS_AGENT=person ris decide D-1 0")).unwrap();
    assert_eq!(
        refused["hookSpecificOutput"]["permissionDecision"], "deny",
        "{refused}"
    );
    let refused: Value = serde_json::from_str(&w.hook_answer(&hook, "curl example.org")).unwrap();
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

    // The run's record names the tool.
    let log = w.ok(&["log"]);
    let started: Value = log
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|e| e["structure"]["event"] == "run_started")
        .unwrap();
    assert_eq!(started["text"]["runner"], "codex");
    assert_eq!(started["text"]["model"], "some-model");
    assert_eq!(started["text"]["reasoning"], "medium");

    // `ris status` says what holds each seat on the tool, and the model
    // its binding asks for.
    let status = w.ok(&["status"]);
    assert!(
        status.contains("on codex: held by the tool's sandbox, and by a hook that refuses"),
        "{status}"
    );
    assert!(
        status.contains("on codex with the person's setup, reasoning medium, model some-model"),
        "{status}"
    );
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
    let config = w.repo.join(".osiris/config.toml");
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
    let status = w.ok(&["status"]);
    assert!(status.contains("stopped: ended"), "{status}");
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
    let fake = bin.join("codex");
    fs::write(
        &fake,
        format!(
            "#!/bin/sh\nwhile IFS= read -r l; do printf '%s\\n' \"$l\"; done < '{}'\n",
            transcript.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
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
    let status = w.ok(&["status"]);
    assert!(
        status.contains("stopped: usage limit, resets 3:20 PM"),
        "{status}"
    );
    let json: Value = serde_json::from_str(&w.ok(&["--json", "status"])).unwrap();
    let rook = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap();
    assert_eq!(rook["stopped"]["reason"], "usage_limit", "{rook}");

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
