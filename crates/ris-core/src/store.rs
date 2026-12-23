//! The `Store` port: where the event log lives.
//!
//! The log is the source of truth and the store is append-only. An
//! append is conditional on the head: the caller folded the log to some
//! `(len, head)`, applied a command, and sealed events that follow that
//! head. If another writer got there first the append is refused with
//! [`StoreError::Conflict`], and the caller reloads, re-applies and
//! tries again. That is how two processes claiming one item resolve to
//! exactly one success, with no coordinator.
//!
//! Views are the fold of the log, computed on read. At a few events a
//! second from five agents a log of thousands of events folds in
//! milliseconds; materialised views arrive with the daemon if they are
//! ever needed.

use crate::event::{ChainError, Event};
use crate::ids::Hash;
use crate::state::{FoldError, State};

/// Why the store could not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq, derive_more::Display)]
pub enum StoreError {
    /// The events do not follow the stored head. Reload and retry.
    #[display("the log moved on (now {len} events); reload and retry")]
    Conflict {
        /// The store's length when the append was refused.
        len: u64,
        head: Hash,
    },
    /// The stored log does not verify. Nothing is appended to a log in
    /// this condition.
    #[display("the log does not verify: {_0}")]
    Corrupt(ChainError),
    /// The stored log verifies but refers to things it never created.
    #[display("the log is inconsistent: {_0}")]
    Inconsistent(FoldError),
    /// The engine failed: I/O, locking, a schema this build cannot read.
    #[display("store: {_0}")]
    Backend(String),
    /// Event `seq` is of a kind this build does not know
    /// ([`crate::event::known_kind`]): a newer build wrote it.
    #[display(
        "event {seq} of the log is of a kind this ris does not know (`{kind}`): a newer ris wrote it"
    )]
    UnknownKind { seq: u64, kind: String },
}

impl std::error::Error for StoreError {}

impl From<ChainError> for StoreError {
    fn from(e: ChainError) -> Self {
        Self::Corrupt(e)
    }
}

impl From<FoldError> for StoreError {
    fn from(e: FoldError) -> Self {
        Self::Inconsistent(e)
    }
}

/// The port. One implementation per engine; the core knows none of them.
pub trait Store {
    /// Append `events` atomically. They must be contiguous, start at
    /// `len + 1`, and the first must link to the stored head; otherwise
    /// [`StoreError::Conflict`]. An empty append is a no-op. The store
    /// is taken shared: what changes is the engine's, behind it.
    fn append(&self, events: &[Event]) -> Result<(), StoreError>;

    /// Every event with `seq >= from`, in order.
    fn read_from(&self, from: u64) -> Result<Vec<Event>, StoreError>;

    /// The stored length and head hash, `(0, Hash::ZERO)` when empty.
    fn head(&self) -> Result<(u64, Hash), StoreError>;

    /// The whole log.
    fn read_all(&self) -> Result<Vec<Event>, StoreError> {
        self.read_from(1)
    }

    /// Verify the whole log and fold it. The state the next command is
    /// applied to.
    fn load(&self) -> Result<State, StoreError> {
        let log = self.read_all()?;
        crate::event::verify(&log)?;
        Ok(State::fold(&log)?)
    }
}

/// Check that `events` could follow `(len, head)`: the pure part of an
/// append's precondition, for adapters to call inside their transaction.
pub fn check_follows(len: u64, head: Hash, events: &[Event]) -> Result<(), StoreError> {
    // Each event follows the one before it, and the first follows the head.
    let prevs = std::iter::once(head).chain(events.iter().map(|e| e.hash));
    let follows = events
        .iter()
        .zip(prevs)
        .enumerate()
        .all(|(i, (e, prev))| e.seq == len + 1 + i as u64 && e.prev == prev);
    if follows {
        Ok(())
    } else {
        Err(StoreError::Conflict { len, head })
    }
}
