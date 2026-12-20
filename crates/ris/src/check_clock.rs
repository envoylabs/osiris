//! Which check the work of a seat's `ris done` or `ris merge` is
//! running, how long it has run, and how long that check usually takes.
//!
//! Read from the log and from nothing else. A check's start is recorded
//! as it begins (`CheckStarted`) and its end as it ends (`CheckRan`);
//! the checks of one item run one at a time, so the check in hand for an
//! item is the start its latest record is, and a run is a start and the
//! end of the same check that follows it with no other record of the
//! item between. A worker beginning (`WorkBegun`) ends what came before
//! it for the item: a start with none after it, before that, is of a
//! process cut off.
//!
//! What is worked out here has no effect: `crate::status` reads the
//! log and the workers that run, and says what this gives.

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::{CheckId, ItemId};
use ris_core::primitives::CheckStage;

/// A check that began to run against an item and has not ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub item: ItemId,
    pub check: CheckId,
    pub stage: CheckStage,
    /// When it began, in milliseconds since the Unix epoch.
    pub at: u64,
}

/// One run of a check, from its start to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub check: CheckId,
    pub stage: CheckStage,
    pub passed: bool,
    /// From its start to its end, in milliseconds.
    pub millis: u64,
}

/// How long a check usually takes: the median of its passing runs, and
/// how many runs that is taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usual {
    pub millis: u64,
    pub runs: usize,
}

/// Whether `e` is a record of `item`'s checks or of a worker for it,
/// which ends the check in hand for the item before it.
fn of_item(e: &Event, item: ItemId) -> bool {
    match &e.structure {
        Structure::CheckStarted { item: i, .. }
        | Structure::CheckRan { item: i, .. }
        | Structure::WorkBegun { item: i, .. } => *i == item,
        _ => false,
    }
}

/// The check running against `item` as `log` has it: the start its
/// latest record of the item is; none where that is an end, a worker's
/// beginning, or where the log has no record of the item.
pub fn in_hand(log: &[Event], item: ItemId) -> Option<Started> {
    let latest = log.iter().rev().find(|e| of_item(e, item))?;
    match &latest.structure {
        Structure::CheckStarted { check, stage, .. } => Some(Started {
            item,
            check: check.clone(),
            stage: *stage,
            at: latest.at,
        }),
        _ => None,
    }
}

/// Every run in `log` whose start came after event `since`, oldest
/// first: each start whose next record of its item is the end of the
/// same check. A start or an end whose time is unknown makes no run.
pub fn runs(log: &[Event], since: u64) -> Vec<Run> {
    log.iter()
        .enumerate()
        .filter(|(_, e)| e.seq > since)
        .filter_map(|(n, start)| {
            let Structure::CheckStarted { item, check, stage } = &start.structure else {
                return None;
            };
            let end = log[n + 1..].iter().find(|e| of_item(e, *item))?;
            match &end.structure {
                Structure::CheckRan {
                    check: ended,
                    passed,
                    ..
                } if ended == check && start.at != 0 && end.at >= start.at => Some(Run {
                    check: check.clone(),
                    stage: *stage,
                    passed: *passed,
                    millis: end.at - start.at,
                }),
                _ => None,
            }
        })
        .collect()
}

/// How long `check` usually takes as one of the checks of `stage`: the
/// median of its passing runs among `runs`, the mean of the two middle
/// ones where they are even in number; none where it has none.
pub fn usual(runs: &[Run], check: &CheckId, stage: CheckStage) -> Option<Usual> {
    let passed: Vec<u64> = runs
        .iter()
        .filter(|r| r.passed && r.check == *check && r.stage == stage)
        .map(|r| r.millis)
        .sorted()
        .collect();
    let half = passed.len() / 2;
    let millis = match passed.len() {
        0 => return None,
        n if n % 2 == 1 => passed[half],
        _ => (passed[half - 1] + passed[half]) / 2,
    };
    Some(Usual {
        millis,
        runs: passed.len(),
    })
}

/// Whether a check that has run for `millis` is possibly stuck: it has
/// run longer than `multiple` times its usual time. Never where it has
/// no usual time to go by.
pub fn stuck(millis: u64, usual: Option<&Usual>, multiple: u64) -> bool {
    usual.is_some_and(|u| millis > u.millis.saturating_mul(multiple))
}

/// What `ris status` reads of the checks the running work is on: each
/// seat's check in hand, the open phase's runs, and the multiple of its
/// usual time past which a check is possibly stuck.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub in_hand: Vec<(String, Started)>,
    pub runs: Vec<Run>,
    pub multiple: u64,
}

/// The clock of `work`, the workers that run, as `log` has it, counting
/// the runs that started after event `since` (the open phase's opening).
pub fn clock(log: &[Event], work: &[crate::work::Running], since: u64, multiple: u64) -> Clock {
    Clock {
        in_hand: work
            .iter()
            .unique_by(|w| (w.seat.clone(), w.item))
            .filter_map(|w| in_hand(log, w.item).map(|s| (w.seat.clone(), s)))
            .collect(),
        runs: runs(log, since),
        multiple,
    }
}

/// The check `seat`'s work on `item` runs, as [`said`] gives it at
/// `now`; none between checks and where it runs none.
pub fn of_work(
    clock: &Clock,
    seat: &str,
    item: ItemId,
    now: u64,
) -> Option<crate::schema::RunningCheck> {
    clock
        .in_hand
        .iter()
        .find(|(s, started)| s == seat && started.item == item)
        .map(|(_, started)| {
            said(
                started,
                seat,
                &clock.in_hand,
                &clock.runs,
                now,
                clock.multiple,
            )
        })
}

/// The check `started` that `seat`'s work runs, as `ris status` gives
/// it at `now` (milliseconds since the Unix epoch): how long it has run,
/// its usual time among `runs`, the other seats among `elsewhere` (each
/// seat's check in hand) running the same check, and whether it is
/// possibly stuck past `multiple` times its usual time.
pub fn said(
    started: &Started,
    seat: &str,
    elsewhere: &[(String, Started)],
    runs: &[Run],
    now: u64,
    multiple: u64,
) -> crate::schema::RunningCheck {
    let millis = now.saturating_sub(started.at);
    let usual = usual(runs, &started.check, started.stage);
    crate::schema::RunningCheck {
        check: started.check.to_string(),
        stage: started.stage,
        seconds: millis / 1000,
        usual_seconds: usual.as_ref().map(|u| u.millis / 1000),
        usual_runs: usual.as_ref().map_or(0, |u| u.runs),
        alongside: elsewhere
            .iter()
            .filter(|(other, s)| other != seat && s.check == started.check)
            .map(|(other, _)| other.clone())
            .unique()
            .collect(),
        stuck: stuck(millis, usual.as_ref(), multiple),
    }
}

#[cfg(test)]
#[path = "tests/check_clock.rs"]
mod tests;
