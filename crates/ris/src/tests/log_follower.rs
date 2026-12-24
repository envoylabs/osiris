//! The follower of a document built from the log against a real store,
//! through the backlog's document: a project of the test's own, which a
//! second handle on the store changes as a command would. The time of
//! each look is given, so no test waits for a fixed time.

use crate::log_fixture::{add_item, break_the_log, handed, project};
use crate::progress::{STALE, due};
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::*;
use crate::schema;

/// The backlog's follower of the project at `root`.
fn follower(root: &Path) -> Follower<schema::Backlog> {
    crate::backlog::follower(Project::open(root).unwrap())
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

#[test]
fn the_document_is_built_again_when_the_log_moves_or_it_is_stale() {
    let at = |len| (len, Hash::ZERO);
    assert!(
        due(None, &at(4), Duration::from_secs(0)),
        "the first look builds"
    );
    assert!(!due(Some(&at(4)), &at(4), Duration::from_secs(1)));
    assert!(due(Some(&at(4)), &at(5), Duration::from_secs(1)));
    assert!(due(Some(&at(4)), &at(4), STALE));
}

#[test]
fn a_change_in_the_log_reaches_what_the_window_hands_the_page() {
    let root = project("log-follower-change");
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
    let (follower, built) = follower.looked(t + Duration::from_secs(1));
    assert!(!built.unwrap());

    // An item is added: the next look builds, and the window hands it on.
    add_item(&root, "Later work.");
    let (follower, built) = follower.looked(t + Duration::from_secs(2));
    assert!(built.unwrap());
    assert_eq!(listed(&handed(&latest)), ["I-1"]);
    let (follower, built) = follower.looked(t + Duration::from_secs(3));
    assert!(!built.unwrap());

    // Left alone for long enough, it is built again all the same, so
    // its age says the window still follows.
    let (_, built) = follower.looked(t + Duration::from_secs(3) + STALE);
    assert!(built.unwrap());
    assert_eq!(
        handed(&latest)["built_at"],
        (t + Duration::from_secs(3) + STALE).wall
    );
}

#[test]
fn a_look_that_fails_leaves_the_document_as_it_was_and_names_why() {
    let root = project("log-follower-failing");
    add_item(&root, "Later work.");
    let follower = follower(&root);
    let latest = follower.latest();
    let t = Moment::now();
    let (follower, looked) = follower.looked(t);
    assert!(looked.unwrap());
    let built = handed(&latest);
    assert_eq!(built["look_error"], Value::Null);

    break_the_log(&root);
    let why = follower
        .looked(t + Duration::from_secs(1))
        .1
        .unwrap_err()
        .to_string();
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
    let root = project("log-follower-first");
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
