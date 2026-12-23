//! The person's inbox lists the person actions still open, on a log the
//! test writes. How an action is shown in full is `ris show`'s, tested
//! in `show.rs`.

use ris_core::command::Tag;
use ris_core::ids::Actor;

use super::{Held, inbox};
use crate::style::Styling;
use crate::written::{action_done, add, after, loaded, open, raise_action};

/// An open action is listed for the person, in the text and as data;
/// once done it is not.
#[test]
fn the_person_s_inbox_lists_the_open_actions() {
    let l = loaded([
        open("actions"),
        add("the runner", Tag::Open),
        raise_action("add a builder seat", "ris status lists it", &[1], &[]),
    ]);
    let out = inbox(
        &l,
        &Actor::Person,
        false,
        Vec::new(),
        &Held::default(),
        Styling::PLAIN,
    );
    assert!(out.text.contains("1 action(s) for you"), "{}", out.text);
    assert!(out.text.contains("A-1 add a builder seat"), "{}", out.text);
    assert_eq!(out.json["actions"][0]["id"], "A-1");

    let l = after(l, [action_done(1, "rook added")]);
    let out = inbox(
        &l,
        &Actor::Person,
        false,
        Vec::new(),
        &Held::default(),
        Styling::PLAIN,
    );
    assert!(!out.text.contains("action(s) for you"), "{}", out.text);
    assert_eq!(out.json["actions"], serde_json::json!([]));
}
