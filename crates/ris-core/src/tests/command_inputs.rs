//! Deterministic inputs for commands applied in memory or to SQLite,
//! shared by the command tests and the fold benchmark
//! (`crates/ris-core/benches/fold.rs`), which include this file by path:
//! what it names comes from the module that includes it.

use super::{Policy, Salt, Text};

pub(super) fn t(s: &str) -> Text {
    Text::new("test", s, &Policy::default()).unwrap()
}

/// The salt the harness gives the event sealed at `seq`: one of its own
/// for each event, wrapping after 255.
pub(super) fn salt_at(seq: u64) -> Salt {
    Salt([seq.to_le_bytes()[0]; 16])
}
