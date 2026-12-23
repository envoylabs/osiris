//! Store and document fixtures for tests that follow the log.

use crate::progress::{Followed, Latest};
use crate::project::{DIR, Project, STORE_FILE, writes};
use ris_core::command::Tag;
use ris_core::ids::Hash;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(crate) fn project(name: &str) -> PathBuf {
    let dir = crate::scratch::dir(name);
    writes::init(&dir);
    dir
}

pub(crate) fn add_item(root: &Path, goal: &str) {
    writes::add_for(&Project::open(root).unwrap(), goal, Tag::None);
}

/// The document the window hands the page, as JSON.
pub(crate) fn handed<D: Followed>(latest: &Latest<D>) -> Value {
    serde_json::from_str(&latest.get()).expect("a document")
}

/// A store whose log no longer verifies, through a handle of its own:
/// an event appended in the right place in the chain, with a hash that
/// is not its own. Every load fails from here.
pub(crate) fn break_the_log(root: &Path) {
    use ris_core::store::Store;
    let path = root.join(DIR).join(STORE_FILE);
    let store = ris_store_sqlite::SqliteStore::open(&path).unwrap();
    let last = store.read_all().unwrap().pop().expect("an event");
    let bad = ris_core::event::Event {
        seq: last.seq + 1,
        prev: last.hash,
        hash: Hash::ZERO,
        ..last
    };
    store.append(&[bad]).unwrap();
}
