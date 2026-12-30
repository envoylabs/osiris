use ris_core::ids::ItemId;

use super::claim_printed;

/// A claim prints the line that says it claimed the item and then the
/// brief, and nothing after it where the record of what the brief showed
/// was written or was not due.
#[test]
fn a_claim_prints_its_line_and_then_the_brief() {
    assert_eq!(
        claim_printed(ItemId(7), "item:    I-7 A goal.", None),
        "claimed I-7\nitem:    I-7 A goal."
    );
}

/// Where the record that the brief showed changed cited code was not
/// written, a last line under the brief says so, with why, and that the
/// claim stands.
#[test]
fn a_claim_says_when_its_showing_of_changed_cited_code_was_not_recorded() {
    assert_eq!(
        claim_printed(
            ItemId(7),
            "item:    I-7 A goal.",
            Some("the log could not be written")
        ),
        "claimed I-7\nitem:    I-7 A goal.\n\
         not recorded: that this brief showed changed cited code (the log could not be \
         written); the claim stands, and `ris metrics` does not count it among claims shown \
         cited change"
    );
}
