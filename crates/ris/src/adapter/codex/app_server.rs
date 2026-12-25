//! How the account's usage windows are asked of the OpenAI agent CLI
//! apart from a run: by its app server, `codex app-server`, which the
//! process that follows a seat's run starts outside the seat's sandbox
//! (`crate::usage_ask`). The tool's run output (`codex exec --json`)
//! carries no share of a window, so this is the one place the figures
//! come from.
//!
//! # What this is built to
//!
//! The page App server (learn.chatgpt.com/docs/app-server), read
//! 2026-12-16 and 2026-12-25, and the schema the installed tool
//! (codex-cli 0.175.0) writes with `codex app-server
//! generate-json-schema`. Nothing here was run against the tool: the
//! tests use a stand-in program.
//!
//! - Section Protocol: "codex app-server supports bidirectional
//!   communication using JSON-RPC 2.0 messages (with the "jsonrpc":"2.0"
//!   header omitted on the wire)", by default over stdio as
//!   "newline-delimited JSON (JSONL)". No message here has a `jsonrpc`
//!   member, and the string occurs nowhere in the schema.
//! - Section Initialization: "Clients must send a single initialize
//!   request per transport connection before invoking any other method
//!   on that connection, then acknowledge with an initialized
//!   notification." In the schema, `InitializeParams` requires
//!   `clientInfo`, which requires `name` and `version`; the
//!   `initialized` notification requires `method` alone and has no
//!   `params` property.
//! - Section Auth endpoints: "account/rateLimits/read - fetch ChatGPT
//!   rate limits." Its example answer, under "6) Rate limits (ChatGPT)",
//!   holds `rateLimits` with `primary` and `secondary`, each of
//!   `usedPercent`, `windowDurationMins` and `resetsAt`: "usedPercent is
//!   current usage within the quota window.", "windowDurationMins is the
//!   quota window length.", "resetsAt is a Unix timestamp (seconds) for
//!   the next reset." and "rateLimits is the backward-compatible
//!   single-bucket view." In the schema the request requires `id` and
//!   `method`, and its `params` may be left out.
//!
//! # What is not established
//!
//! Each needs a run under the person's login: that the request is
//! answered for the login the seats run under, and how long the
//! account's two windows are. The notification `account/rateLimits/
//! updated` is not read: whether it arrives for usage by another process
//! has not been seen.

use std::io::{BufRead, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use crate::usage_windows::Window;

/// The id of the `initialize` request.
const INITIALIZE: u64 = 0;

/// The id of the `account/rateLimits/read` request.
const READ_LIMITS: u64 = 1;

/// The windows of the answer, by the tool's names for them, in the order
/// they are given.
const WINDOWS: [&str; 2] = ["primary", "secondary"];

/// Ask the tool's app server, the program `program` with `app-server`,
/// for the account's usage windows, within `bound`: the
/// `UsageAsker` of the adapter.
pub fn ask(program: &str, bound: Duration) -> Result<Vec<Window>, String> {
    exchange(program, &["app-server"], &requests(), bound, answer)
}

/// The lines written to the app server, in order: the `initialize`
/// request, the `initialized` notification, and the request for the
/// rate limits.
pub fn requests() -> Vec<String> {
    [
        json!({
            "method": "initialize",
            "id": INITIALIZE,
            "params": {
                "clientInfo": { "name": "ris", "version": env!("CARGO_PKG_VERSION") }
            }
        }),
        json!({ "method": "initialized" }),
        json!({ "method": "account/rateLimits/read", "id": READ_LIMITS }),
    ]
    .iter()
    .map(Value::to_string)
    .collect()
}

/// What one line the app server wrote answers: for the answer to the
/// request for the rate limits, its windows, or the tool's words where it
/// gave an error or no window; for an error answering `initialize`, the
/// tool's words. `None` for any other line: a notification, the answer
/// to `initialize`, or a line that is not JSON.
pub fn answer(line: &str) -> Option<Result<Vec<Window>, String>> {
    let v = serde_json::from_str::<Value>(line).ok()?;
    let id = v.get("id")?.as_u64()?;
    if let Some(error) = v.get("error") {
        return [INITIALIZE, READ_LIMITS]
            .contains(&id)
            .then(|| Err(format!("the tool answered with an error: {error}")));
    }
    (id == READ_LIMITS).then(|| {
        let limits = &v["result"]["rateLimits"];
        let windows: Vec<Window> = WINDOWS
            .iter()
            .filter_map(|name| window(name, &limits[*name]))
            .collect();
        if windows.is_empty() {
            Err(format!(
                "the tool's answer held no usage window: {}",
                v["result"]
            ))
        } else {
            Ok(windows)
        }
    })
}

/// The window `name` as the answer gives it in `w`: its `usedPercent` as
/// a fraction, its `resetsAt` in milliseconds and its
/// `windowDurationMins`. `None` where the answer has no share for it.
fn window(name: &str, w: &Value) -> Option<Window> {
    Some(Window {
        name: name.to_owned(),
        used: w["usedPercent"].as_f64()? / 100.0,
        resets_at: w["resetsAt"].as_u64().and_then(|s| s.checked_mul(1000)),
        length_mins: w["windowDurationMins"].as_u64(),
    })
}

/// Start `program` with `args` in a process group of its own, write
/// `lines` to it, one to a line, and read what it writes until a line
/// `answered` gives a value, for at most `bound`; then end it with
/// everything it started. What went wrong where no line answered: the
/// program could not be started, it ended first, or the bound passed.
fn exchange<T: Send + 'static>(
    program: &str,
    args: &[&str],
    lines: &[String],
    bound: Duration,
    answered: fn(&str) -> Option<Result<T, String>>,
) -> Result<T, String> {
    let started = format!("`{program} {}`", args.join(" "));
    // Mutable by interface: `std::process::Child` gives up its pipes, by
    // `take`, and is killed and waited on, by `kill` and `wait`, through
    // `&mut self`.
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{started} could not be started: {e}"))?;
    // The input is held open until the program is ended: a server may
    // take the end of its input as the end of the connection.
    let input = child.stdin.take();
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // here a `&ChildStdin`, which the standard library gives the trait.
    let written = input.as_ref().map(|mut stdin| {
        lines
            .iter()
            .try_for_each(|line| writeln!(stdin, "{line}").and_then(|()| stdin.flush()))
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let output = child.stdout.take();
    std::thread::spawn(move || {
        let found = output.and_then(|out| {
            std::io::BufReader::new(out)
                .lines()
                .map_while(Result::ok)
                .find_map(|line| answered(&line))
        });
        let _ = tx.send(found);
    });
    let got = match written {
        Some(Err(e)) => Err(format!("{started} could not be written to: {e}")),
        _ => match rx.recv_timeout(bound) {
            Ok(Some(answer)) => answer,
            Ok(None) => Err(format!("{started} ended without answering")),
            Err(_) => Err(format!(
                "{started} gave no answer within {} seconds",
                bound.as_secs()
            )),
        },
    };
    drop(input);
    let _ = crate::checks::kill_group(rustix::process::Pid::from_child(&child));
    let _ = child.kill();
    let _ = child.wait();
    got
}

#[cfg(test)]
#[path = "tests/app_server.rs"]
mod tests;
