//! Whether the person's review of the open phase stands at the tip of
//! its work, and what the close says where it does not, on logs the test
//! writes. The tip is what git was read to say, given as a plain value.

use ris_core::command::Command;
use ris_core::ids::{Actor, CommitHash, PhaseId};

use super::*;
use crate::written::{loaded, open};

fn at(tip: &str) -> CommitHash {
    CommitHash(format!("{tip:0<40}"))
}

fn reviewed(tip: &str) -> Command {
    Command::PhaseReview {
        by: Actor::Person,
        tip: Some(at(tip)),
    }
}

const P1: PhaseId = PhaseId(1);

#[test]
fn the_close_names_a_phase_never_reviewed_the_review_and_the_way_to_close_without() {
    let l = loaded([open("review it")]);
    let why = unreviewed(&l, P1, Some(&at("tip"))).expect("never reviewed");
    assert!(
        why.starts_with("refused: P-1 has not been reviewed: its change set is closed unread"),
        "{why}"
    );
    assert!(why.contains("`ris phase review`"), "{why}");
    assert!(
        why.contains("`ris phase close --unreviewed` closes it without one"),
        "{why}"
    );
    assert!(!stands(&l, Some(&at("tip"))));
}

#[test]
fn the_review_names_the_branch_to_push_where_the_server_makes_the_closing_merge() {
    let left = next(P1, Some("phase/P-1"), "main");
    assert!(
        left.starts_with(
            "\n  next: push phase/P-1, have it merged into main on the git server, pull main, \
             then `ris phase close`, which closes P-1 once its work is on main"
        ),
        "{left}"
    );
    let here = next(P1, None, "main");
    assert!(here.starts_with("\n  next: `ris phase close`;"), "{here}");
    assert!(!here.contains("push"), "{here}");
}

#[test]
fn a_review_stands_at_the_tip_it_was_made_at_and_not_once_the_work_has_moved() {
    let l = crate::written::after(loaded([open("review it")]), [reviewed("first")]);
    assert_eq!(unreviewed(&l, P1, Some(&at("first"))), None);
    assert!(stands(&l, Some(&at("first"))));

    // A merge, or a commit by hand, moves the tip: the review was of
    // another, and the close says at which.
    let why = unreviewed(&l, P1, Some(&at("moved"))).expect("moved on");
    assert!(
        why.starts_with(&format!(
            "refused: P-1 was reviewed at {}, and its work has moved since",
            &at("first").0[..12]
        )),
        "{why}"
    );
    assert!(why.contains("`ris phase review` reviews it again"), "{why}");
    assert!(!stands(&l, Some(&at("moved"))));

    // Reviewed again at the new tip, it stands again.
    let l = crate::written::after(l, [reviewed("moved")]);
    assert!(stands(&l, Some(&at("moved"))));
}
