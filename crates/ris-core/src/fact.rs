//! The facts a decision's case rests on, each with how it was checked.
//!
//! A seat writing a case for the person gives each fact as `the fact |
//! how it was checked`, where the check is one of the forms [`check`]
//! reads, or as a fact it could not check, with why. What a check cites
//! is looked up: a place in the code on the branch merges land on, an
//! event or an id in the log, a piece of evidence in the store. The
//! shell does the looking (git and the store are outside the core) and
//! the core decides from what it found, in [`missing`].

use serde::{Deserialize, Serialize};

use crate::ids::{DecisionId, ItemId, MessageId};
use crate::state::State;
use crate::text::Text;

/// The fewest hex characters an evidence id cited in a check may give.
pub const EVIDENCE_START: usize = 8;

/// How a fact was checked, with what the shell found for the parts of it
/// the log does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// It was not checked; the fact's `how` says why.
    Unchecked,
    /// A line of a file, `path:line`, with how many lines the file has on
    /// the branch merges land on, or `None` where there is no such file.
    Place {
        path: String,
        line: u32,
        lines: Option<usize>,
    },
    /// An event of the log, `event <n>`.
    Event(u64),
    Item(ItemId),
    Decision(DecisionId),
    Message(MessageId),
    /// A piece of evidence, `E-` and at least [`EVIDENCE_START`] hex
    /// characters of its hash, with what the store holds that begins so.
    Evidence {
        start: String,
        stored: Stored,
    },
    /// A command that was run, `ran <command>`.
    Ran,
}

/// What the evidence store holds whose id begins with a given start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// No piece.
    None,
    /// One piece, whose content has its id.
    One,
    /// One piece, whose content no longer has its id: it was changed
    /// after it was stored, so it bears nothing out.
    Changed,
    /// More than one piece: this many.
    Many(usize),
}

/// One fact of a case: what it says, and the `how` it was checked as
/// typed (the check's citation, or why it could not be checked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub fact: Text,
    pub how: Text,
    pub check: Check,
}

/// The facts a case rests on, or why it rests on none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Facts {
    Listed(Vec<Fact>),
    NoneBecause(Text),
}

/// Whether a fact of a recorded case was checked: the shape of the
/// event's text part, which holds the fact and its `how`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
    Checked,
    Unchecked,
}

impl Check {
    /// Whether this is a check or a fact left unchecked.
    pub fn checked(&self) -> Checked {
        match self {
            Check::Unchecked => Checked::Unchecked,
            _ => Checked::Checked,
        }
    }
}

/// What a check cites, read from its text: `ran <command>`, `event <n>`,
/// an id in its display form (`I-7`, `D-4`, `M-12`, `E-` and hex), or
/// `path:line` with a path relative to the repository. `lines` gives the
/// lines of a file, `None` where there is no such file, and `stored` what
/// the store holds beginning with a start of a hash: the shell's lookups,
/// each of which may fail, and a lookup that fails is the result's
/// error. `Ok(None)` where the text is none of the forms.
pub fn check<E>(
    how: &str,
    lines: impl Fn(&str) -> Result<Option<usize>, E>,
    stored: impl Fn(&str) -> Result<Stored, E>,
) -> Result<Option<Check>, E> {
    let how = how.trim();
    if let Some(command) = how.strip_prefix("ran ") {
        return Ok((!command.trim().is_empty()).then_some(Check::Ran));
    }
    if let Some(n) = how.strip_prefix("event ") {
        return Ok(digits(n.trim()).map(Check::Event));
    }
    if let Some(start) = how.strip_prefix("E-") {
        let start = start.to_ascii_lowercase();
        let hex = start.len() >= EVIDENCE_START && start.bytes().all(|b| b.is_ascii_hexdigit());
        return hex
            .then(|| stored(&start).map(|stored| Check::Evidence { start, stored }))
            .transpose();
    }
    match id(how) {
        Some(id) => Ok(Some(id)),
        None => place(how, lines),
    }
}

/// An item, decision or message id in its display form alone: the forms
/// an id typed as a command's argument may take (`i7`) are not read,
/// as [`crate::ids::named_in`] reads none in prose.
fn id(how: &str) -> Option<Check> {
    fn shown<T: std::str::FromStr + std::fmt::Display>(how: &str) -> Option<T> {
        how.parse::<T>().ok().filter(|id| id.to_string() == how)
    }
    shown(how)
        .map(Check::Item)
        .or_else(|| shown(how).map(Check::Decision))
        .or_else(|| shown(how).map(Check::Message))
}

/// `path:line`, a relative path with no space and a line from 1.
fn place<E>(
    how: &str,
    lines: impl Fn(&str) -> Result<Option<usize>, E>,
) -> Result<Option<Check>, E> {
    cited_place(how)
        .map(|(path, line)| {
            lines(path).map(|lines| Check::Place {
                path: path.to_owned(),
                line,
                lines,
            })
        })
        .transpose()
}

/// The path and line `how` cites as `path:line`, where it is one.
fn cited_place(how: &str) -> Option<(&str, u32)> {
    let (path, line) = how.rsplit_once(':')?;
    let line = u32::try_from(digits(line)?).ok().filter(|l| *l > 0)?;
    let relative = !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(char::is_whitespace)
        && !path.split('/').any(|part| part == "..");
    relative.then_some((path, line))
}

/// A whole number written in digits alone.
fn digits(s: &str) -> Option<u64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// Why what a fact's check cites could not be found.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Missing {
    /// No file at the path on the branch merges land on.
    NoFile { path: String },
    /// The file has fewer lines than the line cited.
    PastEnd {
        path: String,
        line: u32,
        lines: usize,
    },
    /// The log holds no event of the number; `last` is its last.
    NoEvent { event: u64, last: u64 },
    /// The log holds no record of the id.
    NoId { id: String },
    /// No stored piece of evidence begins with the hex given.
    NoEvidence { start: String },
    /// More than one does.
    ManyEvidence { start: String, matches: usize },
    /// One does, and its content no longer has its id.
    ChangedEvidence { start: String },
}

/// What `check` cites that `state` and the shell's lookups do not hold,
/// or `None` where all of it is there.
pub fn missing(state: &State, check: &Check) -> Option<Missing> {
    let no_id = |id: String| Some(Missing::NoId { id });
    match check {
        Check::Unchecked | Check::Ran => None,
        Check::Place {
            path, lines: None, ..
        } => Some(Missing::NoFile { path: path.clone() }),
        Check::Place {
            path,
            line,
            lines: Some(lines),
        } => (*line as usize > *lines).then(|| Missing::PastEnd {
            path: path.clone(),
            line: *line,
            lines: *lines,
        }),
        Check::Event(n) => (*n == 0 || *n > state.len).then_some(Missing::NoEvent {
            event: *n,
            last: state.len,
        }),
        Check::Item(i) if !state.items.contains_key(i) => no_id(i.to_string()),
        Check::Decision(d) if !state.decisions.contains_key(d) => no_id(d.to_string()),
        Check::Message(m) if !state.messages.iter().any(|x| x.id == *m) => no_id(m.to_string()),
        Check::Item(_) | Check::Decision(_) | Check::Message(_) => None,
        Check::Evidence { start, stored } => {
            let start = start.clone();
            match *stored {
                Stored::One => None,
                Stored::None => Some(Missing::NoEvidence { start }),
                Stored::Changed => Some(Missing::ChangedEvidence { start }),
                Stored::Many(matches) => Some(Missing::ManyEvidence { start, matches }),
            }
        }
    }
}

/// `missing` as a refusal's words: what the check cites and what is not
/// there.
pub fn said(missing: &Missing) -> String {
    match missing {
        Missing::NoFile { path } => {
            format!("{path}, which is no file on the branch merges land on")
        }
        Missing::PastEnd { path, line, lines } => {
            format!("line {line} of {path}, which has {lines} lines")
        }
        Missing::NoEvent { event, last } => {
            format!("event {event}, and the log's events run from 1 to {last}")
        }
        Missing::NoId { id } => format!("{id}, which the log does not hold"),
        Missing::NoEvidence { start } => format!("E-{start}, which no stored evidence begins with"),
        Missing::ManyEvidence { start, matches } => {
            format!("E-{start}, which {matches} pieces of evidence begin with")
        }
        Missing::ChangedEvidence { start } => {
            format!("E-{start}, whose content no longer has its id")
        }
    }
}

#[cfg(test)]
#[path = "tests/fact.rs"]
mod tests;
