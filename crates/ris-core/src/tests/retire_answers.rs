//! The commands that answer a request to retire an item, as `ris`
//! accepts them, and the refusals that give them.

use super::{refuse, retire};
use crate::ids::ItemId;
use crate::refusal::Refusal;

/// Each command carries the item and the reason it requires.
#[test]
fn each_answer_carries_its_item_and_a_place_for_the_reason() {
    assert_eq!(retire(ItemId(7)), "ris item retire I-7 --reason \"<why>\"");
    assert_eq!(
        refuse(ItemId(7)),
        "ris item retire-request I-7 --refuse --reason \"<why>\""
    );
    assert_eq!(
        retire("<item>"),
        "ris item retire <item> --reason \"<why>\""
    );
}

/// The refusals that send a reader to an answering command give it as it
/// is stated here, so the two cannot differ.
#[test]
fn the_refusals_give_the_answers_as_they_are_stated_once() {
    let item = ItemId(7);
    let persons = Refusal::RetireRefuseIsForThePerson(item).next_step();
    assert!(
        persons.contains(&format!("`{}`", retire(item))),
        "{persons}"
    );
    assert!(
        persons.contains(&format!("`{}`", refuse(item))),
        "{persons}"
    );
    let seats = Refusal::RetireRequestIsForASeat(item).next_step();
    assert!(seats.contains(&format!("`{}`", retire(item))), "{seats}");
}
