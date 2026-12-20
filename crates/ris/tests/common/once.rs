//! What a test program makes once for each key and shares with every
//! thread that asks for it: the first run of a program
//! ([`super::first_run`]), a project built for several tests
//! ([`super::Build`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Values made once for each key, the first time any thread asks for
/// that key; every thread that asks for it, then or later, waits for that
/// one making and gets its value. Its user declares it as a static.
pub struct Keyed<K, V> {
    // Mutable by interface: `#[test]` functions take no argument, so what
    // the tests of one program share is reached through a static, and a
    // static filled the first time a test asks is filled through a lock.
    cells: Mutex<BTreeMap<K, Arc<OnceLock<V>>>>,
}

impl<K: Ord + Clone, V: Clone> Keyed<K, V> {
    pub const fn new() -> Self {
        Self {
            // Mutable by interface: `#[test]` functions take no argument;
            // this is the lock the field holds.
            cells: Mutex::new(BTreeMap::new()),
        }
    }

    /// The value for `key`, made by `make` where no thread has asked for
    /// it before. The map is held only to find the key's cell, so the
    /// makings of different keys run at once.
    pub fn get(&self, key: &K, make: impl FnOnce() -> V) -> V {
        let cell = self
            .cells
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key.clone())
            .or_default()
            .clone();
        cell.get_or_init(make).clone()
    }
}
