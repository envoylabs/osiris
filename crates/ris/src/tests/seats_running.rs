//! A phase's figures by the number of writing seats running, and each
//! seat's time waiting to merge, on logs the tests write: each event is
//! given its time, in hours from the Unix epoch.

use ris_core::event::{Event, Salt, Structure};
use ris_core::ids::{AgentName, CommitHash, Hash, ItemId, PhaseId};
use ris_core::primitives::MergeReason;

use super::{Figures, of};
use crate::schema::metrics::{AtSeats, Measure, SeatWaiting};

/// The milliseconds in an hour.
const HOUR: u64 = 3_600_000;

/// A log of `events`, each at its time in hours.
fn log(events: Vec<(f64, Structure)>) -> Vec<Event> {
    events
        .into_iter()
        .fold(Vec::new(), |log: Vec<Event>, (hours, structure)| {
            let seq = log.len() as u64 + 1;
            let prev = log.last().map_or(Hash::ZERO, |event| event.hash);
            let at = (hours * HOUR as f64) as u64;
            let event = Event::new(seq, prev, at, structure, Default::default(), Salt([0; 16]));
            log.into_iter().chain([event]).collect()
        })
}

fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

fn started(name: &str) -> Structure {
    Structure::RunStarted {
        seat: seat(name),
        by: None,
        holding: vec![],
        process: None,
        at_reset: false,
    }
}

/// The stop of `name`'s run, which ended at `ended_at` hours where that
/// is not the time of the event.
fn stopped(name: &str, ended_at: Option<u64>) -> Structure {
    Structure::RunStopped {
        seat: seat(name),
        status: Some(0),
        resets_at: None,
        ended_at: ended_at.map(|hours| hours * HOUR),
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    }
}

fn claimed(item: u32, name: &str) -> Structure {
    Structure::ItemClaimed {
        item: ItemId(item),
        agent: seat(name),
    }
}

fn done(item: u32) -> Structure {
    Structure::ItemDone {
        item: ItemId(item),
        evidence: vec![],
    }
}

fn merged(item: u32) -> Structure {
    Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("abc".into()),
        lines_added: None,
        lines_removed: None,
    }
}

fn opened() -> Structure {
    Structure::PhaseOpened { phase: PhaseId(1) }
}

fn closed() -> Structure {
    Structure::PhaseClosed {
        phase: PhaseId(1),
        report: Hash::ZERO,
    }
}

fn at_seats(seats: usize, hours: u64, merged: usize, per_hour: f64) -> AtSeats {
    AtSeats {
        seats,
        ms: hours * HOUR,
        merged,
        merged_per_hour: Measure::Known(per_hour),
    }
}

/// A phase with two hours at two writing seats, in which one item
/// merged, and two hours at three, in which three did, gives each
/// stretch its hours, its merges and its merges an hour. A seat that
/// claims nothing in the log, as an auditor, is not counted though its
/// run goes on throughout.
#[test]
fn a_stretch_at_two_seats_and_one_at_three_each_give_their_hours_and_merges() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, started("rook")),
        (1.0, started("wren")),
        (1.1, claimed(1, "finch")),
        (1.1, claimed(2, "rook")),
        (2.0, merged(1)),
        (3.0, started("heron")),
        (3.1, claimed(3, "heron")),
        (3.5, merged(2)),
        (4.0, merged(3)),
        (4.5, merged(4)),
        (5.0, stopped("finch", None)),
        (5.0, stopped("rook", None)),
        (5.0, stopped("heron", None)),
        (5.0, stopped("wren", None)),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).by_seats_running,
        vec![at_seats(2, 2, 1, 0.5), at_seats(3, 2, 3, 1.5)]
    );
}

/// A seat whose item is done and waits an hour of its two-hour run
/// shows a half; one whose item's merge is refused half an hour after
/// it was done waited that half hour, a quarter of its run.
#[test]
fn a_seat_with_a_done_item_waiting_an_hour_of_a_two_hour_run_shows_a_half() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, started("rook")),
        (1.0, claimed(1, "finch")),
        (1.0, claimed(2, "rook")),
        (1.5, done(1)),
        (1.5, done(2)),
        (
            2.0,
            Structure::MergeRefused {
                item: ItemId(2),
                reason: MergeReason::Conflict,
            },
        ),
        (2.5, merged(1)),
        (3.0, stopped("finch", None)),
        (3.0, stopped("rook", None)),
    ]);
    let waiting = |waiting_ms: u64, share: f64| SeatWaiting {
        running_ms: 2 * HOUR,
        waiting_ms,
        share,
    };
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [
            (seat("finch"), waiting(HOUR, 0.5)),
            (seat("rook"), waiting(HOUR / 2, 0.25)),
        ]
        .into_iter()
        .collect()
    );
}

/// Only the phase's own time is counted: a run going when the phase
/// opens counts from the opening, a stop recorded late ends its run when
/// the run ended, a run with no stop goes on to the last event, and the
/// time with no writing seat running is a number of its own, 0, at which
/// a merge made with no agent running is counted. Another phase has
/// none of it.
#[test]
fn only_the_phases_time_counts_and_time_with_no_seat_running_is_its_own_number() {
    let l = log(vec![
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (2.0, opened()),
        (3.5, stopped("finch", Some(3))),
        (4.0, merged(1)),
        (5.0, started("finch")),
        (6.0, closed()),
        (7.0, Structure::PhaseOpened { phase: PhaseId(2) }),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)),
        Figures {
            by_seats_running: vec![at_seats(0, 2, 1, 0.5), at_seats(1, 2, 0, 0.0)],
            waiting_to_merge: [(
                seat("finch"),
                SeatWaiting {
                    running_ms: 2 * HOUR,
                    waiting_ms: 0,
                    share: 0.0,
                }
            )]
            .into_iter()
            .collect(),
        }
    );
    assert_eq!(
        of(&l, PhaseId(2)),
        Figures {
            by_seats_running: vec![],
            waiting_to_merge: Default::default(),
        }
    );
}

/// A merge that is the last event of an open phase is counted with the
/// run still going then, which has no stop recorded.
#[test]
fn a_merge_at_the_last_event_counts_the_run_still_going() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (2.0, merged(1)),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).by_seats_running,
        vec![at_seats(1, 1, 1, 1.0)]
    );
}

/// A merge at a number of seats at which the phase spent no time has no
/// rate, and says why: here the phase has no time at all, its events
/// being at one instant.
#[test]
fn a_number_with_no_time_spent_has_no_rate() {
    let l = log(vec![(1.0, opened()), (1.0, merged(1))]);
    assert_eq!(
        of(&l, PhaseId(1)).by_seats_running,
        vec![AtSeats {
            seats: 0,
            ms: 0,
            merged: 1,
            merged_per_hour: Measure::unknown("no time was spent at this number of seats"),
        }]
    );
}
