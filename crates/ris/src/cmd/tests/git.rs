//! What is said of git where it is asked to commit and cannot. No
//! process runs.

use super::no_identity;

/// A commit git cannot make for want of an identity is said to be that,
/// with the commands that set one, and never as a conflict.
#[test]
fn no_identity_says_what_is_missing_and_how_to_set_it() {
    let said = no_identity("the closing merge of phase/P-1 into main");
    assert!(
        said.starts_with(
            "git has no identity to commit with here, and the closing merge of phase/P-1 into \
             main makes a commit\n  next: "
        ),
        "{said}"
    );
    assert!(said.contains("git config user.name"), "{said}");
    assert!(said.contains("git config user.email"), "{said}");
    assert!(!said.contains("conflict"), "{said}");
}
