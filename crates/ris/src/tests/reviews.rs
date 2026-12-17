use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::ReviewKind;

use super::*;

fn standing_of(
    kind: ReviewKind,
    done: Option<(&str, &str, u32)>,
    skipped: bool,
) -> schema::KindReview {
    schema::KindReview {
        kind,
        skill: skill(kind).to_owned(),
        done: done.is_some(),
        seat: done.map(|(seat, _, _)| seat.to_owned()),
        tip: done.map(|(_, tip, _)| tip.to_owned()),
        merged_since: done.map(|(_, _, n)| n),
        skipped,
    }
}

#[test]
fn the_flags_of_a_close_skip_each_kind_or_all_three() {
    assert!(skipped(false, [false, false, false]).is_empty());
    assert_eq!(
        skipped(false, [false, true, false]),
        vec![ReviewKind::Simplify]
    );
    assert_eq!(
        skipped(false, [true, false, true]),
        vec![ReviewKind::Code, ReviewKind::Security]
    );
    assert_eq!(skipped(true, [false, false, false]), ReviewKind::ALL);
}

#[test]
fn a_close_names_the_kinds_it_went_without_and_says_nothing_of_none() {
    assert_eq!(closed_without(&[]), "");
    assert_eq!(
        closed_without(&[ReviewKind::Code, ReviewKind::Security]),
        "\nclosed without, as its flags said: code review, security review; \
         the checks ran all the same"
    );
}

#[test]
fn every_kind_has_its_own_skill_word_and_flag() {
    let distinct = |of: fn(ReviewKind) -> &'static str| {
        ReviewKind::ALL
            .into_iter()
            .map(of)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert_eq!(distinct(skill), 3);
    assert_eq!(distinct(said), 3);
    assert_eq!(distinct(skip_flag), 3);
    // Each skill named is one osiris ships.
    for kind in ReviewKind::ALL {
        assert!(
            crate::skills::named(skill(kind)).is_some(),
            "{} is not a shipped skill",
            skill(kind)
        );
    }
}

#[test]
fn a_refusal_names_the_kinds_missing_their_flags_and_the_auditor() {
    let said = refusal(
        PhaseId(4),
        &[ReviewKind::Code, ReviewKind::Security],
        &["wren"],
    );
    assert!(said.starts_with("refused: P-4 has had no code review, no security review"));
    assert!(said.contains("`ris up wren` starts the auditor"));
    assert!(said.contains("`ris phase close --skip-code-review --skip-security-review`"));
    assert!(said.contains("--skip-reviews for all reviews and the spot check"));
    assert!(!said.contains("simplify"));

    let none = refusal(PhaseId(4), &[ReviewKind::Simplify], &[]);
    assert!(none.contains("the project has no auditor seat"));
    assert!(none.contains("`ris seat add <name> --role auditor`"));
}

#[test]
fn a_line_says_who_did_a_kind_where_and_what_merged_since() {
    let standing = [
        standing_of(
            ReviewKind::Code,
            Some(("wren", "0123456789abcdef", 0)),
            false,
        ),
        standing_of(
            ReviewKind::Simplify,
            Some(("wren", "fedcba9876543210", 2)),
            false,
        ),
        standing_of(ReviewKind::Security, None, false),
    ];
    assert_eq!(
        lines(&standing),
        vec![
            "code review: done by wren at 0123456789ab",
            "simplify pass: done by wren at fedcba987654; 2 item(s) merged since",
            "security review: not done",
        ]
    );
    assert_eq!(
        line(&standing),
        "reviews: code review: done by wren at 0123456789ab; \
         simplify pass: done by wren at fedcba987654; 2 item(s) merged since; \
         security review: not done"
    );
    assert_eq!(
        lines(&[standing_of(ReviewKind::Security, None, true)]),
        vec!["security review: skipped at the close"]
    );
}

#[test]
fn the_block_lists_the_items_the_reviews_raised_and_where_each_stands() {
    let standing = [standing_of(
        ReviewKind::Code,
        Some(("wren", "ab", 1)),
        false,
    )];
    assert_eq!(
        block(&standing, &[]),
        "the reviews of the phase's change set:\n  \
         code review: done by wren at ab; 1 item(s) merged since\n  \
         they raised no items"
    );
    let raised = [
        schema::RaisedByReview {
            item: ItemId(7),
            kinds: vec![ReviewKind::Code, ReviewKind::Security],
            state: "merged".into(),
            phase: Some(PhaseId(2)),
        },
        schema::RaisedByReview {
            item: ItemId(9),
            kinds: vec![ReviewKind::Simplify],
            state: "ready".into(),
            phase: None,
        },
    ];
    assert_eq!(
        block(&standing, &raised),
        "the reviews of the phase's change set:\n  \
         code review: done by wren at ab; 1 item(s) merged since\n  \
         the items they raised:\n    \
         I-7 merged, in P-2: raised by the code review, security review\n    \
         I-9 ready, in the backlog: raised by the simplify pass"
    );
}

#[test]
fn an_auditor_is_told_the_skill_and_the_command_for_each_kind_due() {
    assert!(due_lines(&[]).is_empty());
    assert_eq!(
        due_lines(&[ReviewKind::Security]),
        vec![
            "security review of the phase's whole change set: `ris skill osiris-security` \
             says how, `ris audit --review security` records it"
        ]
    );
}
