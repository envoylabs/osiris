//! A superseded item in each output that shows one: it leaves
//! `ris ready` for good, `ris show` and `ris report` name what replaced
//! it, and what depended on it waits on the replacement.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId};

use super::ready_tests::ids;
use super::{ready, report, show};
use crate::project::Loaded;
use crate::written::{add, loaded, open, text};

/// I-1 superseded by I-2, with I-3 added depending on I-1.
fn superseded() -> Loaded {
    loaded([
        open("supersede"),
        add("the old goal", Tag::Open),
        add("the new goal", Tag::Open),
        Command::ItemAdd {
            tag: Tag::Open,
            goal: text("built on it"),
            checks: vec![],
            depends_on: vec![ItemId(1)],
            carries: vec![],
            reworks: ris_core::command::Rework::Unstated,
        },
        Command::Supersede {
            item: ItemId(1),
            by: ItemId(2),
            actor: Actor::Person,
        },
    ])
}

/// The text of `ris show <id>`, as the person reads it.
fn shown(l: &Loaded, id: &str) -> String {
    show(l, id, &Actor::Person)
        .expect("the id is in the log")
        .text
}

#[test]
fn ready_offers_the_replacement_and_neither_the_old_item_nor_its_dependent() {
    let said = ready(&superseded(), &Actor::Person).text;
    assert_eq!(ids(&said), ["I-2"], "{said}");
    assert!(!said.contains("the old goal"), "{said}");
}

#[test]
fn show_names_the_replacement_on_the_old_item_and_on_what_waits_for_it() {
    let l = superseded();
    let old = shown(&l, "I-1");
    assert!(old.contains("superseded by: I-2"), "{old}");
    let dependent = shown(&l, "I-3");
    assert!(dependent.contains("waiting on I-2"), "{dependent}");
}

#[test]
fn the_report_names_the_replacement_beside_the_old_item() {
    let said = report(&superseded()).text;
    assert!(said.contains("(by I-2)"), "{said}");
}
