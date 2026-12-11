//! The adapter for the OpenAI agent CLI (program `codex`): its command
//! line for an unattended run and osiris's limits as one of its
//! permissions profiles.
//!
//! # What holds a seat on this tool (D-146)
//!
//! The tool has no list of allowed commands: its rules govern only a
//! command that leaves its sandbox, and a command inside the sandbox
//! runs unasked. So a seat here is held by the sandbox and the rules
//! file, and not to the per-role command list of D-32: `[runner.allow]`
//! is in Claude Code's syntax and does not apply. `HELD_BY` says so
//! wherever `ris up` and `ris status` name such a seat.
//!
//! # What this is built to
//!
//! The tool's own help (codex-cli 0.175.0), its settings schema for that
//! version and its documentation (the pages Non-interactive mode, Config
//! basics, Advanced config, Agent approvals and security, Permissions,
//! and Custom instructions with AGENTS.md), read on 2026-12-09. Nothing
//! here was run against the tool: every test uses a stand-in program.
//!
//! - An unattended run is `codex exec [OPTIONS] [PROMPT]`. `--json`
//!   prints events as JSON lines, `-m` names the model, `--ephemeral`
//!   writes no session files, `--skip-git-repo-check` runs outside a
//!   git repository.
//! - `--ignore-user-config`, in the help's words: "Do not load
//!   $CODEX_HOME/config.toml; auth still uses CODEX_HOME". The person's
//!   login works with their settings left out.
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
//!
//! # What is not established
//!
//! Each needs a run of the tool, and each is marked `Unknown:` where it
//! is handled:
//!
//! - whether `-c` can carry a whole `[permissions]` table;
//! - whether a single file, or a path that does not exist yet, may be an
//!   entry of the `filesystem` table;
//! - whether a seat can commit from a linked worktree under a profile;
//! - what `--ignore-user-config` leaves loading from `CODEX_HOME`
//!   besides the login (the documentation says the global `AGENTS.md`
//!   there is read first);
//! - whether a `.git` pointer file, which a seat's worktree has, marks a
//!   project root;
//! - the exit codes, and how a usage limit is worded;
//! - the shape of the `--json` events, which is documented but was not
//!   among what this was built from.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

use super::{Adapter, Inputs};
use crate::config::RunnerConfig;
use crate::drill::ToolUse;
use crate::runner::RunEnd;

/// The OpenAI agent CLI.
pub struct Codex;

/// The tool's program. `[runner] program` names Claude Code's and is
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
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let limits = profile(
            inputs.role.writes(),
            inputs.write,
            inputs.protected,
            inputs.network,
            home.as_deref(),
        );
        codex_args(
            &with_rules(inputs.prompt),
            &limits,
            !inputs.network.is_empty(),
            inputs.model,
        )
    }

    fn rules_files(&self) -> &'static [&'static str] {
        RULES_FILES
    }

    /// Unknown: the shape of the tool's `--json` events. Each line is
    /// shown as the tool printed it until they are read.
    fn render_line(&self, line: &str) -> Option<String> {
        Some(line.to_owned())
    }

    /// Unknown: the tool's result event, its exit codes and how it words
    /// a usage limit. No run's ending is read, so `ris status` says of
    /// such a seat only that its run ended.
    fn run_end(&self, _text: &str) -> RunEnd {
        RunEnd::NoResult
    }

    /// Unknown, as for `render_line`: no tool use is read from a run.
    fn tool_uses(&self, _log: &str) -> Vec<ToolUse> {
        Vec::new()
    }

    fn held_by(&self) -> &'static [&'static str] {
        HELD_BY
    }

    fn found_before_start(&self) -> bool {
        true
    }
}

/// What holds a seat on this tool, as `ris up` and `ris status` say it.
const HELD_BY: &[&str] = &[
    "held by the tool's sandbox and the rules file, with no list of allowed commands: \
     a command inside the sandbox runs unasked, and [runner.allow] does not apply",
    "the files that set its limits are read-only by a permissions profile, \
     which the tool marks beta",
    "[runner] network limits the commands it runs through the tool's network proxy, \
     which the tool marks experimental, and not the tool's own web search",
];

/// The instruction files the tool loads from a directory, by name: its
/// override file, which takes precedence over `AGENTS.md` where both
/// are, `AGENTS.md`, and osiris's own, which `codex_args` names as a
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

/// A path of `[runner] write` as the tool takes it: a leading `~/`
/// written out under `home`, anything else as it is.
fn absolute(path: &str, home: Option<&Path>) -> String {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest).display().to_string(),
        _ => path.to_owned(),
    }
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
/// the built-in protection of `.git`, and names what git writes itself.
pub fn profile(
    writes: bool,
    write: &[String],
    protected: &[PathBuf],
    network: &[String],
    home: Option<&Path>,
) -> Table {
    let word = |w: &str| Value::String(w.to_owned());
    let mut files = Table::new();
    files.insert(":root".into(), word("read"));
    files.insert(":tmpdir".into(), word("write"));
    if writes {
        let mut own = Table::new();
        own.insert(".".into(), word("write"));
        for dir in TOOL_DIRS {
            own.insert((*dir).to_owned(), word("read"));
        }
        files.insert(":workspace_roots".into(), Value::Table(own));
    }
    for path in write {
        files.insert(absolute(path, home), word("write"));
    }
    for path in protected {
        files.insert(path.display().to_string(), word("read"));
    }

    // On only with a list: on without the proxy is the whole network,
    // and `codex_args` turns the proxy on exactly when hosts are listed.
    let mut net = Table::new();
    net.insert("enabled".into(), Value::Boolean(!network.is_empty()));
    if !network.is_empty() {
        let hosts: Table = network
            .iter()
            .map(|host| (host.clone(), word("allow")))
            .collect();
        net.insert("domains".into(), Value::Table(hosts));
    }

    let mut out = Table::new();
    out.insert("filesystem".into(), Value::Table(files));
    out.insert("network".into(), Value::Table(net));
    out
}

/// The tool's command line for an unattended run under `limits`: JSON
/// events, the person's own settings not loaded, no session files, never
/// asking for approval, and `proxy` turning on the network proxy that
/// enforces the profile's list of hosts.
///
/// The program runs in the seat's directory, which is then its
/// workspace, so no directory is named. Unknown: whether a `.git`
/// pointer file counts as a repository; `--skip-git-repo-check` starts
/// the run either way, and in a project with no git at all.
///
/// Unknown: whether `-c` can carry a whole table. The profile goes as
/// one inline TOML table, since the value of `-c` is parsed as TOML.
pub fn codex_args(prompt: &str, limits: &Table, proxy: bool, model: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = [
        "exec",
        "--json",
        "--ignore-user-config",
        "--ephemeral",
        "--skip-git-repo-check",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    if let Some(m) = model {
        args.push("-m".into());
        args.push(m.to_owned());
    }
    if proxy {
        args.push("--enable".into());
        args.push("network_proxy".into());
    }
    let fallback = Value::Array(vec![Value::String(crate::project::RULES_FILE.to_owned())]);
    for setting in [
        format!("approval_policy={}", Value::String("never".into())),
        format!("default_permissions={}", Value::String(PROFILE.into())),
        format!("permissions.{PROFILE}={}", Value::Table(limits.clone())),
        format!("project_doc_fallback_filenames={fallback}"),
    ] {
        args.push("-c".into());
        args.push(setting);
    }
    args.push(prompt.to_owned());
    args
}

#[cfg(test)]
#[path = "tests/codex.rs"]
mod tests;
