//! SQLite adapter for the `Store` port of `ris-core`.
//!
//! One file, WAL mode, one table of events. Each append is an immediate
//! transaction that re-reads the head and refuses if the events do not
//! follow it, so any number of processes may hold connections and
//! exactly one of two concurrent appends after the same head succeeds.
//! Event parts are stored as JSON so the `sqlite3` tool can read them.
//!
//! Schema history: version 1 stored format-version-1 events (no `at`);
//! version 2 stored format-version-2 events; version 3 stores format
//! version 3, whose JSON is the shown form. Opening an older file
//! upgrades it in place, inside one transaction: the old chain is
//! verified from the stored bytes, the log is rechained under the
//! current format, and the schema version is set to 3.

use std::path::Path;

use ris_core::event::{Event, Salt, Structure, TextPart};
use ris_core::ids::Hash;
use ris_core::store::{Store, StoreError, check_follows};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

/// The schema this build writes. A file with another version is refused.
pub const SCHEMA_VERSION: i64 = 3;

// Each statement uses the column order that StoredRow::read and insert_on share.
macro_rules! event_columns {
    () => {
        "seq, version, prev, at, structure, text_hash, salt, text, hash"
    };
}

/// A store backed by one SQLite file.
pub struct SqliteStore {
    conn: Connection,
}

fn backend(e: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(e.to_string())
}

/// Both appends and schema upgrades reserve the writer before reading the log.
///
/// `Transaction::new_unchecked` takes the connection shared and fails at
/// run time if a transaction is already open on it. None is: every
/// transaction this store opens on its connection ends within the call
/// that opened it (`upgrade_old` and `append`), and the merge lock's
/// transaction is held on a connection of its own (`MergeLock::open`).
fn write_transaction(conn: &Connection) -> Result<Transaction<'_>, StoreError> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(backend)
}

impl SqliteStore {
    /// Open or create the store at `path`.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path).map_err(backend)?;
        Self::init(conn)
    }

    /// An in-memory store, for tests.
    pub fn in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory().map_err(backend)?)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(backend)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(backend)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(backend)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS events (
                 seq       INTEGER PRIMARY KEY,
                 version   INTEGER NOT NULL,
                 prev      BLOB    NOT NULL,
                 at        INTEGER NOT NULL DEFAULT 0,
                 structure TEXT    NOT NULL,
                 text_hash BLOB    NOT NULL,
                 salt      BLOB,
                 text      TEXT,
                 hash      BLOB    NOT NULL
             );",
        )
        .map_err(backend)?;
        let version: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(backend)?;
        match version {
            None => {
                conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                    params![SCHEMA_VERSION.to_string()],
                )
                .map_err(backend)?;
            }
            Some(v) if v == SCHEMA_VERSION.to_string() => {}
            Some(v) if v == "1" || v == "2" => Self::upgrade_old(&conn)?,
            Some(v) => {
                return Err(StoreError::Backend(format!(
                    "store has schema version {v}; this build reads {SCHEMA_VERSION}"
                )));
            }
        }
        Ok(Self { conn })
    }

    /// Schemas 1 and 2 held older event formats (schema 1 without
    /// `at`). Add the column if missing, verify and rechain the log
    /// under the current format, and bump the schema, in one
    /// transaction.
    fn upgrade_old(conn: &Connection) -> Result<(), StoreError> {
        let tx = write_transaction(conn)?;
        let has_at: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('events') WHERE name = 'at'",
                [],
                |r| r.get(0),
            )
            .map_err(backend)?;
        if has_at == 0 {
            tx.execute_batch("ALTER TABLE events ADD COLUMN at INTEGER NOT NULL DEFAULT 0")
                .map_err(backend)?;
        }
        let old = Self::read_raw_on(&tx)?;
        let new = ris_core::event::upgrade(&old)?;
        tx.execute_batch("DELETE FROM events").map_err(backend)?;
        Self::insert_on(&tx, &new)?;
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            params![SCHEMA_VERSION.to_string()],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)
    }

    fn insert_on(conn: &Connection, events: &[Event]) -> Result<(), StoreError> {
        // Mutable by interface: `rusqlite::Statement::execute` takes the
        // prepared statement through `&mut self`.
        let mut insert = conn
            .prepare_cached(concat!(
                "INSERT INTO events (",
                event_columns!(),
                ") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
            ))
            .map_err(backend)?;
        events.iter().try_for_each(|e| {
            let structure = serde_json::to_string(&e.structure).map_err(backend)?;
            let text = match &e.text {
                Some(t) => Some(serde_json::to_string(t).map_err(backend)?),
                None => None,
            };
            insert
                .execute(params![
                    e.seq as i64,
                    i64::from(e.version),
                    e.prev.0.as_slice(),
                    e.at as i64,
                    structure,
                    e.text_hash.0.as_slice(),
                    e.salt.as_ref().map(|s| s.0.as_slice()),
                    text,
                    e.hash.0.as_slice(),
                ])
                .map(|_| ())
                .map_err(backend)
        })
    }

    fn read_from_on(conn: &Connection, from: u64) -> Result<Vec<Event>, StoreError> {
        // Mutable by interface: `rusqlite::Statement::query_map` takes the
        // prepared statement through `&mut self`.
        let mut stmt = conn
            .prepare_cached(concat!(
                "SELECT ",
                event_columns!(),
                " FROM events WHERE seq >= ?1 ORDER BY seq"
            ))
            .map_err(backend)?;
        stmt.query_map(params![from as i64], StoredRow::read)
            .map_err(backend)?
            .map(|row| row.map_err(backend)?.event())
            .collect()
    }

    /// The log as stored, the structure kept as its stored text, for an
    /// upgrade to verify against the old chain.
    fn read_raw_on(conn: &Connection) -> Result<Vec<ris_core::RawEvent>, StoreError> {
        // Mutable by interface: `rusqlite::Statement::query_map` takes the
        // prepared statement through `&mut self`.
        let mut stmt = conn
            .prepare(concat!(
                "SELECT ",
                event_columns!(),
                " FROM events ORDER BY seq"
            ))
            .map_err(backend)?;
        stmt.query_map([], StoredRow::read)
            .map_err(backend)?
            .map(|row| row.map_err(backend)?.raw_event())
            .collect()
    }

    fn head_on(conn: &Connection) -> Result<(u64, Hash), StoreError> {
        let row: Option<(i64, Vec<u8>)> = conn
            .query_row(
                "SELECT seq, hash FROM events ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(backend)?;
        match row {
            None => Ok((0, Hash::ZERO)),
            Some((seq, hash)) => Ok((seq as u64, hash_from(&hash)?)),
        }
    }
}

/// The structure of event `seq` from its stored JSON. One of a kind this
/// build does not know is [`StoreError::UnknownKind`], since a newer
/// build wrote it; any other failure is the engine's.
fn decode_structure(seq: u64, json: &str) -> Result<Structure, StoreError> {
    serde_json::from_str(json).map_err(|e| match unknown_kind(json) {
        Some(kind) => StoreError::UnknownKind { seq, kind },
        None => backend(e),
    })
}

/// The `event` tag of a stored structure, where it names a kind this
/// build does not know.
fn unknown_kind(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let kind = value.get("event")?.as_str()?;
    (!ris_core::event::known_kind(kind)).then(|| kind.to_owned())
}

fn hash_from(bytes: &[u8]) -> Result<Hash, StoreError> {
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| StoreError::Backend("a stored hash is not 32 bytes".into()))?;
    Ok(Hash(arr))
}

struct StoredRow {
    seq: i64,
    version: i64,
    prev: Vec<u8>,
    at: i64,
    structure: String,
    text_hash: Vec<u8>,
    salt: Option<Vec<u8>>,
    text: Option<String>,
    hash: Vec<u8>,
}

impl StoredRow {
    fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            seq: r.get(0)?,
            version: r.get(1)?,
            prev: r.get(2)?,
            at: r.get(3)?,
            structure: r.get(4)?,
            text_hash: r.get(5)?,
            salt: r.get(6)?,
            text: r.get(7)?,
            hash: r.get(8)?,
        })
    }

    fn salt(&self, invalid: impl FnOnce() -> String) -> Result<Option<Salt>, StoreError> {
        self.salt
            .as_deref()
            .map(|bytes| {
                bytes
                    .try_into()
                    .map(Salt)
                    .map_err(|_| StoreError::Backend(invalid()))
            })
            .transpose()
    }

    fn text(&self) -> Result<Option<TextPart>, StoreError> {
        self.text
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(backend)
    }

    fn raw_event(self) -> Result<ris_core::RawEvent, StoreError> {
        let salt = self.salt(|| format!("event {}: salt is not 16 bytes", self.seq))?;
        let text = self.text()?;
        self.parts(salt, text)
    }

    fn parts(
        self,
        salt: Option<Salt>,
        text: Option<TextPart>,
    ) -> Result<ris_core::RawEvent, StoreError> {
        Ok(ris_core::RawEvent {
            seq: self.seq as u64,
            version: self.version as u16,
            prev: hash_from(&self.prev)?,
            at: self.at as u64,
            structure: self.structure,
            text_hash: hash_from(&self.text_hash)?,
            salt,
            text,
            hash: hash_from(&self.hash)?,
        })
    }

    fn event(self) -> Result<Event, StoreError> {
        let structure = decode_structure(self.seq as u64, &self.structure)?;
        let text = self.text()?;
        let salt = self.salt(|| "a stored salt is not 16 bytes".into())?;
        let raw = self.parts(salt, text)?;
        Ok(Event {
            seq: raw.seq,
            version: raw.version,
            prev: raw.prev,
            at: raw.at,
            structure,
            text_hash: raw.text_hash,
            salt: raw.salt,
            text: raw.text,
            hash: raw.hash,
        })
    }
}

impl Store for SqliteStore {
    fn append(&self, events: &[Event]) -> Result<(), StoreError> {
        if events.is_empty() {
            return Ok(());
        }
        let tx = write_transaction(&self.conn)?;
        let (len, head) = Self::head_on(&tx)?;
        check_follows(len, head, events)?;
        Self::insert_on(&tx, events)?;
        tx.commit().map_err(backend)
    }

    fn read_from(&self, from: u64) -> Result<Vec<Event>, StoreError> {
        Self::read_from_on(&self.conn, from)
    }

    fn head(&self) -> Result<(u64, Hash), StoreError> {
        Self::head_on(&self.conn)
    }
}

/// A lock held for the length of one merge, so merges happen one at a
/// time. It is an exclusive transaction on its own SQLite file. The
/// operating system releases it if the holding process dies, so a held
/// lock has a live holder and a crash never leaves it stuck; a process
/// that wants it therefore waits for as long as it is held.
pub struct MergeLock {
    _conn: Connection,
}

impl MergeLock {
    /// Take the lock, waiting while another process holds it. The wait
    /// is made in turns of `turn`, each SQLite's own busy wait, with no
    /// bound on their number: a merge waits its turn however long the
    /// merges ahead of it take.
    pub fn acquire(path: &Path, turn: std::time::Duration) -> Result<Self, StoreError> {
        let conn = Self::open(path, turn)?;
        while !Self::begin(&conn)? {}
        Ok(Self { _conn: conn })
    }

    /// Take the lock if no other process holds it, without waiting:
    /// `None` when another does.
    pub fn try_acquire(path: &Path) -> Result<Option<Self>, StoreError> {
        let conn = Self::open(path, std::time::Duration::ZERO)?;
        Ok(Self::begin(&conn)?.then_some(Self { _conn: conn }))
    }

    /// A connection to the lock's file whose every try waits up to `turn`.
    fn open(path: &Path, turn: std::time::Duration) -> Result<Connection, StoreError> {
        let conn = Connection::open(path).map_err(not_taken)?;
        conn.busy_timeout(turn).map_err(not_taken)?;
        Ok(conn)
    }

    /// One try at the lock through `conn`: whether it was taken, `false`
    /// when another process holds it.
    fn begin(conn: &Connection) -> Result<bool, StoreError> {
        match conn.execute_batch("BEGIN EXCLUSIVE") {
            Ok(()) => Ok(true),
            Err(e) if held_by_another(&e) => Ok(false),
            Err(e) => Err(not_taken(e)),
        }
    }
}

/// Whether `e` says only that another connection holds the lock.
fn held_by_another(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// The lock could not be taken for a cause other than another holder.
fn not_taken(e: rusqlite::Error) -> StoreError {
    StoreError::Backend(format!(
        "the merge lock could not be taken, for a cause other than another merge holding it: {e}"
    ))
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;

/// The tests' one wait and its deadline, from the file every test tree
/// of the workspace takes in, so that both are stated once.
#[cfg(test)]
#[path = "../../ris/src/tests/until.rs"]
#[allow(dead_code)]
mod until;
