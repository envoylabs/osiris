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

use std::ffi::OsString;
use std::path::{Path, PathBuf};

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

/// What a command whose arguments are `args` does on meeting event
/// `seq`, of `kind`, which this build does not know: hand itself over to
/// `program`, the installed ris, unless it was itself `handed_over` or
/// no program was found.
pub fn after_unknown_kind(
    kind: &str,
    seq: u64,
    handed_over: bool,
    program: Option<&Path>,
    args: &[OsString],
) -> Next {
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
/// know: it is done, and is not run again.
pub fn appended_unread(kind: &str, seq: u64) -> String {
    format!(
        "{}; this command's events are in the log, and the state after them could not be read by this build\n  \
         next: install a ris that knows it; the command is done and is not to be run again",
        unknown(kind, seq)
    )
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
    let mut words = Vec::new();
    let mut rest = args.iter().map(|a| a.to_string_lossy());
    while let Some(word) = rest.next() {
        if word == crate::work::FLAG {
            rest.next();
        } else if word != HANDED_OVER {
            words.push(word.into_owned());
        }
    }
    words.join(" ")
}

#[cfg(test)]
#[path = "tests/newer.rs"]
mod tests;
