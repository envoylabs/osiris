//! Reading a run of the OpenAI agent CLI: the events `codex exec
//! --json` prints, one JSON object a line, read as `ris logs`, `ris
//! status` and the cold-start drill read a run of Claude Code.
//!
//! # What this is built to
//!
//! The tool's public source at tag `rust-v0.175.0`, the version the
//! adapter is built to (the files `codex-rs/exec/src/exec_events.rs`,
//! `codex-rs/exec/src/lib.rs` and `codex-rs/protocol/src/error.rs`),
//! read on 2026-12-11, and its documentation page Non-interactive mode,
//! read on 2026-12-09. Nothing here was run against the tool: the tests
//! read lines of this shape kept as fixtures.
//!
//! - Each line is one object with a string `type`: `thread.started`
//!   (`thread_id`), `turn.started`, `turn.completed` (`usage`, token
//!   counts), `turn.failed` (`error`, an object with `message`), `error`
//!   (`message`; in the source's words "an unrecoverable error emitted
//!   directly by the event stream"), and `item.started`, `item.updated`
//!   and `item.completed`, each with an `item`.
//! - An item has `id` and `type`, with its type's keys beside them:
//!   `agent_message` (`text`, the agent's reply); `reasoning` (`text`);
//!   `command_execution` (`command`, the command line, and
//!   `aggregated_output`, `exit_code` and `status`: `in_progress`,
//!   `completed`, `failed` or `declined`); `file_change` (`changes`, each
//!   a `path` and a `kind` of `add`, `delete` or `update`, and `status`;
//!   in the source's words "emitted only as a completed event once the
//!   patch succeeds or fails"); `mcp_tool_call` (`server`, `tool`,
//!   `arguments`, `status` and more; a failed one's `error.message` is
//!   read where present); `web_search` (`query` and more, its query
//!   given only as it completes, so a search is shown once then, with
//!   how it ended where it carries a `status` other than `completed`);
//!   `todo_list`; `collab_tool_call`; and `error` (`message`; "a
//!   non-fatal error surfaced as an item").
//! - The documentation's sample of a command in progress carries
//!   neither `exit_code` nor `aggregated_output`, and its usage no
//!   `cache_write_input_tokens`: every key but `type` is read as one that
//!   may be absent, and a line of a type not read here is shown as the
//!   tool printed it.
//! - The program exits with status 1 when its turn failed or an error
//!   that is not retried was reported, and otherwise normally: a
//!   finished run ends in `turn.completed`, a failed one in `turn.failed`
//!   or `error`.
//! - No line gives the model the run used: `thread.started` carries only
//!   `thread_id`, in the source and in a run of codex-cli 0.175.0 in this
//!   project. So the adapter reads no model (`Adapter::run_model`), and a
//!   seat's model is known only where its binding gives one.
//! - A usage limit's message begins, in every form, "You’ve hit your
//!   usage limit" (with a typographic apostrophe), and ends "Try again at
//!   TIME." or "or try again at TIME." when the tool knows when the limit
//!   resets, and "try again later." when it does not.
//!
//! # What is not established
//!
//! Each needs a run of the tool, and each is marked `Unknown:` where it
//! is handled: whether a usage limit arrives in `turn.failed` or in
//! `error`; how TIME is written; whether anything but these lines
//! reaches the output; whether one run of a seat is one turn; how
//! the command line of a command is quoted; and what a turn's token
//! counts include of one another (`run_usage`).

use std::collections::BTreeSet;

use ris_core::ids::ItemId;
use ris_core::primitives::{ModelTokens, RunUsage, Share, ShareTo};
use serde_json::{Value, json};

use crate::adapter::{ItemCall, Record, item_calls, json_lines, once_by_id, tool_line};

use crate::drill::{COMMAND_TOOL, EDIT_TOOL, ToolUse, WEB_SEARCH_TOOL};
use crate::runner::RunEnd;

/// One line of a run's output as text: what the agent said, each
/// command it ran and file it changed, and how its turn ended; anything
/// not read here shown as the tool printed it. `None` for a line with
/// nothing to read: the thread and turn starting, the agent's
/// reasoning, its to-do list, and an item's updates.
pub fn render_line(line: &str) -> Option<String> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Some(line.to_owned());
    };
    let shown = match v["type"].as_str() {
        Some("thread.started" | "turn.started" | "item.updated") => Shown::Hidden,
        Some("turn.completed") => Shown::Text("== turn completed ==".to_owned()),
        Some("turn.failed") => Shown::Text(format!(
            "== turn failed: {} ==",
            v["error"]["message"].as_str().unwrap_or("no message")
        )),
        Some("error") => Shown::Text(format!(
            "== error: {} ==",
            v["message"].as_str().unwrap_or("no message")
        )),
        Some("item.started") => render_item(&v["item"], false),
        Some("item.completed") => render_item(&v["item"], true),
        _ => Shown::AsPrinted,
    };
    match shown {
        Shown::Text(text) => Some(text),
        Shown::Hidden => None,
        Shown::AsPrinted => Some(line.to_owned()),
    }
}

/// What one line of the tool's events is: a completed `agent_message`
/// item is what the agent said, its `text`; the end of a turn, completed
/// or failed, ends the run; anything else is other.
pub fn record(line: &str) -> Record {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Record::Other;
    };
    match v["type"].as_str() {
        Some("turn.completed" | "turn.failed") => Record::End,
        Some("item.completed") if v["item"]["type"] == "agent_message" => v["item"]["text"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .map_or(Record::Other, |t| Record::Said(t.to_owned())),
        _ => Record::Other,
    }
}

/// What a line shows.
enum Shown {
    Text(String),
    Hidden,
    AsPrinted,
}

/// An item's line, as it starts or (`completed`) as it completes. Each
/// item is shown once: a command or an MCP call as it starts, so a
/// seat's last activity is what it is running, and again as it
/// completes only when it did not complete normally, with how it ended;
/// anything else as it completes.
fn render_item(item: &Value, completed: bool) -> Shown {
    match (item["type"].as_str(), completed) {
        (Some("reasoning" | "todo_list"), _) => Shown::Hidden,
        (Some("command_execution"), false) => {
            Shown::Text(tool_line(COMMAND_TOOL, Some(&command(item))))
        }
        (Some("command_execution"), true) => match item["status"].as_str() {
            Some("completed") => Shown::Hidden,
            status => Shown::Text(tool_line(
                COMMAND_TOOL,
                Some(&format!(
                    "{}{}",
                    command(item),
                    outcome(status, item["exit_code"].as_i64())
                )),
            )),
        },
        (Some("agent_message" | "file_change" | "error"), false) => Shown::Hidden,
        (Some("agent_message"), true) => item["text"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .map_or(Shown::Hidden, |t| Shown::Text(t.to_owned())),
        (Some("file_change"), true) => changes(item),
        (Some("error"), true) => Shown::Text(format!(
            "error: {}",
            item["message"].as_str().unwrap_or("no message")
        )),
        (Some("mcp_tool_call"), false) => Shown::Text(mcp_call(item)),
        (Some("mcp_tool_call"), true) => match item["status"].as_str() {
            Some("failed") => Shown::Text(format!(
                "{} (failed: {})",
                mcp_call(item),
                item["error"]["message"].as_str().unwrap_or("no message")
            )),
            _ => Shown::Hidden,
        },
        // A web search is shown once, as it completes, not as it starts:
        // in the source read its query is known only on completion, so a
        // line as it starts would give no search. Unknown: whether the
        // tool gives a search a `status`; the source read gives it none.
        // Where one is given and is not `completed`, the line says how
        // the search ended, as a failed MCP call's does.
        (Some("web_search"), false) => Shown::Hidden,
        (Some("web_search"), true) => Shown::Text(tool_line(
            WEB_SEARCH_TOOL,
            Some(&format!(
                "{}{}",
                item["query"].as_str().unwrap_or(""),
                match item["status"].as_str() {
                    None | Some("completed") => String::new(),
                    status => outcome(status, None),
                }
            )),
        )),
        _ => Shown::AsPrinted,
    }
}

/// The most characters of an MCP call's arguments shown on its line.
const ARGUMENTS_SHOWN: usize = 80;

/// An MCP call's line, under the name the drill gives it:
/// `→ mcp__SERVER__TOOL {"q":"x"}`, its arguments as compact JSON, cut
/// short with `…` past `ARGUMENTS_SHOWN` characters and left off when
/// there are none.
fn mcp_call(item: &Value) -> String {
    let arguments = &item["arguments"];
    let shown = (!arguments.is_null()).then(|| {
        let text = arguments.to_string();
        if text.chars().count() <= ARGUMENTS_SHOWN {
            text
        } else {
            let cut: String = text.chars().take(ARGUMENTS_SHOWN - 1).collect();
            format!("{cut}…")
        }
    });
    tool_line(&mcp_name(item), shown.as_deref())
}

/// An MCP call's tool as the drill calls it: `mcp__SERVER__TOOL`.
fn mcp_name(item: &Value) -> String {
    format!(
        "mcp__{}__{}",
        item["server"].as_str().unwrap_or(""),
        item["tool"].as_str().unwrap_or("")
    )
}

/// How a command that did not complete normally ended, as words after
/// it: ` (failed, exit 101)`, ` (declined)`, ` (exit 2)`; empty when
/// neither is known.
fn outcome(status: Option<&str>, exit: Option<i64>) -> String {
    let words: Vec<String> = status
        .map(str::to_owned)
        .into_iter()
        .chain(exit.map(|code| format!("exit {code}")))
        .collect();
    if words.is_empty() {
        String::new()
    } else {
        format!(" ({})", words.join(", "))
    }
}

/// A file change's lines, one per file: `→ Edit src/lib.rs (update)`,
/// with `failed` beside the kind when the patch failed. A change with
/// no files is shown as printed.
fn changes(item: &Value) -> Shown {
    let failed = item["status"] == "failed";
    let lines: Vec<String> = item["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let path = c["path"].as_str()?;
            let kind = c["kind"].as_str().unwrap_or("change");
            let how = if failed {
                format!("{path} ({kind}, failed)")
            } else {
                format!("{path} ({kind})")
            };
            Some(tool_line(EDIT_TOOL, Some(&how)))
        })
        .collect();
    if lines.is_empty() {
        Shown::AsPrinted
    } else {
        Shown::Text(lines.join("\n"))
    }
}

/// A command item's command as the agent asked for it (`script`).
fn command(item: &Value) -> String {
    script(item["command"].as_str().unwrap_or(""))
}

/// The script a command line runs. The tool gives a command as the
/// shell it runs and the script, the documentation's sample being `bash
/// -lc ls`: where the line is one of the shells the shell module knows,
/// by name or by path, with a flag that gives it a command and one word
/// after it, that word, read as a POSIX shell reads it
/// (`shell::unwrapped`). Any other command line is kept whole.
///
/// Unknown: how the tool quotes a script with spaces or quotes in it;
/// the documentation's sample has none. A word in single quotes, in
/// double quotes or with backslashes is read as a shell reads it, so a
/// line quoted by any of those rules gives its script.
pub fn script(line: &str) -> String {
    crate::shell::unwrapped(line).unwrap_or_else(|| line.to_owned())
}

/// How a run ended, from its whole output `text`: the last line that
/// ends a turn or the run (`turn.completed`, `turn.failed` or `error`).
/// A run that ended in a failure stopped on a usage limit when any
/// failure of its last turn says so ("You’ve hit your usage limit");
/// the reset time is the text after "try again at", in the tool's
/// words.
///
/// Unknown: whether a usage limit arrives in `turn.failed` or in
/// `error`, so both are read; how TIME is written, so it is kept as the
/// tool wrote it; and whether one run is one turn, so the run's ending
/// is its last turn's. And what the tool prints when it cannot reach its
/// service: no such run has been seen, and the documentation read for
/// this module gives no sample of one, so such a run is read as an error
/// of another kind (`RunEnd::Error`) and never as `RunEnd::Unreachable`,
/// until its words are seen and recorded here.
pub fn run_end(text: &str) -> RunEnd {
    let records: Vec<Value> = json_lines(text).collect();
    let Some(last) = records.iter().rev().find(|v| ends(v)) else {
        return RunEnd::NoResult;
    };
    if failure(last).is_none() {
        return RunEnd::Finished;
    }
    // The failures of the last turn: from the end back to where it began
    // or a turn before it completed.
    let failures: Vec<&str> = records
        .iter()
        .rev()
        .take_while(|v| !matches!(v["type"].as_str(), Some("turn.started" | "turn.completed")))
        .filter_map(failure)
        .collect();
    match failures.iter().find(|said| names_a_limit(said)) {
        Some(said) => {
            let resets = resets(said);
            RunEnd::UsageLimit {
                resets_at: resets.as_deref().and_then(reset_time),
                resets,
            }
        }
        None => RunEnd::Error,
    }
}

/// Whether a line ends a turn or the run.
fn ends(v: &Value) -> bool {
    matches!(
        v["type"].as_str(),
        Some("turn.completed" | "turn.failed" | "error")
    )
}

/// A failure's text, for a line that reports one: a failed turn or an
/// error; an empty text for one that carries none. `None` for any other
/// line.
fn failure(v: &Value) -> Option<&str> {
    match v["type"].as_str() {
        Some("turn.failed") => Some(v["error"]["message"].as_str().unwrap_or("")),
        Some("error") => Some(v["message"].as_str().unwrap_or("")),
        _ => None,
    }
}

/// Whether a failure's text says a usage limit was hit. Matched without
/// the apostrophe the tool writes as a typographic one.
fn names_a_limit(said: &str) -> bool {
    said.to_lowercase().contains("usage limit")
}

/// When a usage limit resets, in the tool's words: the text after "try
/// again at", with its full stop taken off. `None` when the tool did
/// not say ("try again later").
fn resets(said: &str) -> Option<String> {
    ["try again at ", "Try again at "]
        .iter()
        .find_map(|words| said.find(words).map(|at| at + words.len()))
        .map(|from| said[from..].trim().trim_end_matches('.').trim())
        .filter(|r| !r.is_empty())
        .map(str::to_owned)
}

/// A reset in the tool's words (`resets`) as a time, in milliseconds
/// since the Unix epoch, where the words name one instant: a date, a
/// clock time and a zone, as "Dec 12th, 2026 9:00 AM UTC", the day with
/// or without its ordinal ending, the zone `UTC` or `GMT`, bare or in
/// brackets, or an offset such as `+01:00`. A clock time with no date,
/// or a date and time with no zone, means no instant and gives `None`,
/// as do words in any other form (D-341).
///
/// Unknown: how TIME is written (see the module's notes). The forms
/// read here are the date and clock time of the forms on record with a
/// zone after them; whether the tool ever writes a zone is not
/// established.
pub fn reset_time(resets: &str) -> Option<u64> {
    let (when, zone) = resets.trim().rsplit_once(' ')?;
    let offset = zone_offset(zone)?;
    let format = time::macros::format_description!(
        "[month repr:short case_sensitive:false] [day padding:none], [year] \
         [hour repr:12 padding:none]:[minute] [period case_sensitive:false]"
    );
    let at = time::PrimitiveDateTime::parse(&without_ordinal(when), &format)
        .ok()?
        .assume_offset(offset);
    u64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

/// The zone at the end of a reset's words as an offset from UTC: `UTC`
/// or `GMT`, bare or in brackets, or `+HH:MM` and `-HH:MM`.
fn zone_offset(zone: &str) -> Option<time::UtcOffset> {
    let bare = zone.trim_start_matches('(').trim_end_matches(')');
    if bare.eq_ignore_ascii_case("utc") || bare.eq_ignore_ascii_case("gmt") {
        return Some(time::UtcOffset::UTC);
    }
    let format = time::macros::format_description!("[offset_hour sign:mandatory]:[offset_minute]");
    time::UtcOffset::parse(bare, &format).ok()
}

/// A date's words with the ordinal ending of its day taken off ("Dec
/// 12th, 2026" to "Dec 12, 2026"): the letters that follow the digits of
/// the word before the first comma.
fn without_ordinal(when: &str) -> String {
    match when.split_once(',') {
        Some((date, rest)) => format!(
            "{},{rest}",
            date.trim_end_matches(|c: char| c.is_ascii_alphabetic())
        ),
        None => when.to_owned(),
    }
}

/// Every tool use in a run's output, in order, in the drill's terms:
/// a command as `Bash` with the script it ran (`script`), each changed
/// file as `Edit` with its `file_path`, a call to an MCP tool as
/// `mcp__SERVER__TOOL` with its arguments, and a web search as
/// `WebSearch` with its query. An item is counted once, where it is
/// first seen: a command starts and completes under one `id`. Lines that
/// are not the tool's events are skipped.
pub fn tool_uses(log: &str) -> Vec<ToolUse> {
    tool_uses_in(&json_lines(log).collect::<Vec<_>>())
}

/// [`tool_uses`] of a run's output already parsed into `records`
/// ([`json_lines`]).
pub fn tool_uses_in(records: &[Value]) -> Vec<ToolUse> {
    each_item_once(records).flat_map(item_uses).collect()
}

/// The items of a run's `item.started` and `item.completed` events, in
/// order, each once by its `id`, the first event that carries it; an
/// item with no id is one of its own.
fn each_item_once(records: &[Value]) -> impl Iterator<Item = &Value> {
    once_by_own_id(items_of(records))
}

/// The items of a run's `item.started` and `item.completed` events, in
/// order, as many times as they are seen.
fn items_of(records: &[Value]) -> impl Iterator<Item = &Value> {
    records
        .iter()
        .filter(|v| matches!(v["type"].as_str(), Some("item.started" | "item.completed")))
        .map(|v| &v["item"])
}

/// `items` each once by its `id` ([`once_by_id`]).
fn once_by_own_id<'a>(items: impl Iterator<Item = &'a Value>) -> impl Iterator<Item = &'a Value> {
    once_by_id(items, |item| item["id"].as_str())
}

/// The tool uses one item stands for; none for what is not a tool's
/// use (a message, reasoning, a to-do list, an error).
fn item_uses(item: &Value) -> Vec<ToolUse> {
    let used = |name: String, input: Value| ToolUse { name, input };
    match item["type"].as_str() {
        Some("command_execution") => {
            vec![used(
                COMMAND_TOOL.into(),
                json!({ "command": command(item) }),
            )]
        }
        Some("file_change") => item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["path"].as_str())
            .map(|path| used(EDIT_TOOL.into(), json!({ "file_path": path })))
            .collect(),
        Some("mcp_tool_call") => vec![used(mcp_name(item), item["arguments"].clone())],
        Some("web_search") => vec![used(
            WEB_SEARCH_TOOL.into(),
            json!({ "query": item["query"].clone() }),
        )],
        _ => Vec::new(),
    }
}

/// What a run used and how large it was, from its whole output `text`:
/// the `usage` of each `turn.completed`, summed, since the source
/// describes it as the use "during a turn". The tool gives no model and
/// reports no spend, no count of the model's turns, and no message's
/// use, so the one entry of tokens has no model's name, and the turns,
/// the spend and the largest prompt are not given. The messages are the
/// `agent_message` items, each once by its `id`, and the tool calls are
/// those `tool_uses` reads. `None` for an output with no
/// `turn.completed`.
///
/// The counts are recorded as the tool calls them: `input_tokens` as
/// input, `cached_input_tokens` as cache read, `cache_write_input_tokens`
/// as cache write, `output_tokens` as output and `reasoning_output_tokens`
/// as reasoning output, each with no sum taken across them.
///
/// Unknown: whether `cached_input_tokens` and `cache_write_input_tokens`
/// are part of `input_tokens` or in addition to it, and whether
/// `reasoning_output_tokens` is part of `output_tokens`. The source's
/// comments (`codex-rs/exec/src/exec_events.rs`) say only what each
/// counts, "used during the turn", and in one run `input_tokens` was
/// 2,213,638 with `cached_input_tokens` 2,176,512. So the adapter does
/// not say its counts are apart (`Adapter::counts_apart`).
pub fn run_usage(text: &str, holding: &BTreeSet<ItemId>) -> Option<super::super::Used> {
    let records: Vec<Value> = json_lines(text).collect();
    let turns: Vec<&Value> = records
        .iter()
        .filter(|v| v["type"] == "turn.completed")
        .map(|v| &v["usage"])
        .filter(|usage| usage.is_object())
        .collect();
    // No turn that reports its usage: the run reported none, which is
    // recorded as none and never as zeros.
    if turns.is_empty() {
        return None;
    }
    let sum = |key: &str| turns.iter().filter_map(|u| u[key].as_u64()).sum::<u64>();
    let reported = |key: &str| turns.iter().any(|u| u[key].is_u64());
    let tokens = ModelTokens {
        input: sum("input_tokens"),
        output: Some(sum("output_tokens")),
        cache_read: sum("cached_input_tokens"),
        cache_write: sum("cache_write_input_tokens"),
        reasoning_output: reported("reasoning_output_tokens")
            .then(|| sum("reasoning_output_tokens")),
        spend_nano_usd: None,
    };
    let usage = RunUsage {
        partial: false,
        // Taken from the one model below by `Used::new`.
        models: Vec::new(),
        turns: None,
        messages: agent_messages(&records),
        tool_calls: tool_uses_in(&records).len() as u64,
        largest_prompt: None,
        shares: vec![Share {
            to: worked(&records, holding),
            models: vec![tokens.clone()],
        }],
    };
    // The tool gives no model.
    Some(super::super::Used::new(usage, [(None, tokens)]))
}

/// Who a run's tokens go to, since the tool reports them once for the
/// run and not by message: the one item the run worked, shared between
/// the items where it worked more than one, and overhead where it worked
/// none. The items it worked are those its seat held as it started
/// (`holding`) and those it claimed. A claim is a call in a completed
/// command (`item_calls`) that succeeded, as its `aggregated_output` and
/// its `exit_code` show (`ItemCall::succeeded`).
fn worked(records: &[Value], holding: &BTreeSet<ItemId>) -> ShareTo {
    let items: BTreeSet<ItemId> = records
        .iter()
        .filter(|v| v["type"] == "item.completed")
        .map(|v| &v["item"])
        .filter(|item| item["type"] == "command_execution")
        .flat_map(|item| {
            let output = item["aggregated_output"].as_str().unwrap_or("");
            let flagged = item["exit_code"] != 0;
            item_calls(&command(item))
                .into_iter()
                .filter(move |c| c.starts() && c.succeeded(output, flagged))
                .map(ItemCall::item)
        })
        .chain(holding.iter().copied())
        .collect();
    ShareTo::of(&items)
}

/// The agent's messages in a run: its `agent_message` items, each once
/// by its `id` among them, an item with none counted where it is seen.
fn agent_messages(records: &[Value]) -> u64 {
    once_by_own_id(items_of(records).filter(|item| item["type"] == "agent_message")).count() as u64
}

#[cfg(test)]
#[path = "tests/events.rs"]
mod tests;
