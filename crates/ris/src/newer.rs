//! A command that meets an event of a kind it does not know, which a
//! newer ris wrote, hands itself over to the installed program (D-236):
//! that program runs the command in this process's place, and so takes
//! over the work this one had not finished. What is decided here has no
//! effect; `main` does the hand-over.
//!
//! A command is handed over once. The program it is handed to is told
//! so by [`HANDED_OVER`], and where it does not know the kind either it
//! says so in plain words and gives the next step, rather than handing
//! the command on again.
//!
//! A command is handed over only while its process has appended nothing
//! (D-268): the program it is handed to runs it from the start, and
//! would append again what this one appended. Once it has appended, it
//! stops, saying what it recorded and how to finish. The one process
//! handed over after an append is a seat's (D-236), which names
//! arguments of its own to carry on with, and so is not run from the
//! start.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ris_core::event::{Event, Structure};

/// The flag a handed-over command carries: a flag rather than an
/// environment variable, so that the processes it starts (an agent, a
/// check) do not inherit it.
pub const HANDED_OVER: &str = "--handed-over";

/// What a command does when the log holds an event of a kind it does
/// not know.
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

/// An event of a kind this build does not know, as a command met it.
#[derive(Debug, PartialEq, Eq)]
pub struct Met<'a> {
    pub kind: &'a str,
    /// The event's number in the log.
    pub seq: u64,
    /// The arguments the command is handed over with, where they are
    /// not its own.
    pub own: Option<&'a [String]>,
    /// What the process had appended before it met the event, each as
    /// [`recorded`] names it, for a command that is run from the start
    /// when handed over; empty otherwise.
    pub recorded: &'a [String],
}

/// What a command whose arguments are `args` does on meeting event
/// `seq`, of `kind`, which this build does not know: hand itself over to
/// `program`, the installed ris, unless its process had appended
/// `recorded`, it was itself `handed_over`, or no program was found.
pub fn after_unknown_kind(
    kind: &str,
    seq: u64,
    recorded: &[String],
    handed_over: bool,
    program: Option<&Path>,
    args: &[OsString],
) -> Next {
    if !recorded.is_empty() {
        return Next::Say(stopped_after_append(kind, seq, recorded, args));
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
            unknown(kind, seq),
            shown(args)
        )),
        None => Next::Say(format!(
            "{}, and no installed ris was found to hand the command to\n  \
             next: run `ris {}` again with the newer ris",
            unknown(kind, seq),
            shown(args)
        )),
    }
}

/// What a command says when handing itself over to `program` failed
/// with `error`.
pub fn hand_over_failed(
    kind: &str,
    seq: u64,
    program: &Path,
    error: &str,
    args: &[OsString],
) -> String {
    format!(
        "{}, and handing the command to {} failed: {error}\n  \
         next: run `ris {}` again with the newer ris",
        unknown(kind, seq),
        program.display(),
        shown(args)
    )
}

/// What a command says when its events were appended and the log, read
/// again after, held event `seq` of `kind`, which this build does not
/// know: they are recorded, and it is not run again to record them.
pub fn appended_unread(kind: &str, seq: u64) -> String {
    format!(
        "{}; this command's events are in the log, and the state after them could not be read by this build\n  \
         next: install a ris that knows it; the events are recorded, and the command is not to be run again to record them",
        unknown(kind, seq)
    )
}

/// What a command whose arguments are `args` says when, its process
/// having appended `recorded`, a later read of the log met event `seq`
/// of `kind`, which this build does not know: it stops there, and is
/// finished by running it again with a ris that knows the kind.
fn stopped_after_append(kind: &str, seq: u64, recorded: &[String], args: &[OsString]) -> String {
    format!(
        "{}; this command had recorded {} and stops here: it is not handed to the installed ris, \
         which would run it from the start and record that again\n  \
         next: install a ris that knows it, and run `ris {}` again with it to finish what this one had not recorded",
        unknown(kind, seq),
        recorded.join(", "),
        shown(args)
    )
}

/// How a command names an event it appended: its kind and number, and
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

/// The first part of every line this module says.
fn unknown(kind: &str, seq: u64) -> String {
    format!(
        "event {seq} of the log is of a kind this ris does not know (`{kind}`): a newer ris wrote it"
    )
}

/// The command as a person would type it after `ris`: without the
/// flags only ris gives, [`HANDED_OVER`] and the worker's
/// [`crate::work::FLAG`] with its directory.
fn shown(args: &[OsString]) -> String {
    // Each word, and whether the word before it was the worker's flag,
    // whose directory it then is.
    let (words, _) = args.iter().map(|a| a.to_string_lossy()).fold(
        (Vec::<String>::new(), false),
        |(words, directory), word| {
            if directory {
                (words, false)
            } else if word == crate::work::FLAG {
                (words, true)
            } else if word == HANDED_OVER {
                (words, false)
            } else {
                let words = words.into_iter().chain([word.into_owned()]).collect();
                (words, false)
            }
        },
    );
    words.join(" ")
}

#[cfg(test)]
#[path = "tests/newer.rs"]
mod tests;
