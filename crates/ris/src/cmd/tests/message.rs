use std::collections::BTreeMap;

use ris_core::ids::ItemId;

use super::committed;

#[test]
fn a_done_item_is_committed_when_a_commit_s_trailer_names_it() {
    let done = [ItemId(1), ItemId(2)];
    let messages = ["feat: one\n\nItem: I-1\nAgent: rook\n"];
    assert_eq!(
        committed(&done, &messages, true),
        BTreeMap::from([(ItemId(1), true), (ItemId(2), false)])
    );
    // No commit since the phase branch: none is committed.
    assert_eq!(
        committed(&done, &[], true),
        BTreeMap::from([(ItemId(1), false), (ItemId(2), false)])
    );
    // An item named only in the message's text is not its trailer.
    let in_text = ["fix: as I-2 asked\n\nItem: I-1\n"];
    assert!(!committed(&[ItemId(2)], &in_text, true)[&ItemId(2)]);
}

#[test]
fn with_trailers_off_any_commit_on_the_branch_is_the_item_s() {
    let done = [ItemId(3)];
    assert_eq!(
        committed(&done, &["the project's own message"], false),
        BTreeMap::from([(ItemId(3), true)])
    );
    assert_eq!(
        committed(&done, &[], false),
        BTreeMap::from([(ItemId(3), false)])
    );
}
