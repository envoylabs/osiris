use ris_core::command::{Command, Tag};
use ris_core::ids::{CommitHash, ItemId, PhaseId};
use ris_core::primitives::ReviewKind;

use super::*;
use crate::config::SpotScope;
use crate::written::{add, after, claim, done, loaded_with, open, seat, wanting};

/// heron claims I-<item> and its hand-over lands at the commit `at`.
fn merged(item: u32, at: &str) -> [Command; 3] {
    [
        claim(item, "heron"),
        done(item, "heron"),
        Command::Merge {
            item: ItemId(item),
            commit: CommitHash(at.to_owned()),
            lines: None,
        },
    ]
}

/// wren records a review of `kind` at `tip`, citing the items it raised.
fn recorded(kind: ReviewKind, tip: &str, raised: &[u32]) -> Command {
    Command::RecordReview {
        by: seat("wren"),
        kind,
        tip: Some(CommitHash(tip.to_owned())),
        raised: raised.iter().copied().map(ItemId).collect(),
    }
}

/// P-1 open with `items` items, the first merged at c1, in a project
/// whose spot check has `scope`.
fn phase_with(scope: SpotScope, items: u32) -> Loaded {
    loaded_with(
        scope,
        std::iter::once(open("review it"))
            .chain((1..=items).map(|n| add(&format!("item {n}"), Tag::Open)))
            .chain(merged(1, "c1")),
    )
}

const P1: PhaseId = PhaseId(1);

#[test]
fn a_close_is_refused_while_a_kind_is_missing_and_goes_without_only_those_skipped() {
    let auditors = ["wren"];
    let close = |l: &Loaded, skip: &[ReviewKind], skip_spot: bool| {
        for_close(l, P1, skip, skip_spot, &auditors)
    };
    let l = phase_with(SpotScope::Codebase, 1);

    // None recorded: the refusal lists the three and the spot check,
    // each with its flag, and the auditor that does them.
    let why = close(&l, &[], false).unwrap_err();
    assert!(
        why.starts_with(
            "refused: P-1 has had no code review, no simplify pass, no security review, \
             no spot check"
        ),
        "{why}"
    );
    assert!(why.contains("`ris up wren` starts the auditor"), "{why}");
    assert!(
        why.contains(
            "`ris phase close --skip-code-review --skip-simplify --skip-security-review \
             --skip-spot-check`"
        ),
        "{why}"
    );

    // With two done, only the simplify pass and the spot check remain.
    let l = after(
        l,
        [
            recorded(ReviewKind::Code, "c1", &[]),
            recorded(ReviewKind::Security, "c1", &[]),
        ],
    );
    let why = close(&l, &[], false).unwrap_err();
    assert!(
        why.contains("P-1 has had no simplify pass, no spot check"),
        "{why}"
    );
    assert!(
        why.contains("`ris phase close --skip-simplify --skip-spot-check`"),
        "{why}"
    );
    assert!(!why.contains("--skip-code-review"), "{why}");

    // A flag for another kind does not stand in for the one missing, and
    // skipping simplify still asks for the spot check.
    assert!(close(&l, &[ReviewKind::Security], false).is_err());
    let why = close(&l, &[ReviewKind::Simplify], false).unwrap_err();
    assert!(why.contains("P-1 has had no spot check"), "{why}");

    // Skipping both goes without exactly the two missing: a kind that was
    // done and is skipped as well is not gone without.
    assert_eq!(
        close(&l, &[ReviewKind::Simplify, ReviewKind::Security], true),
        Ok(vec![ReviewKind::Simplify, ReviewKind::SpotCheck])
    );
    // --skip-reviews with nothing recorded goes without all four.
    assert_eq!(
        close(&phase_with(SpotScope::Codebase, 1), &ReviewKind::ALL, true),
        Ok(vec![
            ReviewKind::Code,
            ReviewKind::Simplify,
            ReviewKind::Security,
            ReviewKind::SpotCheck
        ])
    );
}

#[test]
fn with_the_three_recorded_and_the_spot_check_off_a_close_goes_without_none() {
    let l = after(
        phase_with(SpotScope::Off, 1),
        ReviewKind::ALL.map(|kind| recorded(kind, "c1", &[])),
    );
    assert_eq!(for_close(&l, P1, &[], false, &[]), Ok(Vec::new()));
}

#[test]
fn the_spot_check_row_is_off_only_where_the_configuration_turns_it_off() {
    assert!(spot_check(&phase_with(SpotScope::Off, 1), P1).off);
    assert!(!spot_check(&phase_with(SpotScope::Codebase, 1), P1).off);
    assert!(!spot_check(&phase_with(SpotScope::Changeset, 1), P1).off);
}

#[test]
fn a_review_stays_when_items_merge_after_it_and_says_how_many_did() {
    let l = after(
        phase_with(SpotScope::Off, 2),
        std::iter::once(recorded(ReviewKind::Code, "c1", &[])).chain(merged(2, "c2")),
    );
    let standing = standing(&l, P1);
    assert_eq!(standing[0].kind, ReviewKind::Code);
    assert!(standing[0].done);
    assert_eq!(standing[0].seat.as_deref(), Some("wren"));
    assert_eq!(standing[0].tip.as_deref(), Some("c1"));
    assert_eq!(standing[0].merged_since, Some(1));
    assert_eq!(standing[0].skill, "osiris-review");
    assert!(!standing[1].done);
    assert_eq!(standing[1].merged_since, None);
    assert_eq!(
        line(&standing),
        "reviews: code review: done by wren at c1; 1 item(s) merged since; \
         simplify pass: not done; security review: not done"
    );

    // Recorded again, the later stands beside the earlier and is the one
    // read.
    let again = after(l, [recorded(ReviewKind::Code, "c2", &[])]);
    let code = &standing_of_kind(&again, ReviewKind::Code);
    assert_eq!(code.tip.as_deref(), Some("c2"));
    assert_eq!(code.merged_since, Some(0));
}

fn standing_of_kind(l: &Loaded, kind: ReviewKind) -> schema::KindReview {
    standing(l, P1)
        .into_iter()
        .find(|r| r.kind == kind)
        .expect("each kind stands")
}

#[test]
fn the_kinds_are_due_once_every_item_has_merged_and_an_item_they_raised_asks_for_none_again() {
    // One of two items merged: none is due yet.
    let l = phase_with(SpotScope::Off, 2);
    assert!(due(&l).is_empty());

    // Both merged, the code review done: the other two are due.
    let l = after(
        l,
        std::iter::once(recorded(ReviewKind::Code, "c1", &[])).chain(merged(2, "c2")),
    );
    assert_eq!(due(&l), vec![ReviewKind::Simplify, ReviewKind::Security]);

    // The simplify pass raises I-3, and is recorded citing it; the item
    // merges after its kind was recorded and asks for no kind again.
    let l = after(
        l,
        [
            add("simpler", Tag::Open),
            recorded(ReviewKind::Simplify, "c2", &[3]),
            recorded(ReviewKind::Security, "c2", &[]),
        ]
        .into_iter()
        .chain(merged(3, "c3")),
    );
    assert!(due(&l).is_empty());
    let raised = raised(&l, P1);
    assert_eq!(raised.len(), 1);
    assert_eq!(raised[0].item, ItemId(3));
    assert_eq!(raised[0].kinds, vec![ReviewKind::Simplify]);
    assert_eq!(raised[0].state, "merged");
    assert_eq!(raised[0].phase, Some(P1));
    assert_eq!(
        raised_lines(&raised),
        vec!["I-3 merged, in P-1: raised by the simplify pass"]
    );
    let merged_since: Vec<_> = standing(&l, P1)
        .iter()
        .map(|r| (r.kind, r.merged_since))
        .collect();
    assert_eq!(
        merged_since,
        vec![
            (ReviewKind::Code, Some(2)),
            (ReviewKind::Simplify, Some(1)),
            (ReviewKind::Security, Some(1)),
        ]
    );
}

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
        off: false,
        off_from: schema::OffFrom::Configuration,
    }
}

#[test]
fn a_project_that_sets_no_reviews_asks_for_all_three() {
    // A log loaded with no `wanting`, as a project whose configuration
    // has no `reviews` line loads it (`config::default_reviews`).
    let l = phase_with(SpotScope::Off, 1);
    assert_eq!(l.reviews, crate::config::default_reviews());
    assert_eq!(l.reviews, ReviewKind::ALL);
    assert_eq!(missing(&l, P1), ReviewKind::ALL);
    assert_eq!(due(&l), ReviewKind::ALL);
    let why = for_close(&l, P1, &[], false, &[]).unwrap_err();
    assert!(
        why.starts_with(
            "refused: P-1 has had no code review, no simplify pass, no security review\n"
        ),
        "{why}"
    );
    assert!(standing(&l, P1).iter().all(|r| !r.off));
}

#[test]
fn a_kind_the_configuration_turns_off_is_neither_due_nor_asked_and_the_others_are() {
    let wanted = vec![ReviewKind::Code, ReviewKind::Security];
    let l = wanting(phase_with(SpotScope::Off, 1), wanted.clone());
    assert_eq!(missing(&l, P1), wanted);
    assert_eq!(due(&l), wanted);

    // The close asks for the two that are on, not the one turned off.
    let why = for_close(&l, P1, &[], false, &[]).unwrap_err();
    assert!(
        why.starts_with("refused: P-1 has had no code review, no security review\n"),
        "{why}"
    );
    assert!(!why.contains("simplify"), "{why}");

    // A kind that is on is still skipped by its flag for one close, and
    // the one turned off is not recorded as gone without.
    let l = after(l, [recorded(ReviewKind::Code, "c1", &[])]);
    assert_eq!(due(&l), vec![ReviewKind::Security]);
    assert!(for_close(&l, P1, &[], false, &[]).is_err());
    assert_eq!(
        for_close(&l, P1, &[ReviewKind::Security], false, &[]),
        Ok(vec![ReviewKind::Security])
    );
    // --skip-reviews goes without the one on and missing alone.
    assert_eq!(
        for_close(&l, P1, &ReviewKind::ALL, false, &[]),
        Ok(vec![ReviewKind::Security])
    );

    // With the two on recorded, nothing is due and the close asks for none.
    let l = after(l, [recorded(ReviewKind::Security, "c1", &[])]);
    assert!(due(&l).is_empty());
    assert_eq!(for_close(&l, P1, &[], false, &[]), Ok(Vec::new()));

    // `ris status`, `ris summary` and `ris phase review` say it is turned
    // off, not missing.
    let standing = standing(&l, P1);
    assert_eq!(
        standing.iter().map(|r| (r.kind, r.off)).collect::<Vec<_>>(),
        vec![
            (ReviewKind::Code, false),
            (ReviewKind::Simplify, true),
            (ReviewKind::Security, false),
        ]
    );
    assert_eq!(
        line(&standing),
        "reviews: code review: done by wren at c1; \
         simplify pass: turned off in the configuration; \
         security review: done by wren at c1"
    );
    assert!(
        block(&standing, &[]).contains("  simplify pass: turned off in the configuration\n"),
        "{}",
        block(&standing, &[])
    );
}

#[test]
fn a_log_folded_again_keeps_the_reviews_its_project_asks_for() {
    let l = wanting(phase_with(SpotScope::Off, 1), vec![ReviewKind::Code]);
    let seq = l.log.last().expect("written").seq;
    assert_eq!(l.as_at(seq).unwrap().reviews, vec![ReviewKind::Code]);
    assert_eq!(
        after(l, [add("more", Tag::Open)]).reviews,
        vec![ReviewKind::Code]
    );
}

/// P-1 closed as `ris phase close` closes it, from `l`: the kinds the
/// configuration asks of it recorded, then those in `skip` gone without.
fn closed(l: Loaded, skip: &[ReviewKind]) -> Loaded {
    let asked = asked_by_configuration(&l);
    after(
        l,
        [
            Command::AskReviews { kinds: asked },
            Command::SkipReviews {
                kinds: skip.to_vec(),
            },
            Command::PhaseClose,
        ],
    )
}

/// `l` loaded again with a configuration that asks for `reviews`, its
/// spot check with `scope`.
fn read_with(l: &Loaded, scope: SpotScope, reviews: &[ReviewKind]) -> Loaded {
    let seq = l.log.last().expect("written").seq;
    let again = l.as_at(seq).expect("folds");
    Loaded::configured(
        again.log,
        again.state,
        scope,
        reviews.to_vec(),
        again.prices,
        again.merged_files,
    )
}

fn offs(standing: &[schema::KindReview]) -> Vec<(ReviewKind, bool, schema::OffFrom)> {
    standing
        .iter()
        .map(|r| (r.kind, r.off, r.off_from))
        .collect()
}

#[test]
fn a_closed_phase_is_read_by_the_reviews_its_close_was_asked_for_and_not_by_a_later_configuration()
{
    use schema::OffFrom::Close;
    let simplify_and_security = [ReviewKind::Simplify, ReviewKind::Security];

    // P-1 closes while the configuration leaves out the code review and
    // turns the spot check off; it goes without the other two.
    let at_close = wanting(
        phase_with(SpotScope::Off, 1),
        simplify_and_security.to_vec(),
    );
    assert_eq!(
        asked_by_configuration(&at_close),
        simplify_and_security.to_vec()
    );
    let l = closed(at_close, &simplify_and_security);

    // Read with a configuration that asks for all three and the spot
    // check, the code review and the spot check were off all the same.
    let now = read_with(&l, SpotScope::Codebase, &ReviewKind::ALL);
    let rows = standing(&now, P1);
    assert_eq!(
        offs(&rows),
        vec![
            (ReviewKind::Code, true, Close),
            (ReviewKind::Simplify, false, Close),
            (ReviewKind::Security, false, Close),
        ]
    );
    assert_eq!(
        line(&rows),
        "reviews: code review: turned off in the configuration at the close; \
         simplify pass: skipped at the close; security review: skipped at the close"
    );
    let spot = spot_check(&now, P1);
    assert_eq!((spot.off, spot.off_from), (true, Close));

    // The other way: a phase closed asking for all three and the spot
    // check is not read as having had one off once a later configuration
    // leaves it out.
    let l = closed(phase_with(SpotScope::Codebase, 1), &ReviewKind::ALL);
    let now = read_with(&l, SpotScope::Off, &[ReviewKind::Security]);
    assert!(standing(&now, P1).iter().all(|r| !r.off));
    assert!(!spot_check(&now, P1).off);
}

#[test]
fn a_phase_whose_close_recorded_no_kinds_is_read_by_the_configuration_of_today_and_says_so() {
    use schema::OffFrom::{Configuration, ConfigurationAfterClose};
    // Open, the reading is the configuration's, as the close will record.
    let open = wanting(phase_with(SpotScope::Off, 1), vec![ReviewKind::Security]);
    assert_eq!(
        offs(&standing(&open, P1)),
        vec![
            (ReviewKind::Code, true, Configuration),
            (ReviewKind::Simplify, true, Configuration),
            (ReviewKind::Security, false, Configuration),
        ]
    );

    // Closed by a ris that recorded nothing of what it asked.
    let l = after(open, [Command::PhaseClose]);
    let standing = standing(&l, P1);
    assert_eq!(
        offs(&standing),
        vec![
            (ReviewKind::Code, true, ConfigurationAfterClose),
            (ReviewKind::Simplify, true, ConfigurationAfterClose),
            (ReviewKind::Security, false, ConfigurationAfterClose),
        ]
    );
    assert_eq!(
        lines(&standing)[0],
        "code review: turned off in the configuration as it reads now; the close recorded none"
    );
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
    // Each skill given is one osiris ships.
    for kind in ReviewKind::ALL {
        assert!(
            crate::skills::named(skill(kind)).is_some(),
            "{} is not a shipped skill",
            skill(kind)
        );
    }
    // The spot check follows none: its row holds words `ris skill`
    // refuses, as docs/json.md says.
    assert_eq!(skill(ReviewKind::SpotCheck), "spot check");
    assert!(crate::skills::named(skill(ReviewKind::SpotCheck)).is_none());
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
