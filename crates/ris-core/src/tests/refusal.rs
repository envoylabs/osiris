//! The words of a refusal and the step it names next: what `ris` prints
//! when a command is refused. Which command is refused with which
//! refusal is tested where the command is applied (`command.rs`).

use super::*;

/// A claim of an item with no phase says where the item is, and its
/// next step names the command by which the person brings it in.
#[test]
fn a_claim_outside_the_open_phase_names_the_command_that_brings_the_item_in() {
    let refusal = Refusal::NotInOpenPhase {
        item: ItemId(1),
        phase: None,
    };
    assert_eq!(
        refusal.to_string(),
        "refused: I-1 has no phase, so is not in the open one"
    );
    let next = refusal.next_step();
    assert!(next.contains("`ris item bring-in I-1`"), "{next}");
}

/// A seat that supersedes an item is told that the person does.
#[test]
fn a_seat_that_supersedes_is_told_that_only_the_person_does() {
    assert_eq!(
        Refusal::SupersedeIsForThePerson(ItemId(1)).to_string(),
        "refused: only the person supersedes I-1"
    );
}
