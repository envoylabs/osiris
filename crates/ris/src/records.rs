//! The program's side of the records the window's page shows beside a
//! view (`ris ui`): when an id on the page is clicked, the record it
//! names, as `ris show` gives it (`crate::render::record`).
//!
//! A follower ([`crate::log_follower`]) holds the log as it last read
//! it, with the evidence the views name, and the window answers the
//! page's request for one record from what it holds, so the page runs
//! no command to show one. The page follows only when they were read
//! and whether the latest look failed (`schema::Records`), and asks
//! again for the record it shows when that changes. Each record is
//! asked for alone because all of them together are large: on a log of
//! this repository's size, its 1671 records answered in turn came to
//! 7659467 bytes of JSON in 55 ms, where one came to 7375 bytes in
//! 73 µs (`crates/ris/benches/records.rs`, release build, macOS,
//! 2026-12-26).

use std::sync::Arc;

use itertools::Itertools;
use ris_core::ids::{Actor, EvidenceId};
use ris_core::state::State;

use crate::config::SpotScope;
use crate::log_follower::{Build, Follower};
use crate::progress::{Followed, Latest, STALE_AFTER};
use crate::project::{CliError, Loaded, Project};
use crate::schema;

/// What the page follows to learn when the records were read, relative
/// to the page's address: the window serves it at this path with a
/// leading slash.
pub const ASKS: &str = "records";

/// What the page asks for one record at, relative to the page's
/// address: this, a slash and the word clicked. The window answers at
/// this path with a leading slash and the slash after it.
pub const ONE: &str = "record";

/// The page's side (`records.js`): the pane, what opens and closes it,
/// what it asks the window for and the following of [`ASKS`].
pub const SCRIPT: &str = include_str!("../assets/records.js");

/// The records as the window last read them, for `reader`: the log, the
/// evidence the views name with its stored output, and what the page
/// follows of them. Its JSON is what the page follows, `doc`, and not
/// the records, which are asked for one at a time ([`answer`]).
#[derive(Clone)]
pub struct Held {
    log: Arc<Loaded>,
    evidence: Arc<[(EvidenceId, Vec<u8>)]>,
    reader: Actor,
    doc: schema::Records,
}

impl Held {
    /// What the page follows of these records.
    pub fn document(&self) -> &schema::Records {
        &self.doc
    }
}

impl serde::Serialize for Held {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.doc.serialize(s)
    }
}

impl Followed for Held {
    fn with_look_error(self, look_error: Option<String>) -> Self {
        let doc = schema::Records {
            look_error,
            ..self.doc
        };
        Self { doc, ..self }
    }
}

/// The record `asked` names in `held`, as `ris show` gives it
/// (`crate::render::record`).
pub fn answer(held: &Held, asked: &str) -> schema::RecordAnswer {
    crate::render::record(&held.log, &held.reader, &held.evidence, asked)
}

/// The window's answer, as JSON, when the page asks for the record
/// `asked` names: from the records `latest` holds, and none before any
/// are held.
pub fn lookup(latest: &Latest<Held>, asked: &str) -> String {
    let answered = latest.document().map_or_else(
        || schema::RecordAnswer {
            asked: asked.to_owned(),
            record: None,
        },
        |held| answer(&held, asked),
    );
    serde_json::to_string(&answered).expect("the answer serialises")
}

/// The evidence the window's views name: that of each failed run of a
/// check in the open phase, on one of its items or after one of its
/// merges, as the Progress view lists them. Each once, in the order of
/// its first run. None with no phase open.
pub fn evidence_shown(l: &Loaded) -> Vec<EvidenceId> {
    let Some(open) = l.state.open_phase().map(|p| p.id) else {
        return Vec::new();
    };
    let on_items = l
        .state
        .items
        .values()
        .filter(|i| i.phase == Some(open))
        .flat_map(|i| i.check_runs.iter().map(|r| (r.at, r.passed, r.evidence)));
    let after_merges = l
        .state
        .phase_checks
        .get(&open)
        .into_iter()
        .flatten()
        .map(|r| (r.at, r.passed, r.evidence));
    on_items
        .chain(after_merges)
        .filter(|(_, passed, _)| !passed)
        .sorted_by_key(|(at, ..)| *at)
        .map(|(.., evidence)| evidence)
        .unique()
        .collect()
}

/// What the page follows of records read at `built_at`.
fn read_at(built_at: u64) -> schema::Records {
    schema::Records {
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// The log `log` and `evidence` held for `reader`, read at `built_at`.
pub(crate) fn held(
    log: Arc<Loaded>,
    evidence: Vec<(EvidenceId, Vec<u8>)>,
    reader: Actor,
    built_at: u64,
) -> Held {
    Held {
        log,
        evidence: evidence.into(),
        reader,
        doc: read_at(built_at),
    }
}

/// What reads the records for the person who opened the window: the
/// log, and the evidence the views name read from the store.
pub struct Reading {
    reader: Actor,
}

impl Build<Held> for Reading {
    fn build(self, p: &Project, l: &Arc<Loaded>, at: u64) -> (Self, Result<Held, CliError>) {
        let read: Result<Vec<(EvidenceId, Vec<u8>)>, CliError> = evidence_shown(l)
            .into_iter()
            .filter_map(|id| p.evidence.get(id).map(|b| b.map(|b| (id, b))).transpose())
            .map(|r| r.map_err(CliError::from))
            .collect();
        let doc = read.map(|evidence| held(Arc::clone(l), evidence, self.reader.clone(), at));
        (self, doc)
    }
}

/// What a first read that failed is carried in: an empty log, which
/// names no record.
fn unread(built_at: u64) -> Held {
    let empty = Loaded::new(Vec::new(), State::default(), SpotScope::default());
    held(Arc::new(empty), Vec::new(), Actor::Person, built_at)
}

/// A follower of the project `p`'s records, which it keeps to itself,
/// as `reader` reads them.
pub fn follower(p: Project, reader: Actor) -> Follower<Held, Reading> {
    Follower::building(p, Reading { reader }, unread)
}

#[cfg(test)]
#[path = "tests/records.rs"]
mod tests;
