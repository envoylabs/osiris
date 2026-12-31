//! A phase's figures by the number of writing seats running, and each
//! seat's running time and time tied up waiting to merge, on logs the
//! tests write: each event is given its time, in hours from the Unix
//! epoch.

use ris_core::event::{Event, Salt, Structure};
use ris_core::ids::{AgentName, CommitHash, Hash, ItemId, PhaseId};
use ris_core::primitives::MergeReason;

use super::{Figures, of as of_items};
use crate::schema::metrics::{AtSeats, Measure, SeatWaiting};

/// The milliseconds in an hour.
const HOUR: u64 = 3_600_000;

/// The milliseconds in a minute.
const MINUTE: u64 = 60_000;

/// The figures of `phase` from `l`, every item being of the first
/// phase.
fn of(l: &[Event], phase: PhaseId) -> Figures {
    of_items(l, phase, |_| Some(PhaseId(1)))
}

/// A seat's figures, its run having gone for `running_ms`, with no
/// time waiting by the older figure.
fn tied_up(running_ms: u64, tied_up_ms: u64, tied_up_share: f64) -> SeatWaiting {
    SeatWaiting {
        running_ms,
        waiting_ms: 0,
        share: 0.0,
        tied_up_ms,
        tied_up_share,
    }
}

/// A log of `events`, each at its time in hours, to the nearest
/// millisecond.
fn log(events: Vec<(f64, Structure)>) -> Vec<Event> {
    events
        .into_iter()
        .fold(Vec::new(), |log: Vec<Event>, (hours, structure)| {
            let seq = log.len() as u64 + 1;
            let prev = log.last().map_or(Hash::ZERO, |event| event.hash);
            let at = (hours * HOUR as f64).round() as u64;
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

fn handed_over(item: u32, name: &str) -> Structure {
    Structure::ItemHandedOver {
        item: ItemId(item),
        by: seat(name),
        commit: CommitHash("abc".into()),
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
/// it was done waited that half hour, a quarter of its run. The phase
/// lasts the same two hours, so each seat's time tied up is the same
/// share of the phase.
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
        tied_up_ms: waiting_ms,
        tied_up_share: share,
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
            waiting_to_merge: [(seat("finch"), tied_up(2 * HOUR, 0, 0.0))]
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

/// An item of an earlier phase left done adds nothing to a later
/// phase's time tied up, though the older figure counts it against the
/// whole of the seat's run in the later phase. Here item 1, of P-1, is
/// never merged; in P-2, two hours long, the seat's item 2 waits half an
/// hour after its run ends.
#[test]
fn an_item_of_an_earlier_phase_left_done_adds_nothing_to_a_later_phase() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (1.5, done(1)),
        (1.5, stopped("finch", None)),
        (2.0, closed()),
        (3.0, Structure::PhaseOpened { phase: PhaseId(2) }),
        (3.0, started("finch")),
        (3.0, claimed(2, "finch")),
        (3.5, done(2)),
        (3.5, stopped("finch", None)),
        (4.0, merged(2)),
        (5.0, started("wren")),
    ]);
    let phase_of = |item: ItemId| Some(PhaseId(item.0));
    assert_eq!(
        of_items(&l, PhaseId(2), phase_of).waiting_to_merge,
        [(
            seat("finch"),
            SeatWaiting {
                running_ms: HOUR / 2,
                waiting_ms: HOUR / 2,
                share: 1.0,
                tied_up_ms: HOUR / 2,
                tied_up_share: 0.25,
            }
        )]
        .into_iter()
        .collect()
    );
}

/// A seat whose run ends as it hands its item over, and whose item then
/// waits forty minutes to merge, has forty minutes tied up, of a phase
/// of a hundred minutes; its run had no item waiting in it.
#[test]
fn a_seat_whose_item_waits_forty_minutes_after_its_run_ended_has_forty_minutes_tied_up() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (2.0, done(1)),
        (2.0, stopped("finch", None)),
        (2.0 + 40.0 / 60.0, merged(1)),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(HOUR, 40 * MINUTE, 0.4))]
            .into_iter()
            .collect()
    );
}

/// A wait that goes on past the phase's end is cut to it: the item is
/// done half an hour before the phase closes and merges after.
#[test]
fn a_wait_that_crosses_the_phases_end_is_cut_to_it() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (1.5, done(1)),
        (1.5, stopped("finch", None)),
        (2.0, closed()),
        (3.0, merged(1)),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(HOUR / 2, HOUR / 2, 0.5))]
            .into_iter()
            .collect()
    );
}

/// A seat with no run going while the phase was open, whose item of the
/// phase waits in it, is listed for that wait, with no running time.
#[test]
fn a_seat_with_no_run_in_the_phase_is_listed_for_its_wait() {
    let l = log(vec![
        (0.5, started("finch")),
        (0.5, claimed(1, "finch")),
        (0.75, done(1)),
        (0.75, stopped("finch", None)),
        (1.0, opened()),
        (1.5, merged(1)),
        (2.0, started("wren")),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(0, HOUR / 2, 0.5))]
            .into_iter()
            .collect()
    );
}

/// A seat's time tied up starts at its hand-over, which is recorded
/// before the item's checks run, and not at the `item_done` recorded
/// once they pass: an item handed over, whose checks pass ten minutes
/// later and which merges a minute after that, ties its seat up for
/// eleven minutes of a phase of two hours.
#[test]
fn the_time_tied_up_starts_at_the_hand_over_and_not_at_the_checks_passing() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, started("finch")),
        (1.0, claimed(1, "finch")),
        (2.0, handed_over(1, "finch")),
        (2.0, stopped("finch", None)),
        (2.0 + 10.0 / 60.0, done(1)),
        (2.0 + 11.0 / 60.0, merged(1)),
        (3.0, closed()),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(HOUR, 11 * MINUTE, 0.09))]
            .into_iter()
            .collect()
    );
}

/// A hand-over whose merge was refused does not start the wait that
/// follows the next one: the item is handed over, done five minutes
/// later and refused five after that, then handed over again, done and
/// merged at the same paces. The seat is tied up for the ten minutes of
/// each wait, and not from the first hand-over to the merge.
#[test]
fn a_hand_over_before_a_refused_merge_does_not_start_the_next_wait() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, claimed(1, "finch")),
        (1.0, handed_over(1, "finch")),
        (1.0 + 5.0 / 60.0, done(1)),
        (
            1.0 + 10.0 / 60.0,
            Structure::MergeRefused {
                item: ItemId(1),
                reason: MergeReason::Check,
            },
        ),
        (1.5, handed_over(1, "finch")),
        (1.5 + 5.0 / 60.0, done(1)),
        (1.5 + 10.0 / 60.0, merged(1)),
        (3.0, closed()),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(0, 20 * MINUTE, 0.17))]
            .into_iter()
            .collect()
    );
}

/// A hand-over whose merge was refused does not start the wait of a
/// later `item_done` that no hand-over of its own precedes: the item is
/// handed over, done five minutes later and refused five after that,
/// then done again half an hour after the hand-over and merged ten
/// minutes on. The second wait starts at its `item_done`, so the seat is
/// tied up for ten minutes each time, and not for the forty from the
/// refused hand-over to the merge.
#[test]
fn a_done_with_no_hand_over_since_a_refused_merge_starts_its_own_wait() {
    let l = log(vec![
        (1.0, opened()),
        (1.0, claimed(1, "finch")),
        (1.0, handed_over(1, "finch")),
        (1.0 + 5.0 / 60.0, done(1)),
        (
            1.0 + 10.0 / 60.0,
            Structure::MergeRefused {
                item: ItemId(1),
                reason: MergeReason::Check,
            },
        ),
        (1.5, done(1)),
        (1.5 + 10.0 / 60.0, merged(1)),
        (3.0, closed()),
    ]);
    assert_eq!(
        of(&l, PhaseId(1)).waiting_to_merge,
        [(seat("finch"), tied_up(0, 20 * MINUTE, 0.17))]
            .into_iter()
            .collect()
    );
}
