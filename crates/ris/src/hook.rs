//! The hook that holds a seat to its role's commands on an agent tool
//! with no list of allowed commands of its own (D-32, D-146).
//!
//! Such a tool calls a command before each tool call it makes, gives it
//! the call as JSON on standard input and takes its answer. The command
//! is `ris seat hook <limits>`: the seat's limits are on the hook's own
//! command line, which the adapter writes when it starts the seat
//! (`crate::adapter::codex`), so the hook reads no file a seat could
//! write and needs neither the project nor the seat's environment
//! (D-174).
//!
//! What is here has no effect. `respond` decides from the limits and the
//! call whether the call is one the role is allowed, by the same
//! per-role list the first adapter renders for Claude Code
//! (`crate::adapter::claude::allowlist`), so both tools hold a role to
//! the same commands. `answer` is the hook's reply in the tool's terms.
//!
//! # The shapes this is built to
//!
//! The OpenAI agent CLI's documentation (the Hooks page, read on
//! 2026-12-09). A hook that runs before a tool call (`PreToolUse`)
//! receives one JSON object with, among others, `cwd`, `tool_name` and
//! `tool_input`; `tool_name` is `Bash` for a shell command,
//! `apply_patch` for a file edit and `mcp__server__tool` for an MCP
//! tool; `tool_input.command` is the command, or the patch. To refuse,
//! the hook prints `{"hookSpecificOutput": {"hookEventName":
//! "PreToolUse", "permissionDecision": "deny",
//! "permissionDecisionReason": "..."}}`, or exits 2 with the reason on
//! standard error.
//!
//! # A guardrail, not the boundary
//!
//! The documentation says to treat tool hooks as "a useful guardrail,
//! not a complete enforcement boundary": some tool paths can opt out of
//! the hook path, and a hook run that fails is reported and the tool
//! call continues. The sandbox is the boundary. Wherever this code runs
//! and cannot decide (limits or input it cannot read), it refuses; it
//! cannot refuse when it is not run.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::Role;
use crate::shell::{self, Unreadable};

/// What a seat is held to, as the hook is given it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Limits {
    /// The seat's role, for the words of a refusal.
    pub role: Role,
    /// What the seat is allowed, in Claude Code's syntax: its role's
    /// built-in list, the project's check commands for a writing seat,
    /// and what the configuration adds (`RunnerConfig::allowed`: the
    /// project-wide lists, its role's and its own).
    pub allow: Vec<String>,
    /// The files and directories the seat must never edit.
    pub protected: Vec<PathBuf>,
    /// Directory names the seat must never edit inside, wherever they
    /// are: those the tool reads its own settings and hooks from.
    pub closed: Vec<String>,
}

impl Limits {
    /// The limits as one word of a command line: their JSON in
    /// hexadecimal. A hook's command is one string, and whether the tool
    /// gives it to a shell or splits it itself is not documented; a word
    /// of digits and letters is the same word either way.
    pub fn encoded(&self) -> String {
        let text = serde_json::to_string(self).expect("limits serialise");
        text.bytes().map(|b| format!("{b:02x}")).collect()
    }

    /// The limits `encoded` wrote; `None` for anything else.
    pub fn decoded(word: &str) -> Option<Self> {
        if !word.is_ascii() || !word.len().is_multiple_of(2) {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..word.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&word[at..at + 2], 16).ok())
            .collect();
        serde_json::from_slice(&bytes?).ok()
    }
}

/// What the hook says of a tool call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// Refused, with the reason the agent is given.
    Refused(String),
}

/// One entry of a role's list, as far as this hook reads Claude Code's
/// syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    /// `Bash`, or `Bash(*)`: any command.
    AnyCommand,
    /// `Bash(command)`, the command exactly, or `Bash(command *)`, the
    /// command with anything after it (`prefix`). `words` is the command
    /// read as a shell would; `None` for one that is not a plain command
    /// (a check of two commands joined), which is matched as written.
    Command {
        text: String,
        words: Option<Vec<String>>,
        prefix: bool,
    },
    /// A tool by its name alone: `Edit`, `Write`, an MCP tool.
    Tool(String),
    /// An entry the hook cannot read, which allows nothing here: the
    /// tool it names, and the entry as written.
    Unread { tool: String, text: String },
}

/// One entry of the list, read. Claude Code's syntax is a tool's name,
/// alone or with a specifier in brackets. Of the specifiers, the hook
/// reads a command and a command with a trailing ` *` (or the older
/// `:*`); a `*` anywhere else, and a specifier on any other tool, it
/// does not, and such an entry allows nothing (D-173).
fn entry(text: &str) -> Entry {
    let unread = |tool: &str| Entry::Unread {
        tool: tool.to_owned(),
        text: text.to_owned(),
    };
    let Some((tool, rest)) = text.split_once('(') else {
        return match text {
            "Bash" => Entry::AnyCommand,
            name => Entry::Tool(name.to_owned()),
        };
    };
    let (Some(inner), "Bash") = (rest.strip_suffix(')'), tool) else {
        return unread(tool);
    };
    let inner = inner.trim();
    if inner == "*" {
        return Entry::AnyCommand;
    }
    let (body, prefix) = match inner.strip_suffix(" *").or(inner.strip_suffix(":*")) {
        Some(body) => (body.trim(), true),
        None => (inner, false),
    };
    if body.contains('*') {
        return unread(tool);
    }
    match (shell::words(body), prefix) {
        (Ok(words), _) => Entry::Command {
            text: body.to_owned(),
            words: Some(words),
            prefix,
        },
        (Err(_), false) => Entry::Command {
            text: body.to_owned(),
            words: None,
            prefix,
        },
        (Err(_), true) => unread(tool),
    }
}

/// The names a file edit goes by: the tool's own, and Claude Code's,
/// which the list is written in.
const EDIT_TOOLS: &[&str] = &["apply_patch", "Edit", "Write"];

/// The shells a tool may wrap a command in, and the flags that give one
/// a command to run.
const SHELLS: &[&str] = &["bash", "sh", "zsh"];
const SHELL_COMMAND_FLAGS: &[&str] = &["-c", "-lc"];

/// How much of a refused command a refusal quotes back.
const SHOWN: usize = 120;

/// The hook's verdict on one call: `limits` as the hook's command line
/// carries them and `input` as the tool wrote it to standard input.
/// Limits or input that cannot be read refuse the call.
pub fn respond(limits: &str, input: &str) -> Verdict {
    let Some(limits) = Limits::decoded(limits) else {
        return Verdict::Refused(
            "refused by osiris: the hook could not read the seat's limits from its command line"
                .into(),
        );
    };
    match serde_json::from_str::<Value>(input) {
        Ok(call) => decide(&limits, &call),
        Err(_) => Verdict::Refused(
            "refused by osiris: the hook could not read the tool call it was given".into(),
        ),
    }
}

/// Whether `call`, a tool call in the documented shape, is one the
/// limits allow.
pub fn decide(limits: &Limits, call: &Value) -> Verdict {
    let entries: Vec<Entry> = limits.allow.iter().map(|e| entry(e)).collect();
    let Some(tool) = call["tool_name"].as_str() else {
        return refused(limits.role, "the tool call names no tool".into());
    };
    let command = &call["tool_input"]["command"];
    if tool == "Bash" {
        return match command_text(command) {
            Some(text) => command_verdict(limits.role, &entries, &text, true),
            None => refused(limits.role, "the tool call carries no command".into()),
        };
    }
    if EDIT_TOOLS.contains(&tool) {
        let cwd = call["cwd"].as_str().map(Path::new);
        return edit_verdict(limits, &entries, command.as_str(), cwd);
    }
    if tool.starts_with("mcp__") && entries.iter().any(|e| names_tool(e, tool)) {
        return Verdict::Allowed;
    }
    refused(
        limits.role,
        format!(
            "the tool {tool} is not one a {} seat may use",
            limits.role.as_str()
        ),
    )
}

/// A refusal of what the seat's limits do not allow, in the hook's
/// words: what was refused, and how to go on. A run stops on one only
/// where the work cannot be done without what was refused, and then
/// with the reason recorded in ris and nothing held, not only in the
/// run's output.
fn refused(role: Role, what: String) -> Verdict {
    Verdict::Refused(format!("refused by osiris: {what}. {}", go_on(role)))
}

/// How a seat of `role` goes on after a refusal of what its limits do
/// not allow. Only a lead or a builder holds an item, so only they are
/// told to release one: an auditor or an advisor is refused `ris
/// release`.
fn go_on(role: Role) -> String {
    let release = match role {
        Role::Lead | Role::Builder => ", release the item you hold with `ris release I-n`,",
        Role::Auditor | Role::Advisor => "",
    };
    format!(
        "Do not work around it. Go on with an allowed command where one does the work. \
         Where the work cannot be done without what was refused, record that with \
         `ris seat fault \"what is missing, and what needed it\"`{release} and then stop."
    )
}

/// A refusal of a command for its form, in the hook's words: what in
/// the form was refused, and to send it again as plain commands. The
/// command may be one the role is allowed, so the run goes on.
fn refused_for_form(what: String) -> Verdict {
    Verdict::Refused(format!(
        "refused by osiris: {what}. {ONE_COMMAND} This is not a reason to stop: \
         send the commands again that way."
    ))
}

/// The rule a seat held by this hook sends its commands by.
pub const ONE_COMMAND: &str = "Send each command on its own, one plain command a call: \
     no pipe, &&, semicolon, redirection or line break.";

/// A shell command as one string.
///
/// Unknown: the documentation gives `tool_input.command` as the command
/// and its samples show a string. The tool's own events show a command
/// as a list of arguments in places, so a list of strings is read as
/// the words it holds, each quoted so the reader takes it as one word.
fn command_text(command: &Value) -> Option<String> {
    if let Some(text) = command.as_str() {
        return Some(text.to_owned());
    }
    let words: Option<Vec<String>> = command
        .as_array()?
        .iter()
        .map(|w| Some(format!("'{}'", w.as_str()?.replace('\'', "'\\''"))))
        .collect();
    Some(words?.join(" "))
}

/// The verdict on one shell command for a role with `entries`. A
/// command written exactly as a listed one is allowed as it is: a
/// project's check may be two commands joined, which the reader refuses
/// and the list names whole. Anything else must read as one plain
/// command and begin as a listed one does.
///
/// Unknown: whether the tool gives the hook a command as the agent
/// wrote it or wrapped in a shell (`bash -lc '...'`), as its events
/// show it. `unwrap` reads the command inside such a wrapper, once.
fn command_verdict(role: Role, entries: &[Entry], text: &str, unwrap: bool) -> Verdict {
    let text = text.trim();
    if entries.iter().any(|e| permits_text(e, text)) {
        return Verdict::Allowed;
    }
    let words = match shell::words(text) {
        Ok(words) => words,
        Err(Unreadable::Assignment(name)) if crate::drill::IDENTITY.contains(&name.as_str()) => {
            return refused_for_form(format!(
                "{name} may not be set in front of a command, and never to act as another \
                 seat or in another project: your seat and its project are set already, so \
                 run `ris ...` as it is"
            ));
        }
        Err(why) => {
            return refused_for_form(format!(
                "`{}` is not read as one plain command: {why}",
                shown(text)
            ));
        }
    };
    if entries.iter().any(|e| permits_words(e, &words)) {
        return Verdict::Allowed;
    }
    if unwrap && let Some(inner) = wrapped(&words) {
        return command_verdict(role, entries, inner, false);
    }
    refused(
        role,
        format!(
            "`{}` is not a command a {} seat may run, which are: {}{}",
            shown(text),
            role.as_str(),
            listed(entries),
            unread_note(entries, &["Bash"]),
        ),
    )
}

/// Whether `entry` allows the command written exactly as `text`.
fn permits_text(entry: &Entry, text: &str) -> bool {
    match entry {
        Entry::AnyCommand => true,
        Entry::Command {
            text: listed,
            prefix: false,
            ..
        } => listed == text,
        _ => false,
    }
}

/// Whether `entry` allows the plain command of `words`.
fn permits_words(entry: &Entry, words: &[String]) -> bool {
    match entry {
        Entry::AnyCommand => true,
        Entry::Command {
            words: Some(listed),
            prefix,
            ..
        } => {
            if *prefix {
                words.starts_with(listed)
            } else {
                words == listed
            }
        }
        _ => false,
    }
}

/// The command inside a shell wrapper: `words` being a shell, a flag
/// that gives it a command, and the command as one word.
fn wrapped(words: &[String]) -> Option<&str> {
    let [program, flag, inner] = words else {
        return None;
    };
    let name = Path::new(program).file_name()?.to_str()?;
    (SHELLS.contains(&name) && SHELL_COMMAND_FLAGS.contains(&flag.as_str()))
        .then_some(inner.as_str())
}

/// Whether `entry` names the MCP tool `tool`: by its whole name, by its
/// server (`mcp__server`), or by its server and a `*`.
fn names_tool(entry: &Entry, tool: &str) -> bool {
    let Entry::Tool(name) = entry else {
        return false;
    };
    let server = name.strip_suffix("__*").unwrap_or(name);
    name == tool
        || tool
            .strip_prefix(server)
            .is_some_and(|rest| rest.starts_with("__"))
}

/// The commands a role's list `allow` holds, as a refusal lists them:
/// for what a seat is told before its first command.
pub fn commands(allow: &[String]) -> String {
    let entries: Vec<Entry> = allow.iter().map(|e| entry(e)).collect();
    listed(&entries)
}

/// The commands of `entries`, as a refusal lists them.
fn listed(entries: &[Entry]) -> String {
    let commands: Vec<String> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::AnyCommand => Some("any command".to_owned()),
            Entry::Command { text, prefix, .. } => {
                Some(format!("`{text}{}`", if *prefix { " ..." } else { "" }))
            }
            _ => None,
        })
        .collect();
    if commands.is_empty() {
        "none".to_owned()
    } else {
        commands.join(", ")
    }
}

/// What a refusal adds when the allow lists (`[runner.allow]`, or the
/// seat's own) have entries for `tools` the hook cannot read: which they
/// are, and how to write one it can.
fn unread_note(entries: &[Entry], tools: &[&str]) -> String {
    let unread: Vec<String> = entries
        .iter()
        .filter_map(|e| match e {
            Entry::Unread { tool, text } if tools.contains(&tool.as_str()) => {
                Some(format!("`{text}`"))
            }
            _ => None,
        })
        .collect();
    if unread.is_empty() {
        return String::new();
    }
    format!(
        ". The allow lists in .osiris/config.toml ([runner.allow], or the seat's own \
         allow_read and allow_write) have what this hook cannot read, \
         which allows nothing on this agent tool: {}. The person writes a command as \
         `Bash(command)` or `Bash(command *)` and a tool as its name alone",
        unread.join(", ")
    )
}

/// `text` on one line, cut to `SHOWN` characters.
fn shown(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if line.chars().count() > SHOWN {
        let cut: String = line.chars().take(SHOWN - 1).collect();
        format!("{cut}…")
    } else {
        line
    }
}

/// The verdict on a file edit: `patch` as the tool's edit tool takes it
/// and `cwd` the directory its relative paths are under. An edit is a
/// writing role's (the list names `Edit` or `Write`), and never of a
/// file that sets a seat's limits.
///
/// Paths are compared as written, with `.` and `..` worked out and no
/// link followed: a link to a protected file is the sandbox's to stop.
fn edit_verdict(
    limits: &Limits,
    entries: &[Entry],
    patch: Option<&str>,
    cwd: Option<&Path>,
) -> Verdict {
    let role = limits.role.as_str();
    if !entries
        .iter()
        .any(|e| matches!(e, Entry::Tool(name) if name == "Edit" || name == "Write"))
    {
        return refused(
            limits.role,
            format!(
                "a {role} seat does not edit files{}",
                unread_note(entries, &["Edit", "Write"])
            ),
        );
    }
    let files = patch.map(patched).unwrap_or_default();
    if files.is_empty() {
        return refused(
            limits.role,
            "the hook could not read which files this edit changes".into(),
        );
    }
    for file in files {
        let Some(path) = placed(file, cwd) else {
            return refused(
                limits.role,
                format!("the hook could not tell where `{}` is", shown(file)),
            );
        };
        if is_protected(limits, &path) {
            return refused(
                limits.role,
                format!(
                    "`{}` sets a seat's limits, and no seat edits it",
                    shown(file)
                ),
            );
        }
    }
    Verdict::Allowed
}

/// The lines of a patch that name a file, as the tool's edit tool
/// writes them.
const PATCH_FILE_LINES: &[&str] = &[
    "*** Add File: ",
    "*** Update File: ",
    "*** Delete File: ",
    "*** Move to: ",
];

/// Every file `patch` adds, changes, deletes or moves something to.
fn patched(patch: &str) -> Vec<&str> {
    patch
        .lines()
        .filter_map(|line| {
            PATCH_FILE_LINES
                .iter()
                .find_map(|start| line.strip_prefix(start))
        })
        .map(str::trim)
        .filter(|file| !file.is_empty())
        .collect()
}

/// `file` as an absolute path with `.` and `..` worked out: as it is
/// when absolute, under `cwd` otherwise. `None` for a relative path
/// with no directory to put it under.
fn placed(file: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let file = Path::new(file);
    let whole = if file.is_absolute() {
        file.to_path_buf()
    } else {
        cwd?.join(file)
    };
    Some(tidy(&whole))
}

/// `path` with `.` and `..` worked out, reading no file system.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Whether `path` is a protected file, is inside a protected directory,
/// or is inside a directory with a closed name.
fn is_protected(limits: &Limits, path: &Path) -> bool {
    limits.protected.iter().any(|p| path.starts_with(tidy(p)))
        || path.components().any(|part| {
            part.as_os_str()
                .to_str()
                .is_some_and(|name| limits.closed.iter().any(|c| c == name))
        })
}

/// The hook's reply as the tool reads it from standard output: a
/// refusal with its reason, and nothing for a call that is allowed.
pub fn answer(verdict: &Verdict) -> Option<Value> {
    match verdict {
        Verdict::Allowed => None,
        Verdict::Refused(reason) => Some(json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        })),
    }
}

#[cfg(test)]
#[path = "tests/hook.rs"]
mod tests;
