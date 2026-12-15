//! The adapter for Claude Code: its permissions and sandbox settings in
//! its own syntax, its command line, the rules files it loads, and its
//! stream JSON read back.

use std::path::PathBuf;

use ris_core::primitives::{ModelTokens, RunUsage};
use serde_json::{Value, json};

use super::{Adapter, Inputs, Used};
use crate::config::{ChecksConfig, Role, RunnerConfig};
use crate::drill::ToolUse;
use crate::runner::RunEnd;

/// Claude Code.
pub struct Claude;

impl Adapter for Claude {
    fn name(&self) -> &'static str {
        "claude"
    }

    /// `[runner] program`, which is `claude` unless the project names
    /// another.
    fn program(&self, runner: &RunnerConfig) -> String {
        runner.program.clone()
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

    fn run_usage(&self, text: &str) -> Option<Used> {
        run_usage(text)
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

/// The tool permissions for a role: the built-in list, the project's
/// check commands for a writing seat, then the configured additions.
pub fn allowlist(role: Role, checks: &ChecksConfig, extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = READ.iter().map(|s| (*s).to_owned()).collect();
    match role {
        Role::Lead | Role::Builder => {
            out.extend(WRITE.iter().map(|s| (*s).to_owned()));
            out.extend(
                checks
                    .checks
                    .values()
                    .map(|c| format!("Bash({})", c.command)),
            );
        }
        Role::Auditor => out.extend(AUDIT.iter().map(|s| (*s).to_owned())),
        // Reading and `ris` only: everything it does goes through ris.
        Role::Advisor => {}
    }
    for e in extra {
        if !out.contains(e) {
            out.push(e.clone());
        }
    }
    out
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
    let mut args: Vec<String> = [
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
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(allow.join(","));
    if !deny.is_empty() {
        args.push("--disallowedTools".into());
        args.push(deny.join(","));
    }
    args.push("--settings".into());
    args.push(settings.to_owned());
    if let Some(m) = model {
        args.push("--model".into());
        args.push(m.to_owned());
    }
    args.push("--effort".into());
    args.push(reasoning.to_owned());
    if !person_setup {
        args.extend(WITHOUT_PERSON_SETUP.iter().map(|a| (*a).to_owned()));
    }
    args
}

/// One line of a run's output as text: Claude Code's stream JSON turned
/// into what was said and which tool was used, anything else shown as
/// it is; `None` for bookkeeping lines with nothing to read.
pub fn render_line(line: &str) -> Option<String> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Some(line.to_owned());
    };
    match v["type"].as_str() {
        Some("assistant") => {
            let parts: Vec<String> = v["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| match c["type"].as_str() {
                    Some("text") => c["text"].as_str().map(str::to_owned),
                    Some("tool_use") => Some(format!(
                        "→ {} {}",
                        c["name"].as_str().unwrap_or("tool"),
                        c["input"]["command"]
                            .as_str()
                            .or(c["input"]["file_path"].as_str())
                            .unwrap_or("")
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
        Some("rate_limit_event") => rate_limit(&v["rate_limit_info"]),
        _ => Some(line.to_owned()),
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
                "! near the usage limit: {:.0}% of the {limit} limit used",
                used * 100.0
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
/// is the text after "resets".
pub fn run_end(text: &str) -> RunEnd {
    let Some(result) = text.lines().rev().find_map(|line| {
        let v = serde_json::from_str::<Value>(line).ok()?;
        (v["type"] == "result").then_some(v)
    }) else {
        return RunEnd::NoResult;
    };
    if result["is_error"] != true {
        return RunEnd::Finished;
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
        RunEnd::UsageLimit { resets }
    } else {
        RunEnd::Error
    }
}

/// The model a run used, from its output `text`: the `model` of the
/// first line of type `system` and subtype `init`, which Claude Code
/// writes as the first line of a run (seen in this project's run files,
/// beside `claude_code_version` and `session_id`). `None` where no such
/// line names one.
pub fn run_model(text: &str) -> Option<String> {
    init_line(text)?["model"].as_str().map(str::to_owned)
}

/// The first line of type `system` and subtype `init` in `text`.
fn init_line(text: &str) -> Option<Value> {
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| v["type"] == "system" && v["subtype"] == "init")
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
    log.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["type"] == "assistant")
        .flat_map(|v| {
            v["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter(|c| c["type"] == "tool_use")
        .map(|c| ToolUse {
            name: c["name"].as_str().unwrap_or_default().to_owned(),
            input: c["input"].clone(),
        })
        .collect()
}

/// What a run used and how large it was, from its whole output `text`,
/// as this project's run files show Claude Code writing it.
///
/// A line of type `result` closes each stretch of a run, and a run has
/// one or several. Its `modelUsage` (by model: `inputTokens`,
/// `outputTokens`, `cacheReadInputTokens`, `cacheCreationInputTokens`,
/// `costUSD`) runs on from the start of the session, so the last result
/// line holds the run's totals; each result's `num_turns` is its own
/// stretch's, so the turns are summed. A model message is written on
/// several `assistant` lines that carry the same `message.id` and
/// `message.usage`, so a message is counted once, by its id. A run with
/// no result line is partial: its tokens are summed from its messages,
/// whose input and cache tokens add up to a closing total and whose
/// `output_tokens` do not (a message's is not its final count), so its
/// output tokens and spend are not given. `None` for an output with
/// neither a result line nor a message.
pub fn run_usage(text: &str) -> Option<Used> {
    let records: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    let messages = messages(&records);
    let results: Vec<&Value> = records.iter().filter(|v| v["type"] == "result").collect();
    let closing = results
        .last()
        .map(|r| &r["modelUsage"])
        .and_then(Value::as_object)
        .filter(|by_model| !by_model.is_empty());
    let (models, partial, turns) = match closing {
        Some(by_model) => (
            closing_models(by_model),
            false,
            Some(results.iter().filter_map(|r| r["num_turns"].as_u64()).sum()),
        ),
        None if messages.iter().any(|m| m.usage.is_some()) => {
            (message_models(&messages), true, None)
        }
        None => return None,
    };
    let (names, models) = models.into_iter().unzip();
    Some(Used {
        usage: RunUsage {
            partial,
            models,
            turns,
            messages: messages.len() as u64,
            tool_calls: tool_uses(text).len() as u64,
            largest_prompt: messages.iter().filter_map(|m| m.usage).map(prompt).max(),
        },
        models: names,
    })
}

/// One model message of a run: the model that wrote it and its
/// `usage`, from the first line that carries its id; `None` for a
/// message whose line carries no usage.
struct Message<'a> {
    model: Option<&'a str>,
    usage: Option<&'a Value>,
}

/// The run's model messages, each once, in the order first seen: an
/// `assistant` line whose `message.id` an earlier one had is the same
/// message. A line with no id is a message of its own.
fn messages(records: &[Value]) -> Vec<Message<'_>> {
    let mut seen = std::collections::BTreeSet::new();
    records
        .iter()
        .filter(|v| v["type"] == "assistant")
        .map(|v| &v["message"])
        .filter(|m| m["id"].as_str().is_none_or(|id| seen.insert(id)))
        .map(|m| Message {
            model: m["model"].as_str(),
            usage: Some(&m["usage"]).filter(|u| u.is_object()),
        })
        .collect()
}

/// A count in `v` under `key`, zero where it is absent.
fn count(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}

/// A message's prompt: its input, cache read and cache write tokens.
fn prompt(usage: &Value) -> u64 {
    count(usage, "input_tokens")
        + count(usage, "cache_read_input_tokens")
        + count(usage, "cache_creation_input_tokens")
}

/// The tokens by model from a closing result's `modelUsage`, with each
/// model's name and its spend in billionths of a dollar.
fn closing_models(by_model: &serde_json::Map<String, Value>) -> Vec<(Option<String>, ModelTokens)> {
    by_model
        .iter()
        .map(|(name, u)| {
            let tokens = ModelTokens {
                input: count(u, "inputTokens"),
                output: Some(count(u, "outputTokens")),
                cache_read: count(u, "cacheReadInputTokens"),
                cache_write: count(u, "cacheCreationInputTokens"),
                reasoning_output: None,
                spend_nano_usd: u["costUSD"].as_f64().map(|usd| (usd * 1e9).round() as u64),
            };
            (Some(name.clone()), tokens)
        })
        .collect()
}

/// The tokens by model summed from a partial run's messages that carry
/// a usage, models in the order first seen, with no output tokens and
/// no spend.
fn message_models(messages: &[Message]) -> Vec<(Option<String>, ModelTokens)> {
    let mut models: Vec<(Option<String>, ModelTokens)> = Vec::new();
    for (model, usage) in messages.iter().filter_map(|m| Some((m.model, m.usage?))) {
        let name = model.map(str::to_owned);
        let at = match models.iter().position(|(n, _)| *n == name) {
            Some(at) => at,
            None => {
                models.push((name, ModelTokens::default()));
                models.len() - 1
            }
        };
        let t = &mut models[at].1;
        t.input += count(usage, "input_tokens");
        t.cache_read += count(usage, "cache_read_input_tokens");
        t.cache_write += count(usage, "cache_creation_input_tokens");
    }
    models
}

#[cfg(test)]
#[path = "tests/claude.rs"]
mod tests;
