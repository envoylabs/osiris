use super::*;
use crate::config::{ChecksConfig, Role};

/// The value after each `-c`, as `key=value`.
fn settings(args: &[String]) -> Vec<&str> {
    args.windows(2)
        .filter(|w| w[0] == "-c")
        .map(|w| w[1].as_str())
        .collect()
}

/// The value of the `-c` setting `key`, parsed as the tool parses it:
/// as TOML.
fn setting(args: &[String], key: &str) -> Value {
    let value = settings(args)
        .into_iter()
        .find_map(|s| s.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} is set: {args:?}"));
    format!("v = {value}").parse::<Table>().unwrap()["v"].clone()
}

fn paths(of: &[&str]) -> Vec<PathBuf> {
    of.iter().map(PathBuf::from).collect()
}

fn strings(of: &[&str]) -> Vec<String> {
    of.iter().map(|s| (*s).to_owned()).collect()
}

/// A writing seat reads anywhere and writes its own directory, the
/// temporary directory and each path it is given; what it must never
/// write is read-only, inside whatever is writable around it.
#[test]
fn a_writing_seat_s_limits_are_a_profile() {
    let limits = profile(
        true,
        &strings(&["/repo/.osiris", "/repo/.git/objects"]),
        &paths(&["/repo/.osiris/config.toml", "/repo-rook/AGENTS.md"]),
        &[],
        None,
    );
    let files = limits["filesystem"].as_table().unwrap();
    assert_eq!(files[":root"].as_str(), Some("read"));
    assert_eq!(files[":tmpdir"].as_str(), Some("write"));
    assert_eq!(files["/repo/.osiris"].as_str(), Some("write"));
    assert_eq!(files["/repo/.git/objects"].as_str(), Some("write"));
    assert_eq!(files["/repo/.osiris/config.toml"].as_str(), Some("read"));
    assert_eq!(files["/repo-rook/AGENTS.md"].as_str(), Some("read"));
    // Its own directory, with the tool's own settings in it read-only.
    let own = files[":workspace_roots"].as_table().unwrap();
    assert_eq!(own["."].as_str(), Some("write"));
    assert_eq!(own[".codex"].as_str(), Some("read"));
    assert_eq!(own[".agents"].as_str(), Some("read"));
    // Nothing is denied reading, and nothing else is granted.
    assert_eq!(files.len(), 7, "{files:?}");
}

/// A seat that never writes the tree gets no write to its directory,
/// which is the main checkout; it still writes the store through `ris`.
#[test]
fn a_seat_that_does_not_write_the_tree_cannot_write_its_directory() {
    let limits = profile(false, &strings(&["/repo/.osiris"]), &[], &[], None);
    let files = limits["filesystem"].as_table().unwrap();
    assert!(!files.contains_key(":workspace_roots"), "{files:?}");
    assert_eq!(files[":root"].as_str(), Some("read"));
    assert_eq!(files["/repo/.osiris"].as_str(), Some("write"));
}

/// A path that is both to be written and never to be written is
/// read-only: the tool would give write precedence were both entries
/// there.
#[test]
fn a_protected_path_that_is_also_writable_is_read_only() {
    let limits = profile(
        true,
        &strings(&["/repo/.git/config"]),
        &paths(&["/repo/.git/config"]),
        &[],
        None,
    );
    assert_eq!(
        limits["filesystem"]["/repo/.git/config"].as_str(),
        Some("read")
    );
}

/// A path under the home directory is written out in full, which the
/// tool documents; with no home known it is left as it is.
#[test]
fn a_home_path_is_written_out() {
    let write = strings(&["~/.cargo", "/opt/cache"]);
    let limits = profile(true, &write, &[], &[], Some(Path::new("/seat-home")));
    let files = limits["filesystem"].as_table().unwrap();
    assert_eq!(files["/seat-home/.cargo"].as_str(), Some("write"));
    assert_eq!(files["/opt/cache"].as_str(), Some("write"));
    assert!(!files.contains_key("~/.cargo"));

    let limits = profile(true, &write, &[], &[], None);
    assert_eq!(limits["filesystem"]["~/.cargo"].as_str(), Some("write"));
}

/// With no hosts the network is off and the proxy is not asked for;
/// with hosts it is on, limited to them, and the proxy that enforces
/// the list is turned on in the same command line. Network on without
/// the proxy would be the whole network.
#[test]
fn the_network_is_on_only_with_a_list_and_the_proxy_that_enforces_it() {
    let off = profile(true, &[], &[], &[], None);
    assert_eq!(off["network"]["enabled"].as_bool(), Some(false));
    assert!(!off["network"].as_table().unwrap().contains_key("domains"));

    let hosts = strings(&["index.crates.io", "*.crates.io"]);
    let on = profile(true, &[], &[], &hosts, None);
    assert_eq!(on["network"]["enabled"].as_bool(), Some(true));
    let domains = on["network"]["domains"].as_table().unwrap();
    assert_eq!(domains["index.crates.io"].as_str(), Some("allow"));
    assert_eq!(domains["*.crates.io"].as_str(), Some("allow"));
    assert_eq!(domains.len(), 2);

    let checks = ChecksConfig::parse("").unwrap();
    for (network, proxied) in [(&[][..], false), (&hosts[..], true)] {
        let args = Codex.args(&Inputs {
            prompt: "do the work",
            role: Role::Builder,
            checks: &checks,
            allow: &[],
            write: &[],
            protected: &[],
            network,
            model: None,
            reasoning: "medium",
            person_setup: true,
        });
        let enabled = setting(&args, "permissions.osiris")["network"]["enabled"].as_bool();
        assert_eq!(enabled, Some(proxied));
        assert_eq!(
            args.windows(2)
                .any(|w| w[0] == "--enable" && w[1] == "network_proxy"),
            proxied,
            "{args:?}"
        );
    }
}

/// The command line: an unattended run that prints JSON events, with
/// the person's settings left out where the seat says, never asks, runs
/// under the profile and ends with the prompt.
#[test]
fn the_command_line_is_an_unattended_run_under_the_profile() {
    let limits = profile(
        true,
        &strings(&["/repo/.osiris"]),
        &paths(&["/repo/.osiris/config.toml"]),
        &strings(&["index.crates.io"]),
        None,
    );
    let args = codex_args(
        "do the work",
        &limits,
        "ris seat hook 7b7d",
        true,
        Some("some-model"),
        "high",
        false,
    );
    assert_eq!(args[0], "exec");
    for flag in [
        "--json",
        "--ignore-user-config",
        "--ephemeral",
        "--skip-git-repo-check",
        // The hook is loaded with no review by hand.
        "--dangerously-bypass-hook-trust",
    ] {
        assert!(args.iter().any(|a| a == flag), "{flag} in {args:?}");
    }
    let model = args.iter().position(|a| a == "-m").unwrap();
    assert_eq!(args[model + 1], "some-model");
    assert_eq!(args.last().unwrap(), "do the work");

    assert_eq!(setting(&args, "approval_policy").as_str(), Some("never"));
    // The reasoning level, as written.
    assert_eq!(
        setting(&args, "model_reasoning_effort").as_str(),
        Some("high")
    );
    assert_eq!(
        setting(&args, "default_permissions").as_str(),
        Some("osiris")
    );
    assert_eq!(
        setting(&args, "project_doc_fallback_filenames"),
        Value::Array(vec![Value::String("OSIRIS.md".into())])
    );
    // The profile arrives whole, as one value the tool parses as TOML,
    // on one line.
    assert_eq!(
        setting(&args, "permissions.osiris"),
        Value::Table(limits.clone())
    );
    assert!(
        settings(&args).iter().all(|s| !s.contains('\n')),
        "{args:?}"
    );
    // The hook is run before every tool call, whatever the tool's name.
    let before = &setting(&args, "hooks")["PreToolUse"];
    assert_eq!(before.as_array().unwrap().len(), 1);
    assert_eq!(before[0]["matcher"].as_str(), Some(".*"));
    let hook = &before[0]["hooks"][0];
    assert_eq!(hook["type"].as_str(), Some("command"));
    assert_eq!(hook["command"].as_str(), Some("ris seat hook 7b7d"));
    assert!(hook["timeout"].as_integer().unwrap() < 600);

    // The older sandbox settings turn profiles off, so none is passed.
    for flag in ["--sandbox", "-s", "--add-dir", "--full-auto"] {
        assert!(!args.iter().any(|a| a == flag), "{flag} in {args:?}");
    }
    assert!(
        settings(&args).iter().all(|s| !s.starts_with("sandbox_")),
        "{args:?}"
    );

    // With no model named, none is asked for.
    let args = codex_args(
        "do the work",
        &limits,
        "ris seat hook 7b7d",
        false,
        None,
        "medium",
        false,
    );
    assert!(!args.iter().any(|a| a == "-m"), "{args:?}");
}

/// The tool's levels depend on the model, so it lists none for a
/// binding to be checked against, and a level is passed as written.
#[test]
fn a_reasoning_level_is_passed_as_written() {
    assert_eq!(Codex.reasoning_levels(), None);
}

/// With the person's setup loaded their `config.toml` is not left out,
/// and every key the seat's limits rest on is still given on the command
/// line, where it holds over that file. The keys are the ones the
/// adapter names, each found here; one left off the command line fails.
#[test]
fn the_limits_are_on_the_command_line_with_the_person_s_config_loaded() {
    let limits = profile(true, &strings(&["/repo/.osiris"]), &[], &[], None);
    let loaded = codex_args(
        "p",
        &limits,
        "ris seat hook 7b7d",
        false,
        None,
        "medium",
        true,
    );
    assert!(
        !loaded.iter().any(|a| a == "--ignore-user-config"),
        "{loaded:?}"
    );
    let given: Vec<String> = settings(&loaded)
        .iter()
        .map(|s| s.split_once('=').unwrap().0.to_owned())
        .collect();
    for key in LIMIT_KEYS {
        assert!(
            given.iter().any(|g| g == key),
            "{key} not given in {given:?}"
        );
    }
    assert_eq!(
        LIMIT_KEYS,
        [
            "approval_policy",
            "default_permissions",
            "permissions.osiris",
            "hooks",
            "project_doc_fallback_filenames",
        ]
    );
    // The same limits either way: only the flag differs.
    let left_out = codex_args(
        "p",
        &limits,
        "ris seat hook 7b7d",
        false,
        None,
        "medium",
        false,
    );
    let without_flag: Vec<&String> = left_out
        .iter()
        .filter(|a| *a != "--ignore-user-config")
        .collect();
    assert_eq!(without_flag, loaded.iter().collect::<Vec<_>>());
}

/// What in the person's `config.toml` would turn the permissions profile
/// off, were a seat to load it: `sandbox_mode` at the top, or in the
/// profile `profile` selects; not in a profile it does not select, and
/// nothing else.
#[test]
fn a_sandbox_mode_in_the_person_s_config_is_found() {
    assert_eq!(
        limits_undone_by("sandbox_mode = \"workspace-write\"\nmodel = \"m\"\n"),
        ["sandbox_mode"]
    );
    assert_eq!(
        limits_undone_by(
            "profile = \"fast\"\n[profiles.fast]\nsandbox_mode = \"danger-full-access\"\n\
             [profiles.slow]\nsandbox_mode = \"read-only\"\n"
        ),
        ["profiles.fast.sandbox_mode"]
    );
    for harmless in [
        "",
        "model = \"m\"\napproval_policy = \"on-request\"\n",
        "[profiles.slow]\nsandbox_mode = \"read-only\"\n",
        "profile = \"fast\"\n[profiles.fast]\nmodel = \"m\"\n",
        "not toml at all [",
    ] {
        assert_eq!(
            limits_undone_by(harmless),
            Vec::<String>::new(),
            "{harmless}"
        );
    }
}

/// The hook's command is `ris` as a seat runs it, with the seat's
/// limits as one word that needs no quoting, and the limits are the
/// role's list as the first adapter renders it.
#[test]
fn the_hook_s_command_carries_the_role_s_list() {
    let checks = ChecksConfig::parse("[checks.test]\ncommand = \"cargo test\"\n").unwrap();
    let protected = paths(&["/repo/.osiris/config.toml"]);
    let args = Codex.args(&Inputs {
        prompt: "do the work",
        role: Role::Builder,
        checks: &checks,
        allow: &strings(&["Bash(make *)"]),
        write: &[],
        protected: &protected,
        network: &[],
        model: None,
        reasoning: "medium",
        person_setup: true,
    });
    let command = setting(&args, "hooks")["PreToolUse"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .to_owned();
    let words: Vec<&str> = command.split(' ').collect();
    assert_eq!(words[..3], ["ris", "seat", "hook"]);
    assert_eq!(words.len(), 4, "{command}");
    let held = Limits::decoded(words[3]).expect("the limits are read back");
    assert_eq!(held.role, Role::Builder);
    assert_eq!(
        held.allow,
        super::super::claude::allowlist(Role::Builder, &checks, &strings(&["Bash(make *)"]))
    );
    assert_eq!(held.protected, protected);
    assert_eq!(held.closed, [".codex", ".agents"]);
}

/// A path with a quote or a backslash in it is still one TOML key, read
/// back as the same path.
#[test]
fn a_path_with_a_quote_in_it_survives_the_command_line() {
    let odd = "/repo/it's a \"dir\"\\x";
    let limits = profile(true, &strings(&[odd]), &[], &[], None);
    let args = codex_args(
        "p",
        &limits,
        "ris seat hook 7b7d",
        false,
        None,
        "medium",
        true,
    );
    assert_eq!(
        setting(&args, "permissions.osiris")["filesystem"][odd].as_str(),
        Some("write")
    );
}

/// Before its first command, a seat held by the hook is told the rule
/// the hook holds its form to and the commands its role may run, so
/// that it does not first learn them from a refusal.
#[test]
fn the_prompt_names_the_one_command_rule_and_the_role_s_commands() {
    let checks = ChecksConfig::parse("[checks.test]\ncommand = \"cargo test\"\n").unwrap();
    let args = Codex.args(&Inputs {
        prompt: "do the work",
        role: Role::Builder,
        checks: &checks,
        allow: &strings(&["Bash(make *)"]),
        write: &[],
        protected: &[],
        network: &[],
        model: None,
        reasoning: "medium",
        person_setup: true,
    });
    let prompt = args
        .iter()
        .find(|a| a.starts_with("do the work"))
        .expect("the prompt is passed");
    assert!(prompt.contains("`ris rules`"), "{prompt}");
    assert!(prompt.contains("one plain command a call"), "{prompt}");
    assert!(
        prompt.contains("no pipe, &&, semicolon, redirection or line break"),
        "{prompt}"
    );
    assert!(prompt.contains("a builder seat may run"), "{prompt}");
    for command in ["`ris ...`", "`git ...`", "`cargo test`", "`make ...`"] {
        assert!(prompt.contains(command), "{command}: {prompt}");
    }
}

/// The prompt says where the rules are, since the tool may have loaded
/// no rules file, and keeps what the runner wrote.
#[test]
fn the_prompt_names_the_command_that_prints_the_rules() {
    let said = with_rules("You are the builder seat rook.");
    assert!(said.starts_with("You are the builder seat rook."), "{said}");
    assert!(said.contains("`ris rules`"), "{said}");
}

/// The tool's program is its own, whatever `[runner] program` names,
/// and `ris up` looks for it before starting anything.
#[test]
fn the_program_is_the_tool_s_own() {
    let runner = RunnerConfig {
        program: "another-program".into(),
        ..RunnerConfig::default()
    };
    assert_eq!(Codex.program(&runner), "codex");
    assert!(Codex.found_before_start());
}

/// What holds such a seat is said: the sandbox, a hook that fails open,
/// the beta feature the read-only paths rest on and the experimental
/// one the list of hosts rests on.
#[test]
fn what_holds_a_seat_is_said() {
    let held = Codex.held_by().join("\n");
    assert!(held.contains("held by the tool's sandbox"), "{held}");
    assert!(held.contains("a hook that refuses a command outside its role's list"));
    assert!(held.contains("fails open"), "{held}");
    assert!(held.contains("beta"), "{held}");
    assert!(held.contains("experimental"), "{held}");
}

/// A file the tool would load in place of the project's rules is among
/// the rules files, so a seat can neither write nor create it.
#[test]
fn the_override_file_is_a_rules_file() {
    for f in ["AGENTS.override.md", "AGENTS.md", "OSIRIS.md"] {
        assert!(Codex.rules_files().contains(&f), "{f}");
    }
}

/// The adapter reads a run with the reader of the tool's events
/// (`events`, whose own tests read whole runs).
#[test]
fn a_run_is_read_as_the_tools_events() {
    let line = r#"{"type":"anything"}"#;
    assert_eq!(Codex.render_line(line).as_deref(), Some(line));
    assert_eq!(Codex.run_end(line), RunEnd::NoResult);
    assert!(Codex.tool_uses(line).is_empty());
    let ran = r#"{"type":"item.started","item":{"id":"1","type":"command_execution","command":"bash -lc 'ris inbox'"}}"#;
    assert_eq!(Codex.render_line(ran).as_deref(), Some("→ Bash ris inbox"));
    assert_eq!(Codex.tool_uses(ran)[0].command(), Some("ris inbox"));
    assert_eq!(
        Codex.run_end(r#"{"type":"turn.completed"}"#),
        RunEnd::Finished
    );
}

/// The tool's events name no model, so the adapter reads none from a
/// run and says its runs do not record one: a seat on it with no model
/// in its binding runs on a model recorded nowhere.
#[test]
fn a_run_names_no_model() {
    assert!(!Codex.names_model());
    for run in [
        include_str!("../../../tests/fixtures/codex/finished.jsonl"),
        include_str!("../../../tests/fixtures/codex/limit.jsonl"),
    ] {
        assert_eq!(Codex.run_model(run), None);
    }
}
