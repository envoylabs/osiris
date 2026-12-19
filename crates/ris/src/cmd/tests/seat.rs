use std::path::{Path, PathBuf};

use ris::config::{AgentConfig, ChecksConfig, Role, RunnerConfig};
use ris::runner::GitDirs;

use ris::project::CliError;

use super::{Outcome, Places, agent_args, handed_on, start_of, started_line};

/// The value that follows `flag` in `args`.
fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| panic!("no {flag} in {args:?}"));
    &args[at + 1]
}

#[test]
fn a_seat_s_agent_is_started_with_what_its_role_and_the_project_allow() {
    let cfg = AgentConfig {
        role: Role::Builder,
        runner: None,
        model: Some("a-model".to_owned()),
        reasoning: Some("high".to_owned()),
        person_setup: None,
        allow_read: Vec::new(),
        allow_write: Vec::new(),
        start: true,
    };
    let mut runner = RunnerConfig::default();
    runner.write.push("cache/of/the/build".to_owned());
    runner.network.push("crates.example".to_owned());
    runner
        .allow
        .insert("builder".to_owned(), vec!["Bash(make:*)".to_owned()]);
    runner.allow.insert(
        "auditor".to_owned(),
        vec!["Bash(only-an-auditor:*)".to_owned()],
    );
    let git = GitDirs {
        common: PathBuf::from("repo/.git"),
        own: Some(PathBuf::from("repo/.git/worktrees/rook")),
    };
    let places = Places {
        root: Path::new("repo"),
        rules: Path::new("repo/OSIRIS.md"),
        dir: Path::new("repo-rook"),
        git: Some(&git),
        rebase: None,
    };
    let checks = ChecksConfig::default();
    let claude = ris::adapter::named(None).unwrap();
    let args = agent_args(claude, "rook", &cfg, &runner, &checks, &places);

    // The prompt is the seat's own, and the model and the reasoning
    // level the ones it names.
    assert_eq!(
        after(&args, "-p"),
        ris::runner::prompt("rook", Role::Builder)
    );
    assert_eq!(after(&args, "--model"), "a-model");
    assert_eq!(after(&args, "--effort"), "high");

    // Allowed: what the role is, with the project's additions for that
    // role and for no other.
    let allowed = after(&args, "--allowedTools");
    for rule in ris::adapter::claude::allowlist(Role::Builder, &checks, &[]) {
        assert!(allowed.contains(&rule), "{rule} is not in {allowed}");
    }
    assert!(allowed.contains("Bash(make:*)"), "{allowed}");
    assert!(!allowed.contains("only-an-auditor"), "{allowed}");

    // Denied: an edit of each file that sets its limits, in the main
    // checkout, in its own directory and in its git directories.
    let denied = after(&args, "--disallowedTools");
    for file in [
        "repo/.osiris/config.toml",
        "repo/OSIRIS.md",
        "repo-rook/CLAUDE.md",
        "repo/.git/hooks",
    ] {
        assert!(
            denied.contains(&format!("Edit(/{file})")),
            "{file}: {denied}"
        );
    }

    // The sandbox: it writes the store and the project's additions and
    // never the protected files, and reaches the project's hosts.
    let settings: serde_json::Value = serde_json::from_str(after(&args, "--settings")).unwrap();
    let list = |at: &serde_json::Value| -> Vec<String> {
        at.as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let write = list(&settings["sandbox"]["filesystem"]["allowWrite"]);
    assert!(write.contains(&"repo/.osiris".to_owned()), "{write:?}");
    assert!(
        write.contains(&"cache/of/the/build".to_owned()),
        "{write:?}"
    );
    let deny = list(&settings["sandbox"]["filesystem"]["denyWrite"]);
    for file in ["repo/.osiris/config.toml", "repo/.osiris/after-merge"] {
        assert!(deny.contains(&file.to_owned()), "{file}: {deny:?}");
    }
    assert_eq!(
        list(&settings["sandbox"]["network"]["allowedDomains"]),
        runner.network
    );

    // A seat with no model named asks for none, one with no reasoning
    // level named runs at medium, and one that only reads is given no
    // git directory to write.
    let reader = AgentConfig {
        role: Role::Auditor,
        model: None,
        reasoning: None,
        ..cfg.clone()
    };
    let args = agent_args(claude, "wren", &reader, &runner, &checks, &places);
    assert!(!args.contains(&"--model".to_owned()), "{args:?}");
    assert_eq!(after(&args, "--effort"), "medium");
    assert!(after(&args, "--allowedTools").contains("only-an-auditor"));
    let settings: serde_json::Value = serde_json::from_str(after(&args, "--settings")).unwrap();
    let write = list(&settings["sandbox"]["filesystem"]["allowWrite"]);
    assert!(
        !write.iter().any(|w| w.starts_with("repo/.git")),
        "{write:?}"
    );
    // The auditor may write the store and not the checkout the checks
    // after merges run in.
    assert!(write.contains(&"repo/.osiris".to_owned()), "{write:?}");
    let deny = list(&settings["sandbox"]["filesystem"]["denyWrite"]);
    assert!(
        deny.contains(&"repo/.osiris/after-merge".to_owned()),
        "{deny:?}"
    );

    // On the other tool the level goes as a setting, as written, and
    // medium where the binding names none.
    let codex = ris::adapter::named(Some("codex")).unwrap();
    let on_codex = AgentConfig {
        runner: Some("codex".to_owned()),
        reasoning: Some("xhigh".to_owned()),
        ..cfg.clone()
    };
    let effort = |args: &[String]| -> Vec<String> {
        args.windows(2)
            .filter(|w| w[0] == "-c" && w[1].starts_with("model_reasoning_effort="))
            .map(|w| w[1].clone())
            .collect()
    };
    let args = agent_args(codex, "finch", &on_codex, &runner, &checks, &places);
    assert_eq!(effort(&args), ["model_reasoning_effort=\"xhigh\""]);
    let unset = AgentConfig {
        reasoning: None,
        ..on_codex
    };
    let args = agent_args(codex, "finch", &unset, &runner, &checks, &places);
    assert_eq!(effort(&args), ["model_reasoning_effort=\"medium\""]);
}

/// Whether a seat's tool loads the person's own setup: as the seat's
/// binding says, else as `[runner]` says, else loaded. On each adapter,
/// with the key on, off and unset in each place, the seat's own winning.
#[test]
fn a_seat_loads_the_person_s_setup_unless_its_binding_or_the_runner_says_not() {
    let places = Places {
        root: Path::new("repo"),
        rules: Path::new("repo/OSIRIS.md"),
        dir: Path::new("repo-rook"),
        git: None,
        rebase: None,
    };
    let checks = ChecksConfig::default();
    // What shows each adapter's run leaves the person's setup out.
    let claude = ris::adapter::named(Some("claude")).unwrap();
    let codex = ris::adapter::named(Some("codex")).unwrap();
    let left_out = |adapter: &dyn ris::adapter::Adapter, args: &[String]| match adapter.name() {
        "claude" => args.iter().any(|a| a == "--setting-sources"),
        _ => args.iter().any(|a| a == "--ignore-user-config"),
    };
    for adapter in [claude, codex] {
        for (seat, runner, loaded) in [
            (None, None, true),
            (None, Some(true), true),
            (None, Some(false), false),
            (Some(true), None, true),
            (Some(false), None, false),
            (Some(true), Some(false), true),
            (Some(false), Some(true), false),
        ] {
            let cfg = AgentConfig {
                role: Role::Builder,
                runner: Some(adapter.name().to_owned()),
                model: None,
                reasoning: None,
                person_setup: seat,
                allow_read: Vec::new(),
                allow_write: Vec::new(),
                start: true,
            };
            let runner_cfg = RunnerConfig {
                person_setup: runner,
                ..RunnerConfig::default()
            };
            assert_eq!(runner_cfg.loads_person_setup(&cfg), loaded);
            let args = agent_args(adapter, "rook", &cfg, &runner_cfg, &checks, &places);
            assert_eq!(
                left_out(adapter, &args),
                !loaded,
                "{} with the seat's {seat:?} and the runner's {runner:?}: {args:?}",
                adapter.name()
            );
        }
    }
}

/// A seat's own read entry reaches its run and no other seat's, on each
/// adapter: in Claude Code's allowed tools, and in the limits the other
/// tool's hook holds the seat to. A project-wide read entry reaches
/// every seat's.
#[test]
fn a_seat_s_own_entry_is_in_its_run_alone() {
    let places = Places {
        root: Path::new("repo"),
        rules: Path::new("repo/OSIRIS.md"),
        dir: Path::new("repo-rook"),
        git: None,
        rebase: None,
    };
    let checks = ChecksConfig::default();
    let mut runner = RunnerConfig::default();
    runner
        .allow
        .insert("read".to_owned(), vec!["Bash(cat *)".to_owned()]);
    // What a run is allowed, as its command line carries it.
    let allowed = |args: &[String]| -> String {
        match args.iter().position(|a| a == "--allowedTools") {
            Some(at) => args[at + 1].clone(),
            None => {
                let hook = args
                    .iter()
                    .find_map(|a| a.strip_prefix("hooks="))
                    .expect("the hook is given");
                let command = format!("v = {hook}").parse::<toml::Table>().unwrap()["v"]
                    ["PreToolUse"][0]["hooks"][0]["command"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let limits = command.rsplit(' ').next().unwrap();
                ris::hook::Limits::decoded(limits).unwrap().allow.join(",")
            }
        }
    };
    for adapter in ["claude", "codex"] {
        let seat = |allow_read: &[&str]| AgentConfig {
            role: Role::Builder,
            runner: Some(adapter.to_owned()),
            model: None,
            reasoning: None,
            person_setup: None,
            allow_read: allow_read.iter().map(|s| (*s).to_owned()).collect(),
            allow_write: Vec::new(),
            start: true,
        };
        let tool = ris::adapter::named(Some(adapter)).unwrap();
        let own = agent_args(
            tool,
            "rook",
            &seat(&["Bash(rg *)"]),
            &runner,
            &checks,
            &places,
        );
        let other = agent_args(tool, "finch", &seat(&[]), &runner, &checks, &places);
        assert!(allowed(&own).contains("Bash(rg *)"), "{adapter}: {own:?}");
        assert!(
            !allowed(&other).contains("Bash(rg *)"),
            "{adapter}: {other:?}"
        );
        for args in [&own, &other] {
            assert!(allowed(args).contains("Bash(cat *)"), "{adapter}: {args:?}");
        }
    }
}

/// A start still running when `ris up` stops watching is started; one
/// that failed is said with the first line of its setup fault, and one
/// already stopped with the first line its `ris seat start` printed.
#[test]
fn a_start_is_said_by_how_it_went_and_the_first_line_of_what_it_said() {
    let said = "its start failed before its run: wren has nowhere to work yet\n  next: x\n";
    let running = start_of("wren", Outcome::Running, said);
    assert_eq!(running.outcome, Outcome::Running);
    assert_eq!(running.line, started_line("wren"));
    let failed = start_of("wren", Outcome::Failed, said);
    assert_eq!(failed.outcome, Outcome::Failed);
    assert_eq!(
        failed.line,
        "wren: failed to start: its start failed before its run: wren has nowhere to work yet"
    );
    let stopped = start_of("wren", Outcome::Stopped, "nothing to claim\n");
    assert_eq!(stopped.outcome, Outcome::Stopped);
    assert_eq!(
        stopped.line,
        "wren: started and already stopped: nothing to claim"
    );
    assert_eq!(stopped.seat, "wren");
}

/// The arguments `e` is handed over with, where it is a hand-over.
fn carried(e: &CliError) -> Option<Vec<&str>> {
    match e {
        CliError::HandOver { args, .. } => Some(args.iter().map(String::as_str).collect()),
        _ => None,
    }
}

#[test]
fn a_seat_s_process_that_has_appended_is_still_handed_over_to_carry_on() {
    // What a read fails with once the process has appended its run's
    // start: no other command is handed over then.
    let interrupted = CliError::Interrupted {
        kind: "spot_picked".into(),
        seq: 42,
        recorded: vec!["run_started (event 40)".into()],
    };
    let handed = handed_on(interrupted, "wren", true, Some(0));
    assert_eq!(
        carried(&handed),
        Some(vec![
            "seat",
            "start",
            "wren",
            "--after-run",
            "--status=0",
            "--quiet",
        ])
    );
    let met = handed.newer_log().unwrap();
    assert_eq!((met.kind, met.seq), ("spot_picked", 42));
    assert!(met.recorded.is_empty());
}

#[test]
fn a_hand_over_already_made_keeps_its_own_arguments() {
    let handed = handed_on(CliError::Other("x".into()), "wren", false, Some(1));
    assert!(matches!(handed, CliError::Other(_)));
    let first = handed_on(
        CliError::Interrupted {
            kind: "spot_picked".into(),
            seq: 42,
            recorded: vec!["run_started (event 40)".into()],
        },
        "wren",
        false,
        Some(3),
    );
    let again = handed_on(first, "wren", false, Some(0));
    assert_eq!(
        carried(&again),
        Some(vec!["seat", "start", "wren", "--after-run", "--status=3"])
    );
}
