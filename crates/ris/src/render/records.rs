//! The record the window's page shows beside a view when an id on it is
//! clicked: the one the word clicked names, as `ris show` gives it, text
//! and data, built by the same functions and named by the same rule.
//! From the loaded log, and evidence from the bytes read for it.

use ris_core::ids::{Actor, EvidenceId};

use super::{Output, show, show_evidence};
use crate::evidence::named_start;
use crate::project::Loaded;
use crate::schema;
use crate::style::Styling;

/// The record `asked` names, as `ris show <asked>` gives it to `reader`:
/// from the log `l`, or, where `asked` names evidence
/// ([`named_start`]), the one of `evidence` (an id with its stored
/// output) whose hash it is the start of, where only one is. No record
/// where it names none of them.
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
/// as `ris show` gives it; none where none or more than one does.
fn stored(evidence: &[(EvidenceId, Vec<u8>)], hex: &str) -> Option<(String, Output)> {
    match evidence
        .iter()
        .filter(|(id, _)| id.0.to_hex().starts_with(hex))
        .collect::<Vec<_>>()
        .as_slice()
    {
        [(id, bytes)] => Some((id.to_string(), show_evidence(*id, bytes))),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/records.rs"]
mod tests;
