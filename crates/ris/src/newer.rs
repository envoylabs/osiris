//! A command that meets an event holding what it does not know, which a
//! newer ris wrote (a kind of event, or a field or a value on a kind it
//! knows: [`Unknown`]), hands itself over to the installed program
//! (D-236): that program runs the command in this process's place, and
//! so takes over the work this one had not finished. What is decided
//! here has no effect; `main` does the hand-over.
//!
//! A command is handed over once. The program it is handed to is told
//! so by [`HANDED_OVER`], and where it does not know the event either it
//! says so in plain words and gives the next step, rather than handing
//! the command on again.
//!
//! A command is handed over only while its process has appended nothing
//! (D-268): the program it is handed to runs it from the start, and
//! would append again what this one appended. Once it has appended, it
//! stops, saying what it recorded and how to finish. The one process
//! handed over after an append is a seat's (D-236), which gives
//! arguments of its own to carry on with, and so is not run from the
//! start.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use itertools::Itertools;

use ris_core::event::{Event, Structure};
use ris_core::store::StoreError;
use ris_core::unknown::Unknown;

/// The flag a handed-over command carries: a flag rather than an
/// environment variable, so that the processes it starts (an agent, a
/// check) do not inherit it.
pub const HANDED_OVER: &str = "--handed-over";

/// What a command does when the log holds an event with what it does
/// not know in it.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Run `program` with `args` in this process's place.
    HandOver {
        program: PathBuf,
        args: Vec<OsString>,
    },
    /// End, saying this.
    Say(String),
}

/// An event a newer build wrote, as a command met it.
#[derive(Debug, PartialEq, Eq)]
pub struct Met<'a> {
    /// What in the event this build does not know.
    pub unknown: &'a Unknown,
    /// The event's number in the log.
    pub seq: u64,
    /// The arguments the command is handed over with, where they are
    /// not its own.
    pub own: Option<&'a [String]>,
    /// What the process had appended before it met the event, each as
    /// [`recorded`] gives it, for a command that is run from the start
    /// when handed over; empty otherwise.
    pub recorded: &'a [String],
}

/// What a command whose arguments are `args` does on meeting event
/// `seq`, which holds `unknown`, what this build does not know: hand
/// itself over to `program`, the installed ris, unless its process had
/// appended `recorded`, it was itself `handed_over`, or no program was
/// found.
pub fn after_unknown(
    unknown: &Unknown,
    seq: u64,
    recorded: &[String],
    handed_over: bool,
    program: Option<&Path>,
    args: &[OsString],
) -> Next {
    if !recorded.is_empty() {
        return Next::Say(stopped_after_append(unknown, seq, recorded, args));
    }
    match program {
        Some(program) if !handed_over => Next::HandOver {
            program: program.to_path_buf(),
            args: std::iter::once(OsString::from(HANDED_OVER))
                .chain(args.iter().cloned())
                .collect(),
        },
        Some(_) => Next::Say(format!(
            "{}, and this ris, which an older one handed the command to, does not know it either\n  \
             next: install a ris that knows it, and run `ris {}` again",
            met(unknown, seq),
            shown(args)
        )),
        None => Next::Say(format!(
            "{}, and no installed ris was found to hand the command to\n  \
             next: run `ris {}` again with the newer ris",
            met(unknown, seq),
            shown(args)
        )),
    }
}

/// What a command says when handing itself over to `program` failed
/// with `error`.
pub fn hand_over_failed(
    unknown: &Unknown,
    seq: u64,
    program: &Path,
    error: &str,
    args: &[OsString],
) -> String {
    format!(
        "{}, and handing the command to {} failed: {error}\n  \
         next: run `ris {}` again with the newer ris",
        met(unknown, seq),
        program.display(),
        shown(args)
    )
}

/// What a command says when its events were appended and the log, read
/// again after, held event `seq`, which holds `unknown`, what this build
/// does not know: they are recorded, and it is not run again to record
/// them.
pub fn appended_unread(unknown: &Unknown, seq: u64) -> String {
    format!(
        "{}; this command's events are in the log, and the state after them could not be read by this build\n  \
         next: install a ris that knows it; the events are recorded, and the command is not to be run again to record them",
        met(unknown, seq)
    )
}

/// What a command whose arguments are `args` says when, its process
/// having appended `recorded`, a later read of the log met event `seq`,
/// which holds `unknown`, what this build does not know: it stops there,
/// and is finished by running it again with a ris that knows the event.
fn stopped_after_append(
    unknown: &Unknown,
    seq: u64,
    recorded: &[String],
    args: &[OsString],
) -> String {
    format!(
        "{}; this command had recorded {} and stops here: it is not handed to the installed ris, \
         which would run it from the start and record that again\n  \
         next: install a ris that knows it, and run `ris {}` again with it to finish what this one had not recorded",
        met(unknown, seq),
        recorded.join(", "),
        shown(args)
    )
}

/// How a command cites an event it appended: its kind and number, and
/// for a check's run the check.
pub fn recorded(event: &Event) -> String {
    let kind = serde_json::to_value(&event.structure)
        .ok()
        .and_then(|v| v.get("event").and_then(|k| k.as_str()).map(str::to_owned))
        .unwrap_or_default();
    match &event.structure {
        Structure::CheckRan { check, .. } | Structure::CheckStarted { check, .. } => {
            format!("{kind} of {check} (event {})", event.seq)
        }
        _ => format!("{kind} (event {})", event.seq),
    }
}

/// The first part of every line this module says, and of a hand-over's
/// error: the store's own words for event `seq`, which holds `unknown`.
pub fn met(unknown: &Unknown, seq: u64) -> String {
    StoreError::Newer {
        seq,
        unknown: unknown.clone(),
    }
    .to_string()
}

/// The command as a person would type it after `ris`: without the
/// flags only ris gives, [`HANDED_OVER`] and the worker's
/// [`crate::work::FLAG`] with its directory.
fn shown(args: &[OsString]) -> String {
    let words: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
    // Each word beside the one before it: a word after the worker's
    // flag is the flag's directory.
    let before = std::iter::once(None).chain(words.iter().map(Some));
    before
        .zip(&words)
        .filter(|(before, word)| {
            !before.is_some_and(|b| b == crate::work::FLAG)
                && *word != crate::work::FLAG
                && *word != HANDED_OVER
        })
        .map(|(_, word)| word)
        .join(" ")
}

#[cfg(test)]
#[path = "tests/newer.rs"]
mod tests;
