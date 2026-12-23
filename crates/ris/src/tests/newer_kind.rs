//! An event of a kind no build of this ris has, put in a store as a
//! newer build would store it, between a command's write and the read
//! that follows it. Stated once for the tests of a command's own
//! function (`cmd/tests/own.rs`) and the tests that run `ris` as a
//! process (`tests/newer_log.rs`).

use std::path::Path;

/// The kind of the planted event: one no build of ris has.
pub const KIND: &str = "a_kind_no_build_has";

/// Have the store in the file `store` append an event of [`KIND`] right
/// after the next event of `event` it stores, in the same write: as a
/// newer ris would where it appended between a command's append and the
/// read that follows it, which no test can time from outside. `event`
/// is the last event its write stores: the planted event takes the
/// number after it, which an event of the same write after it has.
pub fn plant_after_next(store: &Path, event: &str) {
    rusqlite::Connection::open(store)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TRIGGER plant_after AFTER INSERT ON events
             WHEN NEW.structure LIKE '%\"event\":\"{event}\"%'
             BEGIN
               INSERT INTO events (seq, version, prev, at, structure, text_hash, salt, text, hash)
               VALUES (NEW.seq + 1, NEW.version, NEW.hash, NEW.at, '{{\"event\":\"{KIND}\"}}',
                       NEW.text_hash, NULL, NULL, NEW.hash);
             END;"
        ))
        .unwrap();
}
