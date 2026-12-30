//! The adapter for the OpenAI agent CLI (program `codex`): its command
//! line for an unattended run and osiris's limits as one of its
//! permissions profiles. How a run's output is read is in `events`.
//!
//! # What holds a seat on this tool (D-146)
//!
//! The tool has no list of allowed commands: its rules govern only a
//! command that leaves its sandbox, and a command inside the sandbox
//! runs unasked. So a seat here is held by the sandbox, which is the
//! boundary, and on top of it by a hook osiris supplies
//! (`crate::hook`): the tool calls `ris seat hook` before each tool
//! call, and the hook refuses a command outside the per-role list of
//! D-32, the same list the first adapter renders, with the project's
//! `[runner.allow]` as far as the hook reads Claude Code's syntax. The
//! hook is a guardrail and fails open: the tool's documentation says a
//! hook run that fails is reported and the tool call continues, and
//! that some tool paths can opt out of the hook path. `HELD_BY` says so
//! wherever `ris up` and `ris status` name such a seat.
//!
//! The hook is defined on the command line, as the profile is: a seat
//! cannot write it there, and the person's own configuration for the
//! tool is left unwritten. The tool skips a hook nobody has reviewed,
//! unless the run has `--dangerously-bypass-hook-trust`, the flag its
//! documentation gives for automation that vets its hooks itself; the
//! run has it. The flag trusts every hook the run loads, so the
//! directory a project's hooks would be read from (`.codex`) is
//! read-only to the seat in the profile.
//!
//! # What this is built to
//!
//! The tool's own help (codex-cli 0.175.0), its settings schema for that
//! version and its documentation (the pages Non-interactive mode, Config
//! basics, Advanced config, Agent approvals and security, Permissions,
//! Hooks, and Custom instructions with AGENTS.md), read on 2026-12-09. Nothing
//! here was run against the tool: every test uses a stand-in program.
//!
//! - An unattended run is `codex exec [OPTIONS] [PROMPT]`. `--json`
//!   prints events as JSON lines, `-m` gives the model, `--ephemeral`
//!   writes no session files, `--skip-git-repo-check` runs outside a
//!   git repository.
//! - `--ignore-user-config`, in the help's words: "Do not load
//!   $CODEX_HOME/config.toml; auth still uses CODEX_HOME". The person's
//!   login works with their settings left out. It is passed only for a
//!   seat whose binding, or `[runner]`, says not to load the person's
//!   setup (D-187); by default their `config.toml` is loaded.
//! - Precedence (the page Config basics, read 2026-12-09), "highest
//!   precedence first": "CLI flags and --config overrides" first, the
//!   user's `config.toml` fourth. So every key the seat's limits rest on
//!   is given on the command line (`LIMIT_KEYS`), and holds over the
//!   person's file. One thing a `-c` cannot undo: "If sandbox_mode
//!   appears in any loaded config file, you pass --sandbox, or the
//!   selected config profile sets sandbox_mode, Codex uses those older
//!   sandbox settings instead of default_permissions" (the page
//!   Permissions). A seat that would load such a file is refused before
//!   it starts (`limits_undone_by`, D-191).
//! - `-c key=value` gives one run a setting: dotted keys for nested
//!   values, the value parsed as TOML and otherwise taken as a string.
//!   The help marks it deprecated in favour of a dedicated flag or a key
//!   in `config.toml`, but no flag carries a permissions profile, a
//!   project's `.codex/config.toml` loads only in a project the person
//!   has trusted, and the user's `config.toml` is the person's and is
//!   not written by osiris. It is the one documented way left.
//! - `approval_policy = "never"`, in the schema's words: "Never ask the
//!   user to approve commands. Failures are immediately returned to the
//!   model, and never escalated to the user for approval."
//! - Two sandbox systems exist and do not combine. The older
//!   (`--sandbox`, `sandbox_workspace_write`, `--add-dir`) has no
//!   read-only path inside a writable one and no list of hosts, and
//!   passing any of it turns profiles off. Profiles (the Permissions
//!   page, marked Beta) have both, so the limits are a profile:
//!   `default_permissions = "NAME"` selects `[permissions.NAME]`. In its
//!   `filesystem` table a path is `"read"`, `"write"` or `"deny"`; a
//!   path is absolute or one of `:root`, `:minimal`, `:workspace_roots`,
//!   `:tmpdir`, `:slash_tmp`; a table under `:workspace_roots` gives
//!   subpaths, `"."` for the base. "More specific entries override
//!   broader entries. When two entries target the same path, deny takes
//!   precedence over write, and write takes precedence over read." A
//!   profile that does not extend the built-in `:workspace` states every
//!   grant itself and takes none of that profile's protections.
//! - In the profile's `network` table, `enabled` (false by default) and
//!   `domains`, each host `"allow"` or `"deny"`. The list is enforced
//!   only by the network proxy, a feature the tool lists as experimental
//!   and off, turned on with `--enable network_proxy`: "Without an
//!   active proxy, profile domain rules do not restrict direct network
//!   access." The proxy filters sandboxed commands, not the tool's own
//!   traffic to its service, its web search tool or MCP servers.
//! - A policy the runtime cannot enforce is refused, not run
//!   unsandboxed.
//! - Instructions: for each directory from the project root down to the
//!   working directory the tool reads `AGENTS.override.md`, else
//!   `AGENTS.md`, else the names in `project_doc_fallback_filenames`;
//!   "Codex includes at most one file per directory", joined up to
//!   `project_doc_max_bytes` (32768 by default).
//! - Hooks are a `hooks.json` file in `CODEX_HOME`, in a trusted
//!   project's `.codex` directory or in the system location, or inline
//!   under `[hooks]` in `config.toml`. Under an event's name
//!   (`PreToolUse`, before a tool call) is a list of groups, each a
//!   `matcher`, a regular expression on the tool's name, and its
//!   `hooks`, each `{ type = "command", command = "...", timeout = N }`
//!   with the timeout in seconds (600 by default). The feature is listed
//!   stable and on, and `--dangerously-bypass-hook-trust` is a flag of
//!   `codex exec`. What a hook is given and answers is in `crate::hook`.
//!
//! # What is not established
//!
//! Each needs a run of the tool, and each is marked `Unknown:` where it
//! is handled:
//!
//! - whether `-c` can carry a whole `[permissions]` table, or a hook;
//! - whether a hook's command is given to a shell, whether it runs
//!   inside the sandbox and with the run's environment, and what an
//!   exit code other than 0 or 2 does;
//! - whether a single file, or a path that does not exist yet, may be an
//!   entry of the `filesystem` table;
//! - whether a seat can commit from a linked worktree under a profile;
//! - what `--ignore-user-config` leaves loading from `CODEX_HOME`
//!   besides the login (the documentation says the global `AGENTS.md`
//!   there is read first);
//! - with the person's `config.toml` loaded, whether a table given on
//!   the command line, such as `hooks`, replaces the person's table of
//!   that name or is joined to it, and whether their `[features]` can
//!   turn the hook off (it is a guardrail; the profile is the boundary);
//! - where `CODEX_HOME` is when it is not set: taken to be `~/.codex`,
//!   where the file is on the machine this was built on;
//! - whether a `.git` pointer file, which a seat's worktree has, marks a
//!   project root.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ris_core::ids::ItemId;

use toml::{Table, Value};

use super::{Adapter, Inputs};
use crate::config::RunnerConfig;
use crate::drill::ToolUse;
use crate::hook::Limits;
use crate::runner::RunEnd;

pub mod app_server;
pub mod events;

/// The OpenAI agent CLI.
pub struct Codex;

/// The tool's program. `[runner] program` gives Claude Code's and is
/// not read here.
const PROGRAM: &str = "codex";

/// The name of the permissions profile a seat runs under.
const PROFILE: &str = "osiris";

impl Adapter for Codex {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn program(&self, _runner: &RunnerConfig) -> String {
        PROGRAM.to_owned()
    }

    /// The seat's limits as a profile, on the command line. The home
    /// directory is read from the environment, to write a `~/` path of
    /// `[runner] write` as the absolute path the tool documents.
    fn args(&self, inputs: &Inputs) -> Vec<String> {
        let home = crate::home::dir();
        let limits = profile(
            inputs.role.writes(),
            inputs.write,
            inputs.protected,
            inputs.network,
            home.as_deref(),
        );
        let held = Limits {
            role: inputs.role,
            allow: super::claude::allowlist(inputs.role, inputs.checks, inputs.allow),
            protected: inputs.protected.to_vec(),
            closed: TOOL_DIRS.iter().map(|d| (*d).to_owned()).collect(),
        };
        codex_args(
            &with_commands(&with_rules(inputs.prompt), &held),
            &limits,
            &hook_command(&held),
            !inputs.network.is_empty(),
            inputs.model,
            inputs.reasoning,
            inputs.person_setup,
        )
    }

    fn rules_files(&self) -> &'static [&'static str] {
        RULES_FILES
    }

    fn skills_dir(&self) -> &'static str {
        SKILLS_DIR
    }

    fn render_line(&self, line: &str) -> Option<String> {
        events::render_line(line)
    }

    fn record(&self, line: &str) -> super::Record {
        events::record(line)
    }

    fn run_end(&self, text: &str) -> RunEnd {
        events::run_end(text)
    }

    fn tool_uses(&self, log: &str) -> Vec<ToolUse> {
        events::tool_uses(log)
    }

    fn run_usage(&self, text: &str, holding: &BTreeSet<ItemId>) -> Option<super::Used> {
        events::run_usage(text, holding)
    }

    /// Its run output carries no share of a usage window, so the tool's
    /// app server is asked (`app_server`).
    fn usage_asker(&self) -> Option<super::UsageAsker> {
        Some(app_server::ask)
    }

    fn held_by(&self) -> &'static [&'static str] {
        HELD_BY
    }

    /// How the tool is installed is not given: its documentation's host
    /// was not reachable when this was written (2026-12-30), so no
    /// command is quoted. Its program is looked for on PATH under one
    /// name (`PROGRAM`), so there is no path to give. No `sign_in`
    /// either: whether the tool has a command that says it is signed in
    /// with no session started is unchecked, for the same reason.
    fn where_not_found(&self) -> &'static str {
        "install it so that `codex` is on PATH, or take the runner line off the seat in \
         .osiris/config.toml"
    }

    /// The tool has no file-reading tool of its own: of the item types
    /// its events carry (by its source, listed in `events`), none reads
    /// a file, so a file is read by a command it runs.
    fn reads_by_shell(&self) -> bool {
        true
    }

    /// The person's `config.toml` in `CODEX_HOME`, or in `~/.codex`
    /// where that is not set, read for what in it would undo the seat's
    /// limits. A file that is not there, or cannot be read, undoes
    /// nothing; one that is not TOML is left for the tool to refuse.
    fn setup_undoes_limits(&self) -> Vec<String> {
        let home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| crate::home::dir().map(|h| h.join(".codex")));
        home.and_then(|h| std::fs::read_to_string(h.join("config.toml")).ok())
            .map(|text| limits_undone_by(&text))
            .unwrap_or_default()
            .into_iter()
            .map(|key| format!("{key} in its config.toml turns the permissions profile off"))
            .collect()
    }
}

/// What in the person's `config.toml` (`text`) would turn off the
/// permissions profile that holds a seat, were the seat to load it: a
/// `sandbox_mode` at its top level, or in the profile its `profile` key
/// selects, by the key's path. Empty where there is none, or the text is
/// not TOML.
pub fn limits_undone_by(text: &str) -> Vec<String> {
    let Ok(config) = toml::from_str::<Table>(text) else {
        return Vec::new();
    };
    let top = config
        .contains_key("sandbox_mode")
        .then(|| "sandbox_mode".to_owned());
    let in_profile = config
        .get("profile")
        .and_then(Value::as_str)
        .filter(|profile| {
            config
                .get("profiles")
                .and_then(|p| p.get(*profile))
                .is_some_and(|p| p.get("sandbox_mode").is_some())
        })
        .map(|profile| format!("profiles.{profile}.sandbox_mode"));
    top.into_iter().chain(in_profile).collect()
}

/// The keys the seat's limits rest on, each given on the command line,
/// where they hold over the person's own `config.toml`.
pub const LIMIT_KEYS: &[&str] = &[
    "approval_policy",
    "default_permissions",
    "permissions.osiris",
    "hooks",
    "project_doc_fallback_filenames",
];

/// What holds a seat on this tool, as `ris up` and `ris status` say it.
const HELD_BY: &[&str] = &[
    "held by the tool's sandbox, and by a hook that refuses a command outside its role's list \
     and fails open: where the hook fails or the tool does not call it, \
     a command inside the sandbox runs unasked",
    "the files that set its limits are read-only by a permissions profile, \
     which the tool marks beta",
    "[runner] network limits the commands it runs through the tool's network proxy, \
     which the tool marks experimental, and not the tool's own web search",
];

/// Where the tool reads a user's own skills, under the home directory:
/// `.agents/skills`. Checked 2026-12-15 against the tool's skills
/// documentation (developers.openai.com/codex/skills, which redirects
/// to learn.chatgpt.com/docs/build-skills), section "Where Codex loads
/// local skills": its USER row gives the HOME variable followed by
/// `.agents/skills`, "Any skills checked into the user's personal
/// folder." The REPO rows give the same folder under the working
/// directory, its parent and the repository root, which an install
/// for the user does not write.
const SKILLS_DIR: &str = ".agents/skills";

/// The instruction files the tool loads from a directory, by name: its
/// override file, which takes precedence over `AGENTS.md` where both
/// are, `AGENTS.md`, and osiris's own, which `codex_args` gives as a
/// fallback.
const RULES_FILES: &[&str] = &[
    "AGENTS.override.md",
    "AGENTS.md",
    crate::project::RULES_FILE,
];

/// What in a seat's own directory the tool reads as settings,
/// instructions or hooks, which a seat must not write: the directories
/// the tool's built-in workspace profile protects, besides `.git`,
/// which `crate::runner::git_protected` covers.
const TOOL_DIRS: &[&str] = &[".codex", ".agents"];

/// The prompt, with where the rules are. The tool loads one
/// instruction file per directory, so a project with its own
/// `AGENTS.md` beside osiris's rules file gets only the first, and a
/// seat's worktree may hold neither. `ris rules` prints the rules
/// whatever the tool loaded.
pub fn with_rules(prompt: &str) -> String {
    format!(
        "{prompt} This agent tool may not have loaded your rules file: run \
         `ris rules` before anything else, and follow what it prints."
    )
}

/// The prompt, with how the hook holds the seat, told before its first
/// command so that it is not first learnt from a refusal: each call is
/// one plain command, and these are the commands its role may run.
pub fn with_commands(prompt: &str, held: &Limits) -> String {
    format!(
        "{prompt} Each command you run is checked by osiris's hook. {} \
         The commands a {} seat may run are: {}.",
        crate::hook::ONE_COMMAND,
        held.role.as_str(),
        crate::hook::commands(&held.allow)
    )
}

/// A path of `[runner] write` as the tool takes it: a leading `~/`
/// written out under `home`, anything else as it is.
fn absolute(path: &str, home: Option<&Path>) -> String {
    crate::home::expanded(path, home).display().to_string()
}

/// A seat's limits as a permissions profile: reading anywhere; writing
/// the temporary directory, each of `write` and, for a seat that
/// `writes`, its own directory; `protected` read-only inside whatever
/// is writable around it; and the network off unless `network` lists
/// hosts, which are then the only ones allowed.
///
/// A path in both `write` and `protected` is read-only: the tool gives
/// write precedence where two entries name one path, so only the
/// read-only entry is written.
///
/// Unknown: whether a single file may be an entry, and one that does
/// not exist yet. `write` holds git's state files by name and
/// `protected` is mostly files, some not yet there. The tool refuses a
/// policy it cannot enforce, so a wrong guess stops the seat starting
/// and does not run it loose.
///
/// Unknown: whether a seat can commit from a linked worktree under a
/// profile. The profile extends no built-in one, so it takes none of
/// the built-in protection of `.git`, and lists what git writes itself.
pub fn profile(
    writes: bool,
    write: &[String],
    protected: &[PathBuf],
    network: &[String],
    home: Option<&Path>,
) -> Table {
    let word = |w: &str| Value::String(w.to_owned());
    let own = writes.then(|| {
        let roots: Table = std::iter::once((".".to_owned(), word("write")))
            .chain(
                TOOL_DIRS
                    .iter()
                    .map(|dir| ((*dir).to_owned(), word("read"))),
            )
            .collect();
        (":workspace_roots".to_owned(), Value::Table(roots))
    });
    // Collected in this order, so that a later entry for a path takes the
    // place of an earlier one: a protected path is read-only even where
    // it is also among those written.
    let files: Table = [
        (":root".to_owned(), word("read")),
        (":tmpdir".to_owned(), word("write")),
    ]
    .into_iter()
    .chain(own)
    .chain(
        write
            .iter()
            .map(|path| (absolute(path, home), word("write"))),
    )
    .chain(
        protected
            .iter()
            .map(|path| (path.display().to_string(), word("read"))),
    )
    .collect();

    // On only with a list: on without the proxy is the whole network,
    // and `codex_args` turns the proxy on exactly when hosts are listed.
    let hosts = (!network.is_empty()).then(|| {
        let hosts: Table = network
            .iter()
            .map(|host| (host.clone(), word("allow")))
            .collect();
        ("domains".to_owned(), Value::Table(hosts))
    });
    let net: Table = std::iter::once(("enabled".to_owned(), Value::Boolean(!network.is_empty())))
        .chain(hosts)
        .collect();

    [
        ("filesystem".to_owned(), Value::Table(files)),
        ("network".to_owned(), Value::Table(net)),
    ]
    .into_iter()
    .collect()
}

/// How long the tool waits for the hook, in seconds, in place of its
/// default of 600: the hook reads its input, decides and answers,
/// reading no file.
const HOOK_TIMEOUT_SECONDS: i64 = 30;

/// The command the tool runs before each tool call: `ris` itself, as a
/// seat runs it, with the seat's limits as one word (`crate::hook`).
///
/// Unknown: whether the command is given to a shell, whether it runs
/// inside the sandbox, and whether it has the run's environment. The
/// command is three plain words, needs no file and reads nothing from
/// its environment but the PATH `ris` is found on, which the runner sets
/// for the run.
pub fn hook_command(held: &Limits) -> String {
    format!("ris seat hook {}", held.encoded())
}

/// The tool's hooks setting: `command` run before every tool call.
///
/// The matcher is a regular expression on the tool's name and takes
/// every name. The documentation lists three kinds of call a hook is
/// run for (a shell command, a file edit, an MCP tool); the hook refuses
/// a tool of any other name, so one the tool adds is refused until the
/// hook is taught it.
///
/// Unknown: what an exit code other than 0 or 2 does. The hook exits 0
/// with its answer on standard output whenever it runs to an answer.
pub fn hooks(command: &str) -> Table {
    let hook: Table = [
        ("type".to_owned(), Value::String("command".into())),
        ("command".to_owned(), Value::String(command.to_owned())),
        ("timeout".to_owned(), Value::Integer(HOOK_TIMEOUT_SECONDS)),
    ]
    .into_iter()
    .collect();
    let group: Table = [
        ("matcher".to_owned(), Value::String(".*".into())),
        ("hooks".to_owned(), Value::Array(vec![Value::Table(hook)])),
    ]
    .into_iter()
    .collect();
    [(
        "PreToolUse".to_owned(),
        Value::Array(vec![Value::Table(group)]),
    )]
    .into_iter()
    .collect()
}

/// The tool's command line for an unattended run under `limits`: JSON
/// events, the person's own settings not loaded, no session files, never
/// asking for approval, `hook` run before each tool call without a
/// review by hand, and `proxy` turning on the network proxy that
/// enforces the profile's list of hosts.
///
/// The program runs in the seat's directory, which is then its
/// workspace, so no directory is given. Unknown: whether a `.git`
/// pointer file counts as a repository; `--skip-git-repo-check` starts
/// the run either way, and in a project with no git at all.
///
/// Unknown: whether `-c` can carry a whole table. The profile and the
/// hooks each go as one inline TOML table, since the value of `-c` is
/// parsed as TOML.
///
/// Unknown: whether hooks run in an unattended run. The feature is
/// listed stable and on, and the flag that loads a hook nobody has
/// reviewed is a flag of `codex exec`, which is why it is taken that
/// they do. Were they not to, the seat is held by the sandbox alone.
///
/// The reasoning level goes as the key `model_reasoning_effort`, in the
/// tool's config schema at tag `rust-v0.175.0` "A non-empty reasoning
/// effort value advertised by the model" (read 2026-12-11). Which
/// levels a model advertises depends on the model, so the level is
/// passed as written.
///
/// The person's own `config.toml` is loaded unless `person_setup` is
/// off; every key the limits rest on (`LIMIT_KEYS`) is given here
/// either way, where it holds over that file.
pub fn codex_args(
    prompt: &str,
    limits: &Table,
    hook: &str,
    proxy: bool,
    model: Option<&str>,
    reasoning: &str,
    person_setup: bool,
) -> Vec<String> {
    let fixed = [
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--dangerously-bypass-hook-trust",
    ]
    .map(str::to_owned);
    let own_config = (!person_setup).then(|| "--ignore-user-config".to_owned());
    let model_args = model.map(|m| ["-m".to_owned(), m.to_owned()]);
    let proxy_args = proxy.then(|| ["--enable".to_owned(), "network_proxy".to_owned()]);
    let fallback = Value::Array(vec![Value::String(crate::project::RULES_FILE.to_owned())]);
    let settings = [
        format!("approval_policy={}", Value::String("never".into())),
        format!(
            "model_reasoning_effort={}",
            Value::String(reasoning.to_owned())
        ),
        format!("default_permissions={}", Value::String(PROFILE.into())),
        format!("permissions.{PROFILE}={}", Value::Table(limits.clone())),
        format!("hooks={}", Value::Table(hooks(hook))),
        format!("project_doc_fallback_filenames={fallback}"),
    ];
    fixed
        .into_iter()
        .chain(own_config)
        .chain(model_args.into_iter().flatten())
        .chain(proxy_args.into_iter().flatten())
        .chain(settings.into_iter().flat_map(|s| ["-c".to_owned(), s]))
        .chain([prompt.to_owned()])
        .collect()
}

#[cfg(test)]
#[path = "tests/codex.rs"]
mod tests;
