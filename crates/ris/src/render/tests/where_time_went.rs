use std::collections::BTreeMap;

use super::super::tests::{added, claimed, loaded, two_phases};
use super::*;
use crate::schema::metrics::Measure;
use ris_core::ids::{AgentName, CommitHash, EvidenceId, Hash, PhaseId};

fn handed_over(item: u32) -> Structure {
    Structure::ItemHandedOver {
        item: ItemId(item),
        by: AgentName("rook".into()),
        commit: CommitHash("c0ffee".into()),
    }
}

fn done(item: u32) -> Structure {
    Structure::ItemDone {
        item: ItemId(item),
        evidence: vec![],
    }
}

fn asked(item: u32) -> Structure {
    Structure::MergeAsked {
        item: ItemId(item),
        seat: AgentName("rook".into()),
    }
}

fn merged(item: u32) -> Structure {
    Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("c0ffee".into()),
        lines_added: None,
        lines_removed: None,
    }
}

fn started(item: u32, stage: CheckStage) -> Structure {
    Structure::CheckStarted {
        item: ItemId(item),
        check: CheckId("build".into()),
        stage,
    }
}

fn ran(item: u32) -> Structure {
    Structure::CheckRan {
        item: ItemId(item),
        check: CheckId("build".into()),
        passed: true,
        evidence: EvidenceId(Hash::ZERO),
    }
}

/// Where the time of P-1's items went in `l`.
fn of_phase_one(l: &crate::project::Loaded) -> WhereTimeWent {
    super::super::phase_metrics(l, PhaseId(1)).where_time_went
}

/// A step measured once for each of `times`, none left out.
fn measured(times: &[u64], median: f64) -> StepTimes {
    StepTimes {
        measured: times.len(),
        median_ms: Measure::Known(median),
        total_ms: Measure::Known(times.iter().sum()),
        left_out: BTreeMap::new(),
    }
}

#[test]
fn an_item_handed_over_once_with_one_turn_gives_each_step_once() {
    // Each event is at its sequence number times 100 ms.
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        claimed(1, "rook"),
        handed_over(1),
        started(1, CheckStage::Done),
        ran(1),
        done(1),
        // 8: asked for at 800 with none ahead, so its turn starts then.
        asked(1),
        started(1, CheckStage::Merge),
        ran(1),
        Structure::MergeChecked {
            item: ItemId(1),
            commit: CommitHash("c0ffee".into()),
        },
        merged(1),
    ]);
    assert_eq!(
        of_phase_one(&l),
        WhereTimeWent {
            hand_overs: 1,
            items_handed_over: 1,
            items_handed_over_again: 0,
            added_to_claimed: measured(&[100], 100.),
            claimed_to_handed_over: measured(&[100], 100.),
            handed_over_to_checks_passed: measured(&[300], 300.),
            asked_to_turn: measured(&[0], 0.),
            turn: measured(&[400], 400.),
            turns: 1,
            turns_merged: 1,
            turns_refused: BTreeMap::new(),
            turns_left: 0,
            turns_rechecked: Measure::Known(1),
            checks: Measure::Known(vec![
                CheckTimes {
                    check: CheckId("build".into()),
                    stage: CheckStage::Done,
                    runs: 1,
                    median_ms: 100.,
                },
                CheckTimes {
                    check: CheckId("build".into()),
                    stage: CheckStage::Merge,
                    runs: 1,
                    median_ms: 100.,
                },
            ]),
            // From the opening at 100 to the merge at 1200, a turn ran
            // from 800 to 1200.
            line: Measure::Known(LineUse {
                window_ms: 1_100,
                busy_ms: 400,
                busy_share: 400. / 1_100.,
            }),
        }
    );
    // The JSON and the text give the same figures.
    let out = super::super::phase(&l, PhaseId(1));
    assert_eq!(
        out.json["where_time_went"]["turn"],
        serde_json::json!({
            "measured": 1, "median_ms": 400.0, "total_ms": 400, "left_out": {}
        })
    );
    assert!(
        out.text.contains(
            "  turn\n    left out: {}\n    measured: 1\n    median ms: 400.0\n    total ms: 400\n"
        ),
        "{}",
        out.text
    );
}

#[test]
fn an_item_refused_once_counts_both_hand_overs_and_both_turns() {
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        claimed(1, "rook"),
        handed_over(1),
        done(1),
        asked(1),
        // 7: refused at 700; built again and handed over at 800.
        Structure::MergeRefused {
            item: ItemId(1),
            reason: MergeReason::Conflict,
        },
        handed_over(1),
        done(1),
        asked(1),
        merged(1),
    ]);
    let went = of_phase_one(&l);
    assert_eq!(
        (
            went.hand_overs,
            went.items_handed_over,
            went.items_handed_over_again
        ),
        (2, 1, 1)
    );
    assert_eq!(went.claimed_to_handed_over, measured(&[100, 100], 100.));
    assert_eq!(
        went.handed_over_to_checks_passed,
        measured(&[100, 100], 100.)
    );
    assert_eq!(went.turn, measured(&[100, 100], 100.));
    assert_eq!((went.turns, went.turns_merged, went.turns_left), (2, 1, 0));
    assert_eq!(
        went.turns_refused,
        BTreeMap::from([("conflict".to_owned(), 1)])
    );
    // No check ran, so none is left unknown.
    assert_eq!(went.turns_rechecked, Measure::Known(0));
    assert_eq!(went.checks, Measure::Known(vec![]));
}

#[test]
fn two_turns_one_after_the_other_fill_their_share_of_the_window() {
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        added(2, 1, None),
        claimed(1, "rook"),
        claimed(2, "wren"),
        handed_over(1),
        handed_over(2),
        done(1),
        done(2),
        // 10: I-1's turn from 1000; I-2 asked at 1100 and waits for it.
        asked(1),
        asked(2),
        // 12: I-1 merges at 1200, and I-2's turn runs to 1400.
        merged(1),
        added(3, 1, None),
        merged(2),
    ]);
    let went = of_phase_one(&l);
    assert_eq!(went.asked_to_turn, measured(&[0, 100], 50.));
    assert_eq!(went.turn, measured(&[200, 200], 200.));
    assert_eq!(
        went.line,
        Measure::Known(LineUse {
            window_ms: 1_300,
            busy_ms: 400,
            busy_share: 400. / 1_300.,
        })
    );
    // I-3, never claimed, is left out of its step and said to be.
    assert_eq!(went.added_to_claimed.measured, 2);
    assert_eq!(
        went.added_to_claimed.left_out,
        BTreeMap::from([("not_claimed".to_owned(), 1)])
    );
}

#[test]
fn a_log_without_check_started_says_a_check_s_time_is_not_known() {
    // P-1 of this log ran a check, recorded no start of it, and handed
    // nothing over.
    let went = of_phase_one(&two_phases());
    assert_eq!(went.checks, Measure::unknown(NO_CHECK_STARTED));
    assert_eq!(went.turns_rechecked, Measure::unknown(NO_CHECK_STARTED));
    assert_eq!(went.hand_overs, 0);
    let none = "no item of the phase was handed over";
    assert_eq!(
        went.claimed_to_handed_over.median_ms,
        Measure::unknown(none)
    );
    assert_eq!(
        went.handed_over_to_checks_passed.total_ms,
        Measure::unknown(none)
    );
    assert_eq!(went.turns, 0);
    assert_eq!(
        went.line,
        Measure::Known(LineUse {
            window_ms: 600,
            busy_ms: 0,
            busy_share: 0.,
        })
    );
}

#[test]
fn a_turn_is_read_from_the_line_of_merges() {
    // I-2 waits behind I-1 from 500, has its turn from I-1's merge at
    // 600, and leaves the line at 900 with its merge neither made nor
    // refused; I-3, asked at 700, leaves from behind it at 800, so it
    // never had a turn.
    let l = loaded(vec![
        added(1, 1, None),
        added(2, 1, None),
        added(3, 1, None),
        asked(1),
        asked(2),
        merged(1),
        asked(3),
        Structure::MergeLeft { item: ItemId(3) },
        Structure::MergeLeft { item: ItemId(2) },
    ]);
    assert_eq!(
        turns(&l.log),
        [
            Turn {
                item: ItemId(1),
                asked: 400,
                began: 400,
                ended: 600,
                end: TurnEnd::Merged,
            },
            Turn {
                item: ItemId(2),
                asked: 500,
                began: 600,
                ended: 900,
                end: TurnEnd::Left,
            },
        ]
    );
}
