//! The check a seat's handed-over work runs, from logs written here by
//! hand: no process runs and nothing waits.

use std::path::PathBuf;

use ris_core::ids::{EvidenceId, Hash};
use ris_core::primitives::{Process, WorkKind};

use super::*;

/// The event `structure` as the `seq`th of a log, appended at `at`.
fn event(seq: u64, at: u64, structure: Structure) -> Event {
    Event {
        seq,
        version: 1,
        prev: Hash::default(),
        at,
        structure,
        text_hash: Hash::default(),
        salt: None,
        text: None,
        hash: Hash::default(),
    }
}

/// A log of `records`, each with the time it was appended, numbered
/// from 1.
fn log(records: Vec<(u64, Structure)>) -> Vec<Event> {
    records
        .into_iter()
        .zip(1u64..)
        .map(|((at, structure), seq)| event(seq, at, structure))
        .collect()
}

fn started(item: u32, check: &str, stage: CheckStage) -> Structure {
    Structure::CheckStarted {
        item: ItemId(item),
        check: CheckId(check.into()),
        stage,
    }
}

fn ran(item: u32, check: &str, passed: bool) -> Structure {
    Structure::CheckRan {
        item: ItemId(item),
        check: CheckId(check.into()),
        passed,
        evidence: EvidenceId(Hash::default()),
    }
}

fn begun(item: u32) -> Structure {
    Structure::WorkBegun {
        item: ItemId(item),
        kind: WorkKind::Done,
        by: ris_core::ids::Actor::Person,
        process: Process { id: 1, group: 1 },
    }
}

/// A worker that runs for `seat` on `item`.
fn worker(seat: &str, item: u32) -> crate::work::Running {
    crate::work::Running {
        item: ItemId(item),
        kind: crate::work::Kind::Done,
        seat: seat.to_owned(),
        waited: true,
        dir: PathBuf::new(),
    }
}

/// A run of `check` of `stage` that took `seconds`.
fn run(check: &str, stage: CheckStage, passed: bool, seconds: u64) -> Run {
    Run {
        check: CheckId(check.into()),
        stage,
        passed,
        millis: seconds * 1000,
    }
}

const DONE: CheckStage = CheckStage::Done;
const MERGE: CheckStage = CheckStage::Merge;

/// A check started and not ended is the one in hand, with when it
/// started; once it ends, or a worker begins again for the item, none
/// is.
#[test]
fn a_check_started_and_not_ended_is_named_with_its_time() {
    let going = log(vec![
        (1_000, started(7, "build", DONE)),
        (5_000, ran(7, "build", true)),
        (6_000, started(7, "test", DONE)),
        (6_500, started(8, "build", MERGE)),
    ]);
    assert_eq!(
        in_hand(&going, ItemId(7)),
        Some(Started {
            item: ItemId(7),
            check: CheckId("test".into()),
            stage: DONE,
            at: 6_000,
        })
    );
    let ended: Vec<Event> = going
        .iter()
        .cloned()
        .chain(log(vec![(9_000, ran(7, "test", true))]))
        .collect();
    assert_eq!(in_hand(&ended, ItemId(7)), None);
    let cut_off: Vec<Event> = going
        .iter()
        .cloned()
        .chain(log(vec![(9_000, begun(7))]))
        .collect();
    assert_eq!(in_hand(&cut_off, ItemId(7)), None);
    assert_eq!(in_hand(&going, ItemId(9)), None);
}

/// A run is a start and the end of the same check after it; a start
/// cut off by a worker beginning, or before `since`, makes none.
#[test]
fn a_run_is_a_start_and_its_end() {
    let records = log(vec![
        (1_000, started(7, "build", DONE)),
        (4_000, ran(7, "build", true)),
        (5_000, started(7, "test", DONE)),
        (6_000, begun(7)),
        (7_000, started(7, "test", MERGE)),
        (19_000, ran(7, "test", false)),
    ]);
    assert_eq!(
        runs(&records, 0),
        vec![run("build", DONE, true, 3), run("test", MERGE, false, 12)]
    );
    assert_eq!(runs(&records, 2), vec![run("test", MERGE, false, 12)]);
}

/// The usual time is the median of the passing runs of the same check
/// and the same stage, with how many they are: the middle one of an odd
/// number, the mean of the two middle ones of an even number; none
/// where there are none.
#[test]
fn the_usual_time_is_the_median_of_the_passes_given() {
    let test = CheckId("test".into());
    let given = vec![
        run("test", DONE, true, 50),
        run("test", DONE, true, 10),
        run("test", DONE, false, 900),
        run("test", MERGE, true, 400),
        run("build", DONE, true, 700),
        run("test", DONE, true, 30),
    ];
    assert_eq!(
        usual(&given, &test, DONE),
        Some(Usual {
            millis: 30_000,
            runs: 3
        })
    );
    let even: Vec<Run> = given
        .iter()
        .cloned()
        .chain([run("test", DONE, true, 70)])
        .collect();
    assert_eq!(
        usual(&even, &test, DONE),
        Some(Usual {
            millis: 40_000,
            runs: 4
        })
    );
    assert_eq!(
        usual(&given, &test, MERGE),
        Some(Usual {
            millis: 400_000,
            runs: 1
        })
    );
    assert_eq!(usual(&given, &CheckId("fmt".into()), DONE), None);
}

/// A check is possibly stuck once it has run longer than the multiple
/// of its usual time, and not at it or before; never with no usual
/// time.
#[test]
fn the_mark_appears_past_the_multiple_and_not_before() {
    let usual = Usual {
        millis: 60_000,
        runs: 4,
    };
    assert!(!stuck(60_000, Some(&usual), 3));
    assert!(!stuck(180_000, Some(&usual), 3));
    assert!(stuck(180_001, Some(&usual), 3));
    assert!(!stuck(u64::MAX, None, 3));
}

/// Where two seats' work runs the same check at once, each names the
/// other; a seat running another check names neither.
#[test]
fn two_test_checks_at_once_each_say_so() {
    let records = log(vec![
        (1_000, started(1, "test", DONE)),
        (2_000, ran(1, "test", true)),
        (10_000, started(7, "test", DONE)),
        (11_000, started(8, "test", MERGE)),
        (12_000, started(9, "build", DONE)),
    ]);
    let work = [worker("rook", 7), worker("kite", 8), worker("heron", 9)];
    let clock = clock(&records, &work, 0, 3);
    let rook = of_work(&clock, "rook", ItemId(7), 70_000).expect("rook runs test");
    let kite = of_work(&clock, "kite", ItemId(8), 70_000).expect("kite runs test");
    let heron = of_work(&clock, "heron", ItemId(9), 70_000).expect("heron runs build");
    assert_eq!(rook.alongside, vec!["kite".to_owned()]);
    assert_eq!(kite.alongside, vec!["rook".to_owned()]);
    assert!(heron.alongside.is_empty());
    assert_eq!(
        rook,
        crate::schema::RunningCheck {
            check: "test".into(),
            stage: DONE,
            seconds: 60,
            usual_seconds: Some(1),
            usual_runs: 1,
            alongside: vec!["kite".into()],
            stuck: true,
        }
    );
    assert_eq!((kite.usual_seconds, kite.stuck), (None, false));
}
