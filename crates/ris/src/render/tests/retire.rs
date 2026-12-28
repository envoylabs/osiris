//! What `ris item retire` and `ris item retire-request` print of what
//! they did: the commands that answer a request as `ris` accepts them,
//! and what is said of a seat whose claim a retire ended.

use ris_core::ids::{AgentName, ItemId};

use super::{answers_to_any, asked, claim_ended, refused};

fn heron() -> AgentName {
    AgentName("heron".to_owned())
}

/// A seat that asked reads both commands that answer, each with the
/// reason it requires and the item put in.
#[test]
fn a_request_made_gives_both_answering_commands_with_their_reason() {
    assert_eq!(
        asked(ItemId(4)),
        "asked the person to retire I-4; it is set aside until they answer \
         (`ris item retire I-4 --reason \"<why>\"` retires it; \
         `ris item retire-request I-4 --refuse --reason \"<why>\"` returns it to ready \
         and tells the seat)"
    );
}

/// The commands a request made gives are the ones stated once for every
/// view, and no place for the item is left in them.
#[test]
fn a_request_made_gives_the_answers_every_view_gives() {
    let line = asked(ItemId(4));
    assert!(
        line.contains(&answers_to_any().replace("<item>", "I-4")),
        "{line}"
    );
    assert!(!line.contains("<item>"), "{line}");
}

/// A refusal says whose request it was and the state the item is left in.
#[test]
fn a_request_refused_says_whose_it_was_and_where_the_item_stands() {
    assert_eq!(
        refused(&heron(), ItemId(4), "ready"),
        "refused heron's request to retire I-4, and sent it the reason; I-4 is ready"
    );
}

/// A seat whose claim a retire ended is said to be told, or, where the
/// handoff was not sent, why not and the command that sends one.
#[test]
fn a_claim_a_retire_ended_says_whether_its_seat_was_told() {
    assert_eq!(
        claim_ended(&heron(), ItemId(4), Ok(())),
        "  heron held I-4: told by a handoff that its claim ended"
    );
    assert_eq!(
        claim_ended(&heron(), ItemId(4), Err("the store is locked".to_owned())),
        "  heron held I-4, and the handoff telling it so was not sent (the store is locked)\n  \
         next: `ris send heron --kind handoff --about I-4 \"...\"`"
    );
}
