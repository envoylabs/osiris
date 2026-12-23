//! `ris ready`: what each asker is shown, and in what order. A seat
//! sees the open phase's items alone; the person sees those first and
//! then the backlog.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId};

use super::ready;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, claim, depending, done, loaded, merge, open, retire_all, reworking, seat,
};

/// The id each line of `ris ready` opens with.
pub(super) fn ids(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

/// I-1 left unmerged by P-1, so in the backlog with no phase, and I-2
/// added in the open P-2.
fn carried_over() -> Loaded {
    loaded([
        open("first"),
        add("old work", Tag::Open),
        Command::PhaseClose,
        open("second"),
        add("this phase's work", Tag::Open),
    ])
}

#[test]
fn the_person_s_ready_puts_the_phase_s_own_items_before_the_backlog() {
    let text = ready(&carried_over(), &Actor::Person, Styling::PLAIN).text;
    assert_eq!(ids(&text), ["I-2", "I-1"], "{text}");
}

/// A seat is shown the backlog's item once the person has brought it
/// in, and the log that records the move still verifies.
#[test]
fn a_seat_s_ready_holds_the_open_phase_s_items_and_one_brought_into_it() {
    let heron = Actor::Agent(seat("heron"));
    let before = carried_over();
    let text = ready(&before, &heron, Styling::PLAIN).text;
    assert_eq!(ids(&text), ["I-2"], "{text}");

    let brought = after(
        before,
        [Command::BringIn {
            item: ItemId(1),
            actor: Actor::Person,
        }],
    );
    let text = ready(&brought, &heron, Styling::PLAIN).text;
    assert_eq!(ids(&text), ["I-1", "I-2"], "{text}");

    // The move as `ris log` prints it, and the checks of `ris verify`.
    let moved = serde_json::to_string(brought.log.last().unwrap()).unwrap();
    assert!(
        moved.contains("\"item_scoped\"") && moved.contains("\"I-1\"") && moved.contains("\"P-2\""),
        "{moved}"
    );
    assert!(ris_core::event::verify(&brought.log).is_ok());
    assert!(brought.state.check_index().is_ok());
}

/// Retired items are offered to no one; the item kept beside them is.
#[test]
fn a_retired_item_is_never_offered() {
    let l = loaded([
        open("retire"),
        add("base", Tag::Open),
        depending("built on base", Tag::Open, &[1]),
        add("kept", Tag::Open),
        retire_all(&[1, 2], "the client dropped it"),
    ]);
    for reader in [Actor::Person, Actor::Agent(seat("heron"))] {
        let text = ready(&l, &reader, Styling::PLAIN).text;
        assert_eq!(ids(&text), ["I-3"], "{text}");
    }
}

/// An item that reworks merged work is offered at once: the link holds
/// nothing back.
#[test]
fn an_item_that_reworks_merged_work_is_offered() {
    let l = loaded([
        open("rework"),
        add("first", Tag::Open),
        claim(1, "heron"),
        done(1, "heron"),
        merge(1),
        reworking("fix first", 1),
    ]);
    let text = ready(&l, &Actor::Agent(seat("heron")), Styling::PLAIN).text;
    assert_eq!(ids(&text), ["I-2"], "{text}");
}
