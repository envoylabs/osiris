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
//! The `initialized` notification and the request for the rate limits
//! are written only once `initialize` is answered ([`conversation`]):
//! nothing quoted above says that the server reads lines written before
//! that answer in the order they came, and a request it read first would
//! be one invoked before initializing.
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
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::usage_windows::Window;

/// The id of the `initialize` request.
const INITIALIZE: u64 = 0;

/// The id of the `account/rateLimits/read` request.
const READ_LIMITS: u64 = 1;

/// The windows of the answer, by the tool's names for them, in the order
/// they are given.
const WINDOWS: [&str; 2] = ["primary", "secondary"];

/// One step of a conversation with a server: lines written to it, one to
/// a line, once the step before is answered, and the id of the request
/// whose answer ends the step.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    lines: Vec<String>,
    awaits: u64,
}

/// Ask the tool's app server, the program `program` with `app-server`,
/// for the account's usage windows, within `bound`: the
/// `UsageAsker` of the adapter.
pub fn ask(program: &str, bound: Duration) -> Result<Vec<Window>, String> {
    converse(program, &["app-server"], &conversation(), bound).and_then(|result| limits(&result))
}

/// The conversation with the app server: the `initialize` request, and
/// once it is answered, the `initialized` notification and the request
/// for the rate limits.
fn conversation() -> [Step; 2] {
    let line = |v: Value| v.to_string();
    [
        Step {
            lines: vec![line(json!({
                "method": "initialize",
                "id": INITIALIZE,
                "params": {
                    "clientInfo": { "name": "ris", "version": env!("CARGO_PKG_VERSION") }
                }
            }))],
            awaits: INITIALIZE,
        },
        Step {
            lines: vec![
                line(json!({ "method": "initialized" })),
                line(json!({ "method": "account/rateLimits/read", "id": READ_LIMITS })),
            ],
            awaits: READ_LIMITS,
        },
    ]
}

/// What one line the server wrote answers of the request `id`: its
/// result, or the tool's words where it answered with an error. `None`
/// for any other line: a notification, the answer to another request, or
/// a line that is not JSON.
fn answer_to(id: u64, line: &str) -> Option<Result<Value, String>> {
    let v = serde_json::from_str::<Value>(line).ok()?;
    (v.get("id")?.as_u64()? == id).then(|| match v.get("error") {
        Some(error) => Err(format!("the tool answered with an error: {error}")),
        None => Ok(v["result"].clone()),
    })
}

/// The windows of `result`, the answer to the request for the rate
/// limits; the tool's words where it gave none.
fn limits(result: &Value) -> Result<Vec<Window>, String> {
    let given = &result["rateLimits"];
    let windows: Vec<Window> = WINDOWS
        .iter()
        .filter_map(|name| window(name, &given[*name]))
        .collect();
    if windows.is_empty() {
        Err(format!("the tool's answer held no usage window: {result}"))
    } else {
        Ok(windows)
    }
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

/// Start `program` with `args` in a process group of its own and take it
/// through `steps`, one after the other, within `bound` for them all;
/// then end it with everything it started. The result of the last step's
/// answer, or what went wrong: the program could not be started or
/// written to, it ended first, a step was answered with an error, or the
/// bound passed.
fn converse(
    program: &str,
    args: &[&str],
    steps: &[Step],
    bound: Duration,
) -> Result<Value, String> {
    let started = format!("`{program} {}`", args.join(" "));
    let deadline = Instant::now() + bound;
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
    let lines = lines_of(child.stdout.take());
    let got = steps.iter().try_fold(Value::Null, |_, step| {
        write_lines(input.as_ref(), &step.lines)
            .map_err(|e| format!("{started} could not be written to: {e}"))?;
        answered(&lines, step.awaits, deadline, &started, bound)
    });
    drop(input);
    let _ = crate::checks::stop_group(&mut child);
    got
}

/// The lines `output` gives, each sent on the receiver as it is read, by
/// a thread of their own; the receiver is disconnected once it ends.
fn lines_of(output: Option<std::process::ChildStdout>) -> Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(out) = output {
            let _ = std::io::BufReader::new(out)
                .lines()
                .map_while(Result::ok)
                .try_for_each(|line| tx.send(line));
        }
    });
    rx
}

/// Write `lines` to `input`, one to a line, each flushed as it is written.
fn write_lines(input: Option<&ChildStdin>, lines: &[String]) -> std::io::Result<()> {
    let Some(stdin) = input else {
        return Err(std::io::Error::other("its input is not open"));
    };
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // here a `&ChildStdin`, which the standard library gives the trait.
    let mut stdin = stdin;
    lines
        .iter()
        .try_for_each(|line| writeln!(stdin, "{line}").and_then(|()| stdin.flush()))
}

/// The answer to the request `id` among `lines`, read until `deadline`:
/// its result, or what went wrong, said of the program `started` whose
/// whole conversation has `bound`.
fn answered(
    lines: &Receiver<String>,
    id: u64,
    deadline: Instant,
    started: &str,
    bound: Duration,
) -> Result<Value, String> {
    loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                if let Some(answer) = answer_to(id, &line) {
                    return answer;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "{started} gave no answer within {} seconds",
                    bound.as_secs()
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!("{started} ended without answering"));
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/app_server.rs"]
mod tests;
