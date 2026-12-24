//! What the agent tools' usage limits came to while a phase was open:
//! the seats started again at a limit's reset, the checkpoints made, the
//! items passed on, and how long a seat stopped on a limit held each
//! item. Worked out from the events the log records for them, by kind
//! and by the ids they carry.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId};

use super::elapsed;
use crate::schema::metrics::{HeldAtLimit, HeldUntil, Measure, UsageLimits};

/// What the usage limits came to in a phase whose events are `during`,
/// `log` being the whole log, for what came before and after them.
pub(super) fn usage_limits(log: &[Event], during: &[&Event]) -> UsageLimits {
    let count = |is: fn(&Structure) -> bool| during.iter().filter(|e| is(&e.structure)).count();
    UsageLimits {
        restarts: during.iter().filter(|e| restarted_at_limit(log, e)).count(),
        checkpoints: count(|s| matches!(s, Structure::CheckpointMade { .. })),
        checkpoints_refused: count(|s| matches!(s, Structure::CheckpointRefused { .. })),
        passed_on: count(|s| matches!(s, Structure::ItemPassedOn { .. })),
        held: during
            .iter()
            .filter_map(|e| match &e.structure {
                Structure::CheckpointMade { item, seat, .. }
                | Structure::CheckpointRefused { item, seat } => {
                    Some(held(log, e.seq, *item, seat))
                }
                _ => None,
            })
            .collect(),
    }
}

/// Whether `e` is a run the supervisor started at a usage limit's reset:
/// a start recorded as at a reset whose seat's previous stop recorded
/// when its limit resets. A start at the end of a hold near the limit,
/// whose stop recorded only `held_back_until`, is not one.
fn restarted_at_limit(log: &[Event], e: &Event) -> bool {
    let Structure::RunStarted {
        seat,
        at_reset: true,
        ..
    } = &e.structure
    else {
        return false;
    };
    log.iter()
        .rev()
        .filter(|before| before.seq < e.seq)
        .find_map(|before| match &before.structure {
            Structure::RunStopped {
                seat: s, resets_at, ..
            } if s == seat => Some(resets_at.is_some()),
            _ => None,
        })
        .unwrap_or(false)
}

/// How long `seat` held `item` stopped, from the attempt at its
/// checkpoint at event `from`, which ris makes as the seat's run ends on
/// a usage limit and before it records the stop: from that stop to what
/// ended the hold ([`hold_ended`]). An item passed on is taken from the
/// seat before the stop is recorded, so it was held stopped for none.
fn held(log: &[Event], from: u64, item: ItemId, seat: &AgentName) -> HeldAtLimit {
    let later = || log.iter().filter(move |e| e.seq > from);
    let row = |held_ms, until| HeldAtLimit {
        item,
        seat: seat.clone(),
        held_ms,
        until,
    };
    // The stop, and when the run ended: a stop recorded after its
    // process was gone says when (`ended_at`).
    let Some((stop, stopped)) = later().find_map(|e| match &e.structure {
        Structure::RunStopped {
            seat: s, ended_at, ..
        } if s == seat => Some((e.seq, ended_at.unwrap_or(e.at))),
        _ => None,
    }) else {
        return row(
            Measure::unknown("its run's stop is not recorded yet"),
            HeldUntil::StillHeld,
        );
    };
    let passed = later().take_while(|e| e.seq < stop).any(|e| {
        matches!(&e.structure, Structure::ItemPassedOn { item: x, seat: s, .. } if *x == item && s == seat)
    });
    if passed {
        return row(Measure::Known(0), HeldUntil::PassedOn);
    }
    match later()
        .filter(|e| e.seq > stop)
        .find_map(|e| hold_ended(&e.structure, item, seat).map(|until| (until, e.at)))
    {
        Some((until, at)) => row(
            elapsed(Some(stopped), Some(at), "the hold has not ended"),
            until,
        ),
        None => row(
            Measure::unknown("the seat still holds it stopped"),
            HeldUntil::StillHeld,
        ),
    }
}

/// What `s` ends of a stopped `seat`'s hold on `item`, if anything: the
/// seat's next run, the item passed on, or the item leaving the seat
/// otherwise (returned to ready, set aside, merged, retired).
fn hold_ended(s: &Structure, item: ItemId, seat: &AgentName) -> Option<HeldUntil> {
    match s {
        Structure::RunStarted { seat: x, .. } if x == seat => Some(HeldUntil::Restarted),
        Structure::ItemPassedOn { item: x, .. } if *x == item => Some(HeldUntil::PassedOn),
        Structure::ItemReady { item: x, .. }
        | Structure::ItemBlocked { item: x, .. }
        | Structure::ItemMerged { item: x, .. }
            if *x == item =>
        {
            Some(HeldUntil::Left)
        }
        Structure::ItemsRetired { items } if items.contains(&item) => Some(HeldUntil::Left),
        _ => None,
    }
}
