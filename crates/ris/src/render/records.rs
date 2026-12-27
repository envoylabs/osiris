//! The record the window's page shows beside a view when an id on it is
//! clicked: the one the word clicked refers to, as `ris show` gives it,
//! text and data, built by the same functions and found by the same rule.
//! From the loaded log, and evidence from the bytes read for it.

use ris_core::ids::{Actor, EvidenceId};

use super::{Output, show, show_evidence};
use crate::evidence::{Starting, named_start, starting};
use crate::project::Loaded;
use crate::schema;
use crate::style::Styling;

/// The record `asked` refers to, as `ris show <asked>` gives it to
/// `reader`: from the log `l`, or, where `asked` refers to evidence
/// ([`named_start`]), the one of `evidence` (an id with its stored
/// output) whose hash it is the start of, where only one is. No record
/// where it refers to none of them.
pub fn record(
    l: &Loaded,
    reader: &Actor,
    evidence: &[(EvidenceId, Vec<u8>)],
    asked: &str,
) -> schema::RecordAnswer {
    let found = match named_start(asked) {
        Some(hex) => stored(evidence, &hex),
        None => show(l, asked, reader, Styling::PLAIN)
            .ok()
            .map(|shown| (asked.to_owned(), shown)),
    };
    schema::RecordAnswer {
        asked: asked.to_owned(),
        record: found.map(|(id, shown)| schema::Record {
            id,
            text: shown.text,
            data: shown.json,
        }),
    }
}

/// The one of `evidence` whose hash begins with `hex`, by its whole id,
/// as `ris show` gives it; none where none or more than one does
/// ([`starting`], which says how this differs from `ris show`).
fn stored(evidence: &[(EvidenceId, Vec<u8>)], hex: &str) -> Option<(String, Output)> {
    let Starting::One(named) = starting(evidence.iter().map(|(id, _)| *id), hex) else {
        return None;
    };
    evidence
        .iter()
        .find(|(id, _)| *id == named)
        .map(|(id, bytes)| (id.to_string(), show_evidence(*id, bytes)))
}

#[cfg(test)]
#[path = "tests/records.rs"]
mod tests;
