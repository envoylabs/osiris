use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Parser;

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

/// The names the log has seen, which `ris up` reports when the file no
/// longer has them, each named here by one thing alone: heron wrote an
/// item it no longer holds, wren audited it, rook raised a decision,
/// kestrel sent a message and kite was sent one. The person, who sent a
/// message too, is no seat. finch holds an item, and is also its author:
/// a claim records both, so no log the commands write tells the two
/// apart, as none tells a seat that took a decision from the one that
/// raised it, and the test holds neither of those two readings.
#[test]
fn every_seat_the_log_names_is_found_and_the_person_is_not() {
    use crate::cmd::own;
    use ris_core::command::Command;
    use ris_core::ids::{Actor, AgentName, ItemId};
    use ris_core::primitives::{DecisionClass, MessageKind};
    let seat = |name: &str| AgentName(name.to_owned());
    let p = own::project("names-in-log");
    own::open(&p, "the work");
    own::add(&p, "written, merged and audited");
    own::add(&p, "held");
    own::merged(&p, 1, "abc");
    let text = |field: &str, said: &str| p.text(field, said).unwrap();
    let message = |from: Actor, to: &str| Command::MessageSend {
        from,
        to: seat(to),
        kind: MessageKind::Question,
        about: None,
        body: text("body", "a word"),
    };
    for command in [
        Command::Audit {
            item: ItemId(1),
            by: seat("wren"),
        },
        Command::Claim {
            item: ItemId(2),
            agent: seat("finch"),
        },
        Command::DecisionRaise {
            by: Actor::Agent(seat("rook")),
            about: None,
            class: DecisionClass::Substantive,
            question: text("question", "Which engine?"),
            options: vec![text("option.0", "first"), text("option.1", "second")],
            recommended: 0,
            rationale: text("rationale", ""),
        },
        message(Actor::Agent(seat("kestrel")), "kite"),
        message(Actor::Person, "kite"),
    ] {
        own::run(&p, &command);
    }
    let l = p.load().unwrap();
    assert_eq!(
        super::names_in_log(&l.state),
        ["finch", "heron", "kestrel", "kite", "rook", "wren"]
    );
}

/// A seat whose own setup for its tool would undo its limits is refused
/// before it starts, listing each thing and the two ways out; with
/// nothing undone it starts.
#[test]
fn a_seat_whose_own_setup_undoes_its_limits_is_refused_with_the_ways_out() {
    assert!(super::refuse_setup_undoing_limits("rook", "codex", &[]).is_ok());
    let undone = ["sandbox_mode in its config.toml turns the permissions profile off".to_owned()];
    match super::refuse_setup_undoing_limits("rook", "codex", &undone) {
        Err(CliError::Config(said)) => assert_eq!(
            said,
            "seat rook loads the person's own setup for codex, which would undo the limits that \
             hold it: sandbox_mode in its config.toml turns the permissions profile off\n  \
             next: `ris seat set rook --person-setup false`, or take it out of that setup"
        ),
        other => panic!("expected a refusal, got {other:?}"),
    }
    let two = [undone[0].clone(), "another".to_owned()];
    match super::refuse_setup_undoing_limits("rook", "codex", &two) {
        Err(CliError::Config(said)) => assert!(
            said.contains("permissions profile off; another\n")
                && said.ends_with("or take them out of that setup"),
            "{said}"
        ),
        other => panic!("expected a refusal, got {other:?}"),
    }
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
        hold_back: std::collections::BTreeMap::new(),
    };
    let runner = RunnerConfig {
        // Cargo's home, granted whole as a build cache.
        write: vec!["cache/of/the/build".to_owned(), "home/.cargo".to_owned()],
        network: vec!["crates.example".to_owned()],
        allow: BTreeMap::from([
            ("builder".to_owned(), vec!["Bash(make:*)".to_owned()]),
            (
                "auditor".to_owned(),
                vec!["Bash(only-an-auditor:*)".to_owned()],
            ),
        ]),
        ..RunnerConfig::default()
    };
    let git = GitDirs {
        common: PathBuf::from("repo/.git"),
        own: Some(PathBuf::from("repo/.git/worktrees/rook")),
    };
    let places = Places {
        root: Path::new("repo"),
        rules: Path::new("repo/OSIRIS.md"),
        dir: Path::new("repo-rook"),
        cargo_home: Some(Path::new("home/.cargo")),
        git: Some(&git),
        rebase: None,
    };
    let checks = ChecksConfig::default();
    let claude = ris::adapter::named(None).unwrap();
    let args = agent_args(claude, "rook", &cfg, &runner, &checks, &places);

    // The prompt is the seat's own, and the model and the reasoning
    // level the ones it gives.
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
    assert!(write.contains(&"home/.cargo".to_owned()), "{write:?}");
    let deny = list(&settings["sandbox"]["filesystem"]["denyWrite"]);
    for file in [
        "repo/.osiris/config.toml",
        "repo/.osiris/after-merge",
        "repo/.osiris/.cargo",
        // What cargo, run as the person, reads as configuration or runs,
        // and what the person's shell sources at its start.
        "home/.cargo/config.toml",
        "home/.cargo/config",
        "home/.cargo/credentials.toml",
        "home/.cargo/bin",
        "home/.cargo/env",
    ] {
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
    // medium where the binding gives none.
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
        cargo_home: None,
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
                hold_back: std::collections::BTreeMap::new(),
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
        cargo_home: None,
        git: None,
        rebase: None,
    };
    let checks = ChecksConfig::default();
    let runner = RunnerConfig {
        allow: BTreeMap::from([("read".to_owned(), vec!["Bash(cat *)".to_owned()])]),
        ..RunnerConfig::default()
    };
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
            hold_back: std::collections::BTreeMap::new(),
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
    let spot_picked = ris_core::unknown::Unknown::Kind("spot_picked".into());
    let interrupted = CliError::Interrupted {
        unknown: spot_picked.clone(),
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
    assert_eq!((met.unknown, met.seq), (&spot_picked, 42));
    assert!(met.recorded.is_empty());
}

#[test]
fn a_hand_over_already_made_keeps_its_own_arguments() {
    let handed = handed_on(CliError::Other("x".into()), "wren", false, Some(1));
    assert!(matches!(handed, CliError::Other(_)));
    let first = handed_on(
        CliError::Interrupted {
            unknown: ris_core::unknown::Unknown::Kind("spot_picked".into()),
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

/// `ris seat <args>` as `agent` in `p`, parsed as the command line parses
/// it and run as `ris` runs it: what it gives, and its words.
fn seat_said(p: &ris::project::Project, agent: &str, args: &[&str]) -> Result<String, String> {
    use ris_core::ids::{Actor, AgentName};
    let cli = crate::Cli::try_parse_from(["ris", "seat"].iter().chain(args))
        .unwrap_or_else(|e| panic!("ris seat {}: {e}", args.join(" ")));
    let crate::Cmd::Seat { action } = &cli.command else {
        unreachable!("parsed as `ris seat`")
    };
    let actor = match agent {
        "person" => Actor::Person,
        seat => Actor::Agent(AgentName(seat.to_owned())),
    };
    crate::seat(p, &actor, false, action)
        .map(|out| out.text)
        .map_err(|e| e.to_string())
}

/// The configuration file of the project at `root`.
fn config_of(root: &Path) -> String {
    std::fs::read_to_string(root.join(".osiris/config.toml")).unwrap()
}

/// The commands that changed the configuration, as the log records them.
fn config_changes(p: &ris::project::Project) -> Vec<String> {
    p.load()
        .unwrap()
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::ConfigChanged { command } => serde_json::to_value(command)
                .ok()?
                .as_str()
                .map(str::to_owned),
            _ => None,
        })
        .collect()
}

/// A seat reports a missing permission as a setup fault, which the
/// person may not, and which is no decision; it stands until the seat's
/// next run starts.
#[test]
fn a_setup_fault_is_a_seat_s_and_stands_until_its_next_run() {
    use crate::cmd::own;
    use ris_core::command::Command;
    use ris_core::ids::{Actor, AgentName};
    let p = own::project("seat-fault");
    own::open(&p, "faults");
    // heron is a seat of the template's.
    let heron = AgentName("heron".to_owned());
    let faults = |p: &ris::project::Project| {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .find(|s| s.seat == "heron")
            .unwrap()
            .faults
    };
    assert!(
        super::fault(&p, &Actor::Person, "x", None).is_err(),
        "a seat's only"
    );
    let said = super::fault(
        &p,
        &Actor::Agent(heron.clone()),
        "the build cannot reach the mirror host",
        None,
    )
    .unwrap();
    assert!(said.text.contains("setup fault recorded"), "{}", said.text);
    assert_eq!(faults(&p), ["the build cannot reach the mirror host"]);
    assert!(
        p.load().unwrap().state.decisions.is_empty(),
        "no decision is raised"
    );

    let runner = p.text("runner", "claude").unwrap();
    own::run(
        &p,
        &Command::RunStart {
            seat: heron,
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
    assert!(faults(&p).is_empty());
}

/// A run the log has started and not stopped is running in `ris status`
/// only while its run lock is owned: with the lock let go of, as when
/// the run's process is gone and no supervisor has recorded its stop,
/// the seat is not running and says why it stopped: its run file, cut
/// off empty, holds no result.
#[test]
fn a_run_whose_lock_is_not_owned_is_not_running() {
    use crate::cmd::own;
    use ris::status::StopReason;
    use ris_core::command::Command;
    use ris_core::ids::{Actor, AgentName};
    let p = own::project("seat-run-gone");
    own::open(&p, "cut");
    let runner = p.text("runner", "claude").unwrap();
    own::run(
        &p,
        &Command::RunStart {
            seat: AgentName("heron".to_owned()),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
    let started = p.load().unwrap().state.running[&AgentName("heron".to_owned())];
    let runs = p.runs_dir();
    std::fs::create_dir_all(&runs).unwrap();
    std::fs::write(ris::runner::run_file(&runs, "heron", started), "").unwrap();
    let heron = |p: &ris::project::Project| {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .find(|s| s.seat == "heron")
            .unwrap()
    };
    let held = ris::lock::own(&ris::status::run_lock_file(&p, "heron"))
        .unwrap()
        .unwrap();
    let live = heron(&p);
    assert!(live.running, "{live:?}");
    assert!(live.stopped.is_none(), "{live:?}");

    ris::lock::let_go(held).unwrap();
    let gone = heron(&p);
    assert!(!gone.running, "{gone:?}");
    assert_eq!(
        gone.stopped.map(|s| s.reason),
        Some(StopReason::NoResult),
        "the log still has the run started, and its stop is read from its file"
    );
    assert!(
        p.load()
            .unwrap()
            .state
            .running
            .contains_key(&AgentName("heron".to_owned()))
    );
}

/// A seat whose run stopped on its usage limit, with the reset recorded
/// on its stop, is shown in `ris status` with when the supervisor starts
/// it again, while the supervisor is alive; with none alive, nothing
/// starts it, the supervisor is said to be due, and its line says so.
#[test]
fn a_seat_stopped_on_its_limit_shows_when_the_supervisor_starts_it_again() {
    use crate::cmd::own;
    use ris::status::StopReason;
    use ris_core::command::Command;
    use ris_core::ids::{Actor, AgentName};
    let p = own::project("seat-limit");
    own::open(&p, "limit");
    let heron = AgentName("heron".to_owned());
    let runner = p.text("runner", "claude").unwrap();
    own::run(
        &p,
        &Command::RunStart {
            seat: heron.clone(),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
    let started = p.load().unwrap().state.running[&heron];
    let runs = p.runs_dir();
    std::fs::create_dir_all(&runs).unwrap();
    // The run's output as Claude Code ends a run on its limit.
    let reset_seconds = ris::project::now_millis() / 1000 + 3600;
    let output = [
        serde_json::json!({"type": "rate_limit_event", "rate_limit_info":
            {"status": "rejected", "resetsAt": reset_seconds}}),
        serde_json::json!({"type": "result", "is_error": true,
            "result": "You've hit your 5-hour limit · resets 3:20am (UTC)"}),
    ]
    .map(|v| v.to_string())
    .join("\n");
    std::fs::write(ris::runner::run_file(&runs, "heron", started), output).unwrap();
    // The stop as the run's process records it, from that output.
    let reads = ris::adapter::named(Some("claude")).unwrap();
    let output = super::run_output(&ris::runner::run_file(&runs, "heron", started));
    let end = super::run_end(reads, output.as_deref());
    let stop = super::stop(
        heron.clone(),
        &Actor::Person,
        Some(1),
        None,
        end.as_ref(),
        None,
        None,
    );
    assert!(matches!(
        stop,
        Command::RunStop { resets_at, unreachable: false, usage_limit: Some(true), .. }
            if resets_at == Some(reset_seconds * 1000)
    ));
    // A stop whose run's output was not read does not say how it ended.
    let unread = super::stop(heron.clone(), &Actor::Person, None, None, None, None, None);
    assert!(matches!(
        unread,
        Command::RunStop {
            usage_limit: None,
            ..
        }
    ));
    own::run(&p, &stop);
    let heron_now = |p: &ris::project::Project| {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .find(|s| s.seat == "heron")
            .unwrap()
    };

    let lock = ris::status::supervisor_lock_file(&p);
    let held = ris::lock::own(&lock).unwrap().unwrap();
    let supervised = heron_now(&p).stopped.unwrap();
    assert_eq!(supervised.reason, StopReason::UsageLimit);
    assert_eq!(supervised.restarts_at, Some(reset_seconds * 1000));

    ris::lock::let_go(held).unwrap();
    let alone = heron_now(&p).stopped.unwrap();
    assert_eq!(alone.reason, StopReason::UsageLimit);
    assert_eq!(alone.restarts_at, None, "no supervisor starts it");
    assert!(
        ris::status::supervisor(&p, &p.load().unwrap()).due,
        "a seat waits for its limit, which only a supervisor acts on"
    );
}

/// A run that ended because its agent tool could not reach its service
/// has its stop recorded as such, from what its run file holds, and
/// `ris status` then says that end and, while the supervisor is alive,
/// when the seat is started again to try once more; with none alive,
/// nothing starts it.
#[test]
fn a_run_that_reached_no_service_is_recorded_so_and_shown_with_its_next_start() {
    use crate::cmd::own;
    use ris::status::StopReason;
    use ris_core::command::Command;
    use ris_core::event::Structure;
    use ris_core::ids::{Actor, AgentName};
    let p = own::project("seat-unreachable");
    own::open(&p, "unreachable");
    let heron = AgentName("heron".to_owned());
    let runner = p.text("runner", "claude").unwrap();
    own::run(
        &p,
        &Command::RunStart {
            seat: heron.clone(),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
    let l = p.load().unwrap();
    let started = l.state.running[&heron];
    let runs = p.runs_dir();
    std::fs::create_dir_all(&runs).unwrap();
    // The run's output as Claude Code ends a run whose service it could
    // not reach, after its own retries.
    let output = [
        serde_json::json!({"type": "system", "subtype": "api_retry", "attempt": 10,
            "max_retries": 10}),
        serde_json::json!({"type": "result", "subtype": "success", "is_error": true,
            "api_error_status": null, "api_error": "connection_failed",
            "result": "API Error: Can't reach the API server"}),
    ]
    .map(|v| v.to_string())
    .join("\n");
    std::fs::write(ris::runner::run_file(&runs, "heron", started), output).unwrap();
    // The stop as it is recorded for a run whose process is gone, from
    // that output.
    own::run(&p, &super::gone_stop(&p, &l, &Actor::Person, "heron", None));
    let l = p.load().unwrap();
    let stop = l
        .event(ris::supervise::latest_stop(&l.log, &heron).unwrap())
        .unwrap();
    assert!(matches!(
        stop.structure,
        Structure::RunStopped {
            unreachable: true,
            usage_limit: Some(false),
            resets_at: None,
            ..
        }
    ));
    let heron_now = |p: &ris::project::Project| {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .find(|s| s.seat == "heron")
            .unwrap()
    };

    let lock = ris::status::supervisor_lock_file(&p);
    let held = ris::lock::own(&lock).unwrap().unwrap();
    let supervised = heron_now(&p).stopped.unwrap();
    assert_eq!(supervised.reason, StopReason::Unreachable);
    assert_eq!(
        supervised.words,
        "its agent tool could not reach its service"
    );
    let first = u64::try_from(ris::supervise::REACH_FIRST.as_millis()).unwrap();
    assert_eq!(supervised.restarts_at, Some(stop.at + first));

    ris::lock::let_go(held).unwrap();
    let alone = heron_now(&p).stopped.unwrap();
    assert_eq!(alone.reason, StopReason::Unreachable);
    assert_eq!(alone.restarts_at, None, "no supervisor starts it");
    assert!(
        ris::status::supervisor(&p, &p.load().unwrap()).due,
        "a seat waits to try its service again, which only a supervisor acts on"
    );
}

/// The person adds a seat, its lines written after the rest with the
/// comments kept; a seat is refused one, as is a name the file has and
/// a role there is none of. A name the log has seen is never given to
/// another seat, though the file no longer has it.
#[test]
fn the_person_adds_seats_and_a_name_in_the_log_is_never_reused() {
    use crate::cmd::own;
    let p = own::project("seat-add");
    let out = seat_said(&p, "person", &["add", "plover", "--role", "builder"]).unwrap();
    assert!(out.contains("seat plover added"), "{out}");
    let text = config_of(&p.root);
    assert!(text.contains("# osiris configuration"), "comments kept");
    assert!(
        text.ends_with("[agents.plover]\nrole = \"builder\"\nrunner = \"claude\"\n"),
        "{text}"
    );
    let was = config_of(&p.root);
    let said = seat_said(&p, "heron", &["add", "kite", "--role", "lead"]).unwrap_err();
    assert!(said.contains("the person's"), "{said}");
    assert!(seat_said(&p, "person", &["add", "plover", "--role", "lead"]).is_err());
    assert!(
        crate::Cli::try_parse_from(["ris", "seat", "add", "kite", "--role", "boss"]).is_err(),
        "a role there is none of is refused by the command line"
    );
    assert_eq!(config_of(&p.root), was);

    // plover claims, so the log has its name; out of the file, the name is
    // still refused.
    own::open(&p, "seats");
    own::add(&p, "a task");
    own::run(
        &p,
        &ris_core::command::Command::Claim {
            item: ris_core::ids::ItemId(1),
            agent: ris_core::ids::AgentName("plover".to_owned()),
        },
    );
    std::fs::write(
        p.root.join(".osiris/config.toml"),
        was.replace(
            "[agents.plover]\nrole = \"builder\"\nrunner = \"claude\"\n",
            "",
        ),
    )
    .unwrap();
    let said = seat_said(&p, "person", &["add", "plover", "--role", "auditor"]).unwrap_err();
    assert!(said.contains("never given to another seat"), "{said}");
}

/// A seat's binding gives its runner and model without the file being
/// edited by hand: `ris seat add` writes them, `ris seat set` changes one
/// seat's, and `ris seat name-runners` writes the runner a binding with
/// none is read as. Each leaves the rest of the file as it was, each
/// refusal writes nothing, and each is the person's.
#[test]
fn the_person_binds_a_seat_to_its_runner_and_model() {
    use crate::cmd::own;
    let p = own::project("seat-bind");
    let root = p.root.clone();
    let read = || config_of(&root);

    let out = seat_said(
        &p,
        "person",
        &[
            "add",
            "finch",
            "--role",
            "builder",
            "--runner",
            "codex",
            "--model",
            "gpt-5.5",
            "--reasoning",
            "xhigh",
        ],
    )
    .unwrap();
    assert!(
        out.contains(
            "seat finch added, on codex with the person's setup, reasoning xhigh, model gpt-5.5"
        ),
        "{out}"
    );
    assert!(
        read().ends_with(
            "[agents.finch]\nrole = \"builder\"\nrunner = \"codex\"\nmodel = \"gpt-5.5\"\n\
             reasoning = \"xhigh\"\n"
        ),
        "{}",
        read()
    );
    // A level the tool does not take, and a runner no adapter has, are
    // refused, listing those there are, and nothing is written.
    let was = read();
    let said = seat_said(
        &p,
        "person",
        &["add", "owl", "--role", "builder", "--reasoning", "ultra"],
    )
    .unwrap_err();
    assert!(
        said.contains("it takes low, medium, high, xhigh, max"),
        "{said}"
    );
    let said = seat_said(
        &p,
        "person",
        &["add", "kite", "--role", "builder", "--runner", "cursor"],
    )
    .unwrap_err();
    assert!(
        said.contains(
            "no runner adapter is named `cursor`; the runner adapters are: claude, codex"
        ),
        "{said}"
    );
    assert_eq!(read(), was);

    // A seat added by hand, before runner lines were written: read as on
    // the first tool, and name-runners gives it the line, once.
    std::fs::write(
        root.join(".osiris/config.toml"),
        format!("{was}\n# added by hand\n[agents.kite]\nrole = \"auditor\"\n"),
    )
    .unwrap();
    let opened = ris::project::Project::open(&root).unwrap();
    let kite = ris::status::seats(&opened, &opened.load().unwrap())
        .into_iter()
        .find(|s| s.seat == "kite")
        .unwrap();
    assert_eq!(kite.runner, "claude");
    let was = read();
    let out = seat_said(&p, "person", &["name-runners"]).unwrap();
    assert!(
        out.contains("runner = \"claude\" written for kite"),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "[agents.kite]\nrole = \"auditor\"\n",
            "[agents.kite]\nrole = \"auditor\"\nrunner = \"claude\"\n"
        )
    );
    let out = seat_said(&p, "person", &["name-runners"]).unwrap();
    assert!(out.contains("nothing changed"), "{out}");

    // Set: one seat's lines change, and nothing else.
    let was = read();
    let out = seat_said(
        &p,
        "person",
        &["set", "finch", "--runner", "claude", "--default-model"],
    )
    .unwrap();
    assert!(
        out.contains(
            "seat finch is on claude with the person's setup, reasoning xhigh, \
             on the tool's default model"
        ),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "runner = \"codex\"\nmodel = \"gpt-5.5\"\n",
            "runner = \"claude\"\n"
        )
    );
    let was = read();
    let out = seat_said(&p, "person", &["set", "finch", "--reasoning", "high"]).unwrap();
    assert!(out.contains("reasoning high"), "{out}");
    assert_eq!(
        read(),
        was.replace("reasoning = \"xhigh\"\n", "reasoning = \"high\"\n")
    );
    // Whether it loads the person's setup: written as a boolean, said in
    // the reply, and read so by status.
    let was = read();
    let out = seat_said(&p, "person", &["set", "finch", "--person-setup", "false"]).unwrap();
    assert!(
        out.contains("on claude without the person's setup"),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "reasoning = \"high\"\n",
            "reasoning = \"high\"\nperson_setup = false\n"
        )
    );
    let opened = ris::project::Project::open(&root).unwrap();
    let seats = ris::status::seats(&opened, &opened.load().unwrap());
    let setup_of = |name: &str| seats.iter().find(|s| s.seat == name).unwrap().person_setup;
    assert!(!setup_of("finch"));
    assert!(setup_of("kite"), "loaded where nothing says");
    let was = read();
    for args in [
        &["set", "finch"][..],
        &["set", "nobody", "--runner", "codex"],
        &["set", "finch", "--runner", "cursor"],
        &["set", "finch", "--reasoning", "ultra"],
    ] {
        assert!(seat_said(&p, "person", args).is_err(), "{args:?}");
    }
    assert_eq!(read(), was, "a refused set writes nothing");

    // Only the person binds seats.
    for args in [
        &["add", "owl", "--role", "builder"][..],
        &["set", "finch", "--runner", "codex"],
        &["name-runners"],
    ] {
        let said = seat_said(&p, "heron", args).unwrap_err();
        assert!(said.contains("the person's"), "{said}");
    }
    assert_eq!(read(), was);
}

/// `ris seat set` says when a change takes effect: a threshold from the
/// seat's next claim, since each claim reads it from the configuration;
/// what reaches the agent only when a run starts, from its next run; and
/// for a change of both, which part holds when.
#[test]
fn a_set_says_when_a_threshold_and_the_rest_take_effect() {
    use crate::cmd::own;
    let p = own::project("seat-set-when");
    seat_said(&p, "person", &["add", "finch", "--role", "builder"]).unwrap();
    let next = |args: &[&str]| {
        let out = seat_said(&p, "person", args).unwrap();
        out.lines()
            .find_map(|l| l.strip_prefix("  next: "))
            .unwrap_or_else(|| panic!("no next line: {out}"))
            .to_owned()
    };
    let claim = "its thresholds hold at once, from the seat's next claim, while it runs as well";
    let run = "it holds from the seat's next run, which `ris up finch` starts";
    assert_eq!(
        next(&["set", "finch", "--hold-back", "five_hour=90%"]),
        claim
    );
    assert_eq!(
        next(&["set", "finch", "--clear-hold-back", "five_hour"]),
        claim
    );
    assert_eq!(next(&["set", "finch", "--reasoning", "high"]), run);
    assert_eq!(
        next(&[
            "set",
            "finch",
            "--reasoning",
            "medium",
            "--hold-back",
            "weekly=80%"
        ]),
        format!("{claim}; the rest of the change: {run}")
    );
}

/// What a seat may read and write with is listed for it alone with `ris
/// seat set`, and for every seat with `ris seat allow`, each changing its
/// key alone in a file that holds comments. A seat added on a tool that
/// reads by shell command is told what it needs until it has it; a write
/// entry on a seat that never writes is refused; and only the person
/// changes the lists.
#[test]
fn the_person_lists_what_seats_may_read_and_write_with() {
    use crate::cmd::own;
    let p = own::project("seat-lists");
    let root = p.root.clone();
    let read = || config_of(&root);

    let out = seat_said(
        &p,
        "person",
        &["add", "finch", "--role", "builder", "--runner", "codex"],
    )
    .unwrap();
    let needs = "seat finch is on codex, which reads files with shell commands";
    assert!(out.contains(needs), "{out}");
    assert!(
        out.contains("`ris seat set finch --add-read 'Bash(cat *)'"),
        "{out}"
    );

    // Its own lists: each key alone, after its last key.
    let was = read();
    let out = seat_said(
        &p,
        "person",
        &[
            "set",
            "finch",
            "--add-read",
            "Bash(cat *)",
            "--add-read",
            "Bash(ls *)",
            "--add-write",
            "Bash(just *)",
        ],
    )
    .unwrap();
    assert!(
        out.contains("finch alone may read with: Bash(cat *), Bash(ls *)"),
        "{out}"
    );
    assert!(!out.contains(needs), "it has a command to read with: {out}");
    assert_eq!(
        read(),
        was.replace(
            "runner = \"codex\"\n",
            "runner = \"codex\"\nallow_read = [\"Bash(cat *)\", \"Bash(ls *)\"]\n\
             allow_write = [\"Bash(just *)\"]\n"
        )
    );
    let was = read();
    seat_said(
        &p,
        "person",
        &["set", "finch", "--remove-write", "Bash(just *)"],
    )
    .unwrap();
    assert_eq!(
        read(),
        was.replace("allow_write = [\"Bash(just *)\"]\n", "")
    );

    // An auditor never writes: refused, and nothing is written.
    let was = read();
    let said = seat_said(&p, "person", &["set", "wren", "--add-write", "Bash(rm *)"]).unwrap_err();
    assert!(
        said.contains("seat wren is an auditor, which never writes"),
        "{said}"
    );
    assert_eq!(read(), was);

    // Every seat's: the file has no [runner.allow] (the template's is a
    // comment), so the table is added at its end and nothing else moves.
    let was = read();
    let out = seat_said(&p, "person", &["allow", "--add-read", "Bash(rg *)"]).unwrap();
    assert!(
        out.contains("every seat may read with: Bash(rg *)"),
        "{out}"
    );
    assert_eq!(
        read(),
        format!(
            "{}\n\n[runner.allow]\nread = [\"Bash(rg *)\"]\n",
            was.trim_end()
        )
    );
    let was = read();
    seat_said(&p, "person", &["allow", "--add-write", "Bash(make *)"]).unwrap();
    assert_eq!(
        read(),
        was.replace(
            "read = [\"Bash(rg *)\"]\n",
            "read = [\"Bash(rg *)\"]\nwrite = [\"Bash(make *)\"]\n"
        )
    );

    let was = read();
    for args in [
        &["allow", "--add-read", "Bash(curl *)"][..],
        &["set", "finch", "--add-read", "Bash(curl *)"],
    ] {
        let said = seat_said(&p, "heron", args).unwrap_err();
        assert!(said.contains("the person's"), "{said}");
    }
    assert_eq!(read(), was);
}

/// Each of `ris seat add`, `set` and `allow` records that the person
/// changed the configuration, which the person's steps count, and one
/// that leaves the file as it was records nothing.
#[test]
fn a_change_to_the_configuration_is_recorded_and_no_change_is_not() {
    use crate::cmd::own;
    let p = own::project("seat-changed");
    let root = p.root.clone();
    seat_said(&p, "person", &["add", "plover", "--role", "builder"]).unwrap();
    seat_said(&p, "person", &["set", "plover", "--model", "some-model"]).unwrap();
    seat_said(&p, "person", &["allow", "--add-read", "Bash(cat *)"]).unwrap();
    assert_eq!(config_changes(&p), ["seat_add", "seat_set", "seat_allow"]);

    // The same again changes nothing in the file, and records nothing.
    let was = config_of(&root);
    seat_said(&p, "person", &["set", "plover", "--model", "some-model"]).unwrap();
    seat_said(&p, "person", &["allow", "--add-read", "Bash(cat *)"]).unwrap();
    assert_eq!(config_of(&root), was);
    assert_eq!(config_changes(&p).len(), 3);
}

/// `ris seat pause` with no seat named pauses every seat in the
/// configuration and says which item each holding one finishes; a seat
/// the configuration does not name is refused as unknown.
#[test]
fn a_pause_names_what_each_seat_finishes_and_refuses_an_unknown_seat() {
    use crate::cmd::own::{self, add, open, run};
    use ris_core::command::Command;
    use ris_core::ids::{Actor, AgentName, ItemId};

    let p = own::project("seat-pause");
    open(&p, "pause");
    add(&p, "one");
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".to_owned()),
        },
    );
    let unknown = super::set_paused(&p, &Actor::Person, Some("nobody"), true).err();
    assert!(
        matches!(&unknown, Some(CliError::UnknownAgent(name)) if name == "nobody"),
        "{unknown:?}"
    );
    let out = super::set_paused(&p, &Actor::Person, None, true).unwrap();
    assert_eq!(out.text, "paused: heron, rook, wren\n  heron finishes I-1");
    assert_eq!(
        out.json["finishing"],
        serde_json::json!(["heron finishes I-1"])
    );
    // `ris status` reads the pause from the log; resuming one seat
    // leaves the other paused.
    let paused = |p: &ris::project::Project| -> Vec<(String, bool)> {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .map(|s| (s.seat, s.paused))
            .collect()
    };
    let seats = |heron| {
        [
            ("heron".to_owned(), heron),
            ("rook".to_owned(), true),
            ("wren".to_owned(), true),
        ]
    };
    assert_eq!(paused(&p), seats(true));
    super::set_paused(&p, &Actor::Person, Some("heron"), false).unwrap();
    assert_eq!(paused(&p), seats(false));
}
