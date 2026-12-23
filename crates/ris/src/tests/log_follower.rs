//! The follower of a document built from the log against a real store,
//! through the backlog's document: a project of the test's own, which a
//! second handle on the store changes as a command would. The time of
//! each look is given, so no test waits for a fixed time.

use std::path::{Path, PathBuf};

use ris_core::command::{Command, Tag};
use serde_json::Value;

use super::*;
use crate::schema;

/// A project in a directory of the test's own, named in its canonical
/// form. Not a git repository: the backlog asks nothing of git.
fn project(name: &str) -> PathBuf {
    let dir = crate::scratch::dir(&format!("log-follower-{name}"));
    Project::init(&dir, false).unwrap();
    dir
}

/// The backlog's follower of the project at `root`.
fn follower(root: &Path) -> Follower<schema::Backlog> {
    crate::backlog::follower(Project::open(root).unwrap())
}

/// Add an item with no phase, through a handle of its own on the store.
fn add_item(root: &Path, goal: &str) {
    let p = Project::open(root).unwrap();
    let goal = p.text("goal", goal).unwrap();
    p.run(
        &crate::project::Appended::none(),
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::None,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    )
    .unwrap();
}

/// The document the window hands the page, as JSON.
fn handed(latest: &Latest<schema::Backlog>) -> Value {
    serde_json::from_str(&latest.get()).expect("a document")
}

/// The ids of the items a document lists.
fn listed(doc: &Value) -> Vec<String> {
    doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

fn second(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn the_document_is_built_again_when_the_log_moves_or_it_is_stale() {
    let at = |len| (len, Hash::ZERO);
    assert!(due(None, &at(4), second(0)), "the first look builds");
    assert!(!due(Some(&at(4)), &at(4), second(1)));
    assert!(due(Some(&at(4)), &at(5), second(1)));
    assert!(due(Some(&at(4)), &at(4), STALE));
}

#[test]
fn a_change_in_the_log_reaches_what_the_window_hands_the_page() {
    let root = project("change");
    let follower = follower(&root);
    let latest = follower.latest();
    let t = Moment::now();

    // The first look builds the document: nothing waits yet.
    let (follower, built) = follower.looked(t);
    assert!(built.unwrap());
    let doc = handed(&latest);
    assert_eq!(listed(&doc), Vec::<String>::new());
    assert_eq!(doc["line"], "no items with no phase open");
    assert_eq!(doc["built_at"], t.wall);
    assert_eq!(
        doc["stale_after_seconds"],
        crate::progress::STALE_AFTER.as_secs()
    );

    // Nothing has moved: nothing is built.
    let (follower, built) = follower.looked(t + second(1));
    assert!(!built.unwrap());

    // An item is added: the next look builds, and the window hands it on.
    add_item(&root, "Later work.");
    let (follower, built) = follower.looked(t + second(2));
    assert!(built.unwrap());
    assert_eq!(listed(&handed(&latest)), ["I-1"]);
    let (follower, built) = follower.looked(t + second(3));
    assert!(!built.unwrap());

    // Left alone for long enough, it is built again all the same, so
    // its age says the window still follows.
    let (_, built) = follower.looked(t + second(3) + STALE);
    assert!(built.unwrap());
    assert_eq!(handed(&latest)["built_at"], (t + second(3) + STALE).wall);
}

/// A store whose log no longer verifies, through a handle of its own:
/// an event appended in the right place in the chain, with a hash that
/// is not its own. Every load fails from here.
fn break_the_log(root: &Path) {
    use ris_core::store::Store;
    let path = root.join(crate::project::DIR).join("store.sqlite");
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

#[test]
fn a_look_that_fails_leaves_the_document_as_it_was_and_names_why() {
    let root = project("failing");
    add_item(&root, "Later work.");
    let follower = follower(&root);
    let latest = follower.latest();
    let t = Moment::now();
    let (follower, looked) = follower.looked(t);
    assert!(looked.unwrap());
    let built = handed(&latest);
    assert_eq!(built["look_error"], Value::Null);

    break_the_log(&root);
    let why = follower.looked(t + second(1)).1.unwrap_err().to_string();
    let now = handed(&latest);
    assert_eq!(now["look_error"], why.as_str());
    // The rest is the document built before, built_at and all.
    let rest = crate::page_stand_in::with(&now, "look_error", Value::Null);
    assert_eq!(rest, built);
}

/// A first look that fails still hands the page a document, the one
/// for a log that could not be read, that says why.
#[test]
fn a_first_look_that_fails_hands_on_why() {
    let root = project("first");
    add_item(&root, "Later work.");
    let follower = follower(&root);
    let latest = follower.latest();
    break_the_log(&root);
    let why = follower.looked(Moment::now()).1.unwrap_err().to_string();
    let doc = handed(&latest);
    assert_eq!(doc["look_error"], why.as_str());
    assert_eq!(listed(&doc), Vec::<String>::new());
    assert_eq!(
        doc["line"],
        "the items outside the open phase could not be read"
    );
}
