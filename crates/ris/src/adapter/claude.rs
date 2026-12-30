//! The adapter for Claude Code: its permissions and sandbox settings in
//! its own syntax, its command line, the rules files it loads, and its
//! stream JSON read back.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ris_core::ids::ItemId;

use itertools::Itertools;
use serde_json::{Value, json};

use super::{Adapter, Inputs, Record, SignIn, Used, json_lines, tool_line};

mod usage;
use crate::config::{ChecksConfig, Role, RunnerConfig};
use crate::drill::ToolUse;
use crate::runner::RunEnd;
pub use usage::run_usage;

/// Claude Code.
pub struct Claude;

/// The tool's program, as it is called where the project gives no other
/// (`[runner] program`).
pub const PROGRAM: &str = "claude";

impl Adapter for Claude {
    fn name(&self) -> &'static str {
        "claude"
    }

    /// `[runner] program`, which is `claude` unless the project gives
    /// another.
    fn program(&self, runner: &RunnerConfig) -> String {
        runner.program.clone()
    }

    /// The command that installs it is the documentation's (the page
    /// "Advanced setup", code.claude.com/docs/en/setup, section "Install
    /// Claude Code", tab "Native Install (Recommended)", under "macOS,
    /// Linux, WSL:", read 2026-12-30): `curl -fsSL
    /// https://claude.ai/install.sh | bash`.
    fn where_not_found(&self) -> &'static str {
        "install it (`curl -fsSL https://claude.ai/install.sh | bash`), or give its path as \
         `program` under [runner] in .osiris/config.toml"
    }

    /// Asked with `auth status`, and only of a program called `claude`:
    /// `[runner] program` may give another in the tool's place (a
    /// wrapper, a stand-in), which is not known to take the command.
    ///
    /// The documentation (the page "CLI reference",
    /// code.claude.com/docs/en/cli-reference, section "CLI commands",
    /// read 2026-12-30) says of `claude auth status`: "Show
    /// authentication status as JSON. Use `--text` for human-readable
    /// output. Exits with code 0 if logged in, 1 if not." and of `claude
    /// auth login`: "Sign in to your Anthropic account."
    fn sign_in(&self, program: &str) -> Option<SignIn> {
        let called = std::path::Path::new(program).file_name()?;
        (called == PROGRAM).then_some(SignIn {
            status: &["auth", "status"],
            signed_out: 1,
            signs_in: &["auth", "login"],
        })
    }

    fn args(&self, inputs: &Inputs) -> Vec<String> {
        let allow = allowlist(inputs.role, inputs.checks, inputs.allow);
        let deny = deny_edits(inputs.protected);
        let protected: Vec<String> = inputs
            .protected
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let settings = sandbox_settings(inputs.write, &protected, inputs.network);
        claude_args(
            inputs.prompt,
            &allow,
            &deny,
            &settings,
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
        render_line(line)
    }

    fn record(&self, line: &str) -> Record {
        record(line)
    }

    fn run_end(&self, text: &str) -> RunEnd {
        run_end(text)
    }

    fn tool_uses(&self, log: &str) -> Vec<ToolUse> {
        tool_uses(log)
    }

    fn run_model(&self, text: &str) -> Option<String> {
        run_model(text)
    }

    fn names_model(&self) -> bool {
        true
    }

    fn reasoning_levels(&self) -> Option<&'static [&'static str]> {
        Some(EFFORT_LEVELS)
    }

    fn run_setup(&self, text: &str) -> Option<super::Setup> {
        run_setup(text)
    }

    fn names_setup(&self) -> bool {
        true
    }

    fn run_usage(&self, text: &str, holding: &BTreeSet<ItemId>) -> Option<Used> {
        run_usage(text, holding)
    }

    /// Apart, as a run's closing report shows: the `modelUsage` of one
    /// seat's run of this repository (read 2026-12-28) gave
    /// `inputTokens` 48 beside `cacheReadInputTokens` 1,490,684 and
    /// `cacheCreationInputTokens` 62,624, and a count that held the
    /// cache reads or writes within it could not be the smaller. The
    /// tool's documentation of these keys was not read.
    fn counts_apart(&self) -> bool {
        true
    }

    fn usage_windows(&self, line: &str) -> Option<Vec<crate::usage_windows::Window>> {
        usage_windows(line)
    }
}

/// What leaves the person's own setup out of a run (D-190), from the
/// tool's help (read 2026-12-11): "--setting-sources: Comma-separated
/// list of setting sources to load (user, project, local)", here without
/// the user's, which hold the person's hooks and the plugins they have
/// enabled; "--strict-mcp-config: Only use MCP servers from --mcp-config,
/// ignoring all other MCP configurations", and none is given; and
/// "--disable-slash-commands: Disable all skills and commands". The
/// login, CLAUDE.md and osiris's own `--settings` are still read, which
/// `--safe-mode` (CLAUDE.md off) and `--bare` (no login) would not keep.
/// The last two leave out a project's own MCP servers and skills too.
///
/// Unknown, without a run of the tool: whether leaving out the user's
/// settings leaves out every plugin the person installed, and whether the
/// person's own CLAUDE.md in their home directory is still read.
const WITHOUT_PERSON_SETUP: &[&str] = &[
    "--setting-sources",
    "project,local",
    "--strict-mcp-config",
    "--disable-slash-commands",
];

/// The levels Claude Code's `--effort` takes, as its help lists them
/// (read 2026-12-11): "Effort level for the current session (low,
/// medium, high, xhigh, max)".
const EFFORT_LEVELS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// Tool permissions every role has: reading, and `ris` itself.
const READ: &[&str] = &["Read", "Grep", "Glob", "Bash(ris *)"];
/// What writing seats add: edits, and git.
const WRITE: &[&str] = &["Edit", "Write", "Bash(git *)"];
/// What an auditor adds: reading history, never writing it.
const AUDIT: &[&str] = &[
    "Bash(git log *)",
    "Bash(git diff *)",
    "Bash(git show *)",
    "Bash(git status)",
];

/// The names of Claude Code's own tools that a role's list allows:
/// every built-in entry that is a tool and not a command. A skill
/// osiris ships cites none of them, since a seat on another agent tool
/// has other tools; a test holds the shipped skills to that.
pub fn tool_names() -> Vec<&'static str> {
    READ.iter()
        .chain(WRITE)
        .copied()
        .filter(|entry| !entry.contains('('))
        .collect()
}

/// The tool permissions for a role: the built-in list, the project's
/// check commands for a writing seat, then the configured additions.
pub fn allowlist(role: Role, checks: &ChecksConfig, extra: &[String]) -> Vec<String> {
    let own: Vec<String> = match role {
        Role::Lead | Role::Builder => READ
            .iter()
            .chain(WRITE)
            .map(|s| (*s).to_owned())
            .chain(
                checks
                    .checks
                    .values()
                    .map(|c| format!("Bash({})", c.command)),
            )
            .collect(),
        Role::Auditor => READ.iter().chain(AUDIT).map(|s| (*s).to_owned()).collect(),
        // Reading and `ris` only: everything it does goes through ris.
        Role::Advisor => READ.iter().map(|s| (*s).to_owned()).collect(),
    };
    let added: Vec<String> = extra
        .iter()
        .filter(|e| !own.contains(e))
        .unique()
        .cloned()
        .collect();
    own.into_iter().chain(added).collect()
}

/// Claude Code's sandbox settings, as JSON: on, with no way out,
/// writing only where the seat works and where `ris` and `git` must,
/// and never to `protected`.
pub fn sandbox_settings(write: &[String], protected: &[String], network: &[String]) -> String {
    json!({
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "filesystem": { "allowWrite": write, "denyWrite": protected },
            "network": { "allowedDomains": network },
        }
    })
    .to_string()
}

/// Where Claude Code reads a user's own skills, under the home
/// directory. Its skills documentation (code.claude.com/docs/en/skills,
/// read 2026-12-15), under "Choose where skills load": "Personal |
/// `~/.claude/skills/<skill-name>/SKILL.md` | All your projects on this
/// machine".
const SKILLS_DIR: &str = ".claude/skills";

/// The rules files Claude Code loads from a directory, by name: what
/// osiris writes (`OSIRIS.md`, and `CLAUDE.local.md` importing it) and
/// what a project may use instead (`AGENTS.md`, `CLAUDE.md`, and
/// `.claude/CLAUDE.md`).
const RULES_FILES: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    ".claude/CLAUDE.md",
    crate::project::LOCAL_IMPORT_FILE,
    crate::project::RULES_FILE,
];

/// Deny rules for Claude Code's own file tools, by absolute path. Deny
/// rules are checked before allow rules.
pub fn deny_edits(protected: &[PathBuf]) -> Vec<String> {
    protected
        .iter()
        .map(|p| format!("Edit(/{})", p.display()))
        .collect()
}

/// Claude Code's command line for an unattended run: print mode,
/// streamed JSON, refused rather than asked outside the allowlist, at
/// the reasoning level `reasoning` (its `--effort`), and with the
/// person's own setup for the tool left out unless `person_setup`.
pub fn claude_args(
    prompt: &str,
    allow: &[String],
    deny: &[String],
    settings: &str,
    model: Option<&str>,
    reasoning: &str,
    person_setup: bool,
) -> Vec<String> {
    let allowed = allow.join(",");
    let denied = deny.join(",");
    let fixed = [
        "-p",
        prompt,
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        "--allowedTools",
        &allowed,
    ];
    let deny_args = (!deny.is_empty()).then_some(["--disallowedTools", &denied]);
    let model_args = model.map(|m| ["--model", m]);
    let setup_args: &[&str] = if person_setup {
        &[]
    } else {
        WITHOUT_PERSON_SETUP
    };
    fixed
        .into_iter()
        .chain(deny_args.into_iter().flatten())
        .chain(["--settings", settings])
        .chain(model_args.into_iter().flatten())
        .chain(["--effort", reasoning])
        .chain(setup_args.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// One line of a run's output as text: Claude Code's stream JSON turned
/// into what was said and which tool was used, anything else shown as
/// it is; `None` for bookkeeping lines with nothing to read.
pub fn render_line(line: &str) -> Option<String> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Some(line.to_owned());
    };
    if let Some(info) = rate_limit_info(&v) {
        return rate_limit(info);
    }
    match v["type"].as_str() {
        Some("assistant") => {
            let parts: Vec<String> = blocks(&v["message"])
                .filter_map(|c| match c["type"].as_str() {
                    Some("text") => c["text"].as_str().map(str::to_owned),
                    Some("tool_use") => Some(tool_line(
                        c["name"].as_str().unwrap_or("tool"),
                        Some(
                            c["input"]["command"]
                                .as_str()
                                .or(c["input"]["file_path"].as_str())
                                .unwrap_or(""),
                        ),
                    )),
                    _ => None,
                })
                .collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        Some("result") => Some(format!(
            "== {} ==",
            v["subtype"].as_str().unwrap_or("result")
        )),
        Some("user" | "system") => None,
        _ => Some(line.to_owned()),
    }
}

/// What one line of Claude Code's stream JSON is: an `assistant`
/// message whose blocks hold text and no `tool_use` is what the agent
/// said, its text blocks joined; a `result` ends the run; anything else
/// is other.
pub fn record(line: &str) -> Record {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Record::Other;
    };
    match v["type"].as_str() {
        Some("result") => Record::End,
        Some("assistant") if !blocks(&v["message"]).any(|c| c["type"] == "tool_use") => {
            let said: Vec<&str> = blocks(&v["message"])
                .filter(|c| c["type"] == "text")
                .filter_map(|c| c["text"].as_str())
                .collect();
            if said.is_empty() {
                Record::Other
            } else {
                Record::Said(said.join("\n"))
            }
        }
        _ => Record::Other,
    }
}

/// A rate-limit line in a few words, `None` while the limit allows the
/// run with nothing to say. Claude Code prints one several times in a
/// run, of type `rate_limit_event`, its `rate_limit_info` holding a
/// `status` (seen in runs: `allowed`, `allowed_warning` and `rejected`),
/// the `rateLimitType` it concerns (seen: `five_hour`) and, with a
/// warning, the `utilization` of that limit as a fraction. Any status
/// but `allowed` is shown, one not seen yet by its own name.
fn rate_limit(info: &Value) -> Option<String> {
    let limit = info["rateLimitType"]
        .as_str()
        .map_or_else(|| "usage".to_owned(), |t| t.replace('_', "-"));
    match info["status"].as_str() {
        Some("allowed") => None,
        Some("allowed_warning") => Some(match info["utilization"].as_f64() {
            Some(used) => format!(
                "! near the usage limit: {}% of the {limit} limit used",
                crate::usage_windows::whole_percent(used)
            ),
            None => format!("! near the usage limit: the {limit} limit"),
        }),
        Some("rejected") => Some(format!("! usage limit reached: the {limit} limit")),
        status => Some(format!(
            "! rate limit {}: the {limit} limit",
            status.unwrap_or("with no status")
        )),
    }
}

/// How a run ended, from its whole output `text`: the last record
/// whose `type` is `result`. A usage limit is an error result whose
/// text says the limit was hit, as Claude Code writes it ("You've hit
/// your 5-hour limit · resets 3:20am (UTC)"); the reset time
/// is the text after "resets", and as a time [`rejected_reset`].
///
/// A run that ended because the tool could not reach its service is an
/// error result whose `api_error` is `connection_failed`, which Claude
/// Code writes after its own retries (lines of type `system`, subtype
/// `api_retry`). Seen in this project's run files to 2026-12-24:
/// `"is_error":true,...,"api_error_status":null,"api_error":
/// "connection_failed","result":"API Error: Can't reach the API server —
/// check your internet or DNS (ENOTFOUND)"`. It is read from that field
/// and not from the words of the result. The same files hold one other
/// `api_error` of an error that is no usage limit, `no_response` ("API
/// Error: No response from API (waited 3m, then 10m on the retry)"),
/// seen once: whether the service could be reached then is not known, so
/// it is read as an error of another kind.
pub fn run_end(text: &str) -> RunEnd {
    let Some(result) = json_lines(text).rev().find(|v| v["type"] == "result") else {
        return RunEnd::NoResult;
    };
    if result["is_error"] != true {
        return RunEnd::Finished;
    }
    if result["api_error"] == "connection_failed" {
        return RunEnd::Unreachable;
    }
    let said = result["result"].as_str().unwrap_or("");
    let lower = said.to_lowercase();
    if lower.contains("usage limit") || (lower.contains("hit your") && lower.contains("limit")) {
        let resets = ["resets ", "Resets "]
            .iter()
            .find_map(|word| said.find(word).map(|at| at + word.len()))
            .map(|from| said[from..].trim().trim_end_matches('.'))
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        RunEnd::UsageLimit {
            resets,
            resets_at: rejected_reset(text),
        }
    } else {
        RunEnd::Error
    }
}

/// When the limit that stopped a run resets, from its whole output
/// `text`, in milliseconds since the Unix epoch: the `resetsAt` of the
/// last `rate_limit_event` whose `status` is `rejected`, which Claude
/// Code gives in seconds since the epoch (seen in runs:
/// `"status":"rejected","resetsAt":1794540000`). `None` where no such
/// line carries one.
pub fn rejected_reset(text: &str) -> Option<u64> {
    json_lines(text).rev().find_map(|v| {
        let info = rate_limit_info(&v).filter(|info| info["status"] == "rejected")?;
        millis(&info["resetsAt"])
    })
}

/// The `rate_limit_info` of a line of Claude Code's stream JSON whose
/// `type` is `rate_limit_event`; `None` for any other line. The one
/// place that event is told apart, for the reset of a limit that stopped
/// a run ([`rejected_reset`]), the account's usage windows
/// ([`usage_windows`]) and the line shown for it ([`render_line`]).
fn rate_limit_info(v: &Value) -> Option<&Value> {
    (v["type"] == "rate_limit_event").then(|| &v["rate_limit_info"])
}

/// A time Claude Code gives in seconds since the Unix epoch, as
/// `resetsAt` is, in milliseconds since the epoch.
fn millis(seconds: &Value) -> Option<u64> {
    seconds.as_u64()?.checked_mul(1000)
}

/// The account's usage windows as one line of a run's output reports
/// them: the `unifiedWindows` of a `rate_limit_event`, an object holding
/// a record for each window under Claude Code's own name for it, with
/// its `utilization` as a fraction and its `resetsAt` (seen in this
/// project's run files to 2026-12-24: `"unifiedWindows":{"five_hour":
/// {"utilization":0.37,"resetsAt":1798143000,"status":"allowed"},
/// "seven_day":{...}}`, with `seven_day_overage_included` beside them on
/// the runs of some models). The windows are given by name, in the
/// order of their names; one with no `utilization` is left out. `None`
/// for a line that is no such event, or whose event holds no window.
pub fn usage_windows(line: &str) -> Option<Vec<crate::usage_windows::Window>> {
    let v = serde_json::from_str::<Value>(line).ok()?;
    let windows: Vec<_> = rate_limit_info(&v)?["unifiedWindows"]
        .as_object()?
        .iter()
        .filter_map(|(name, w)| {
            Some(crate::usage_windows::Window {
                name: name.clone(),
                used: w["utilization"].as_f64()?,
                resets_at: millis(&w["resetsAt"]),
                length_mins: None,
            })
        })
        .sorted_by(|a, b| a.name.cmp(&b.name))
        .collect();
    (!windows.is_empty()).then_some(windows)
}

/// The model a run used, from its output `text`: the `model` of the
/// first line of type `system` and subtype `init`, which Claude Code
/// writes as the first line of a run (seen in this project's run files,
/// beside `claude_code_version` and `session_id`). `None` where no such
/// line gives one.
pub fn run_model(text: &str) -> Option<String> {
    init_line(text)?["model"].as_str().map(str::to_owned)
}

/// The first line of type `system` and subtype `init` in `text`.
fn init_line(text: &str) -> Option<Value> {
    json_lines(text).find(|v| v["type"] == "system" && v["subtype"] == "init")
}

/// The plugins and MCP servers a run loaded, by name, from its `init`
/// line: `plugins` and `mcp_servers`, each a list of objects with a
/// `name` (seen in this project's run files, where a plugin also has a
/// `path` and a `source` and an MCP server a `status`, none of which is
/// read). `None` where there is no such line.
pub fn run_setup(text: &str) -> Option<super::Setup> {
    let init = init_line(text)?;
    let names = |list: &Value| -> Vec<String> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x["name"].as_str().map(str::to_owned))
            .collect()
    };
    Some(super::Setup {
        plugins: names(&init["plugins"]),
        mcp_servers: names(&init["mcp_servers"]),
    })
}

/// Every tool use in a run log, in order. Lines that are not Claude
/// Code's stream JSON are skipped.
pub fn tool_uses(log: &str) -> Vec<ToolUse> {
    tool_uses_in(&json_lines(log).collect::<Vec<_>>())
}

/// Every tool use in a run's output already parsed into `records`
/// ([`json_lines`]), in order.
pub fn tool_uses_in(records: &[Value]) -> Vec<ToolUse> {
    records
        .iter()
        .filter(|v| v["type"] == "assistant")
        .flat_map(|v| blocks(&v["message"]))
        .filter(|c| c["type"] == "tool_use")
        .map(|c| ToolUse {
            name: c["name"].as_str().unwrap_or_default().to_owned(),
            input: c["input"].clone(),
        })
        .collect()
}

/// The blocks of a message of Claude Code's stream JSON, in order: its
/// `content`, a list of objects each with its `type` (`text`,
/// `tool_use`, `tool_result`); none where it holds no list.
fn blocks(message: &Value) -> impl Iterator<Item = &Value> {
    message["content"].as_array().into_iter().flatten()
}

#[cfg(test)]
#[path = "tests/claude.rs"]
mod tests;
