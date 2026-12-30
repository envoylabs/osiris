//! The preflight's look at the agent tool each seat runs on, before
//! `ris up` starts any: whether the tool's program is found, and where
//! the tool has a command that says so with no session started
//! (`Adapter::sign_in`), whether it is signed in. A seat whose tool is
//! missing or signed out would otherwise be found out when it fails to
//! start.
//!
//! A tool that is asked is asked once, however many seats run on it, and
//! within a bound. Only an answer that says it is signed out lists a
//! seat: a tool that cannot be run, does not answer in time or ends some
//! other way is left for the seat's start to show.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use itertools::Itertools;

use crate::adapter::{Adapter, SignIn};
use crate::checks::Limited;
use crate::config::{AgentConfig, RunnerConfig};

/// One thing a seat about to be started lacks of its agent tool: the
/// seat, the name of its runner adapter, and what is lacking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lacks {
    /// The tool's `program` is not found: a bare name on PATH, a path
    /// where it says. `next` is what the person does about it
    /// (`Adapter::where_not_found`).
    Tool {
        seat: String,
        runner: &'static str,
        program: String,
        next: &'static str,
    },
    /// The tool says it is signed out; `sign_in` is the command that
    /// signs it in.
    SignedOut {
        seat: String,
        runner: &'static str,
        sign_in: String,
    },
}

/// How long a tool is given to say whether it is signed in. A tool that
/// takes longer is not listed, so the bound costs a slow machine a look
/// and never a start.
pub const ASK_WITHIN: Duration = Duration::from_secs(10);

/// What the `seats` that `ris up` starts (not the attended ones) lack of
/// their agent tools, in the order given: for each, its tool's program
/// not found on `path`, or its tool signed out, as `signed_out` says of
/// a program and how it is asked ([`signed_out`], outside a test).
pub fn check(
    agents: &BTreeMap<String, AgentConfig>,
    runner: &RunnerConfig,
    seats: &[String],
    path: Option<&str>,
    signed_out: &dyn Fn(&str, &SignIn) -> bool,
) -> Vec<Lacks> {
    let tools: Vec<(&String, &'static dyn Adapter, String)> = seats
        .iter()
        .filter_map(|seat| {
            let cfg = crate::config::started(agents, seat)?;
            let adapter = crate::adapter::named(cfg.runner.as_deref())?;
            Some((seat, adapter, adapter.program(runner)))
        })
        .collect();
    let found = |program: &str| super::on_path(program, path);
    // Each tool that is found and can be asked, once, with the command
    // that signs it in where it says it is signed out.
    let out: BTreeMap<(&str, &str), String> = tools
        .iter()
        .filter(|(_, _, program)| found(program))
        .filter_map(|(_, adapter, program)| {
            Some((adapter.name(), program.as_str(), adapter.sign_in(program)?))
        })
        .unique_by(|(runner, program, _)| (*runner, *program))
        .filter(|(_, program, ask)| signed_out(program, ask))
        .map(|(runner, program, ask)| {
            let sign_in = format!("{program} {}", ask.signs_in.join(" "));
            ((runner, program), sign_in)
        })
        .collect();
    tools
        .iter()
        .filter_map(|(seat, adapter, program)| {
            let seat = (*seat).clone();
            let runner = adapter.name();
            if !found(program) {
                return Some(Lacks::Tool {
                    seat,
                    runner,
                    program: program.clone(),
                    next: adapter.where_not_found(),
                });
            }
            let sign_in = out.get(&(runner, program.as_str()))?.clone();
            Some(Lacks::SignedOut {
                seat,
                runner,
                sign_in,
            })
        })
        .collect()
}

/// Whether the tool run as `program` says it is signed out: run with
/// the arguments of `ask` from the directory the process is in, where
/// the program was looked for, for at most `bound`, it ends with the
/// exit code `ask` gives for signed out. Any other end is not that
/// answer.
pub fn signed_out(program: &str, ask: &SignIn, bound: Duration) -> bool {
    let ended = crate::checks::program_limited(Path::new("."), program, ask.status, bound);
    matches!(ended, Ok(Limited::Finished(status, _)) if status.code() == Some(ask.signed_out))
}

/// The report of what seats lack of their agent tools: each on a line
/// with what to do next under it, and how to turn the look off.
pub fn render(lacks: &[Lacks]) -> String {
    let lines: String = lacks
        .iter()
        .map(|l| match l {
            Lacks::Tool {
                seat,
                runner,
                program,
                next,
            } => format!(
                "  seat {seat} is on {runner}, whose program `{program}` is {}\n    next: {next}\n",
                super::not_found(program)
            ),
            Lacks::SignedOut {
                seat,
                runner,
                sign_in,
            } => format!(
                "  seat {seat} is on {runner}, which is signed out\n    next: `{sign_in}`\n"
            ),
        })
        .collect();
    format!(
        "preflight: a seat's agent tool is not ready\n{lines}  then `ris up` again; or set \
         preflight = false under [runner] in .osiris/config.toml to start the seats without \
         this look"
    )
}

#[cfg(test)]
#[path = "tests/seats.rs"]
mod tests;
