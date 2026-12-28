//! A seat's setup faults (`ris seat fault`), and when one is over.
//!
//! A fault leaves the seat to the person until `ris up` starts it again,
//! since most are what only the person can clear: a path or a command the
//! sandbox refuses. A fault the seat reported about an item it held is
//! over once that item merges after it: the work the fault stood in the
//! way of has landed, so the fault did not, or no longer does, stop it.
//! Which of the two a fault is goes by what the log records, the item on
//! the `setup_fault` event and that item's `item_merged`, and never by
//! the fault's words.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId};

use crate::project::Loaded;
use crate::status::StopReason;

/// Where a seat's setup faults since its latest run started leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It reported none.
    Clear,
    /// One of them stands ([`stands`]): the seat waits for the person.
    Stands,
    /// It reported some and each is over: the seat is treated as one
    /// whose run stopped for want of work.
    Over,
}

/// Where `seat`'s setup faults since its latest run started
/// (`State::faults`) leave it, with the log as `l` holds it.
pub fn of(l: &Loaded, seat: &AgentName) -> Fault {
    let faults: Vec<&Event> = l
        .state
        .faults
        .get(seat)
        .into_iter()
        .flatten()
        .filter_map(|seq| l.event(*seq))
        .collect();
    if faults.is_empty() {
        Fault::Clear
    } else if faults.iter().any(|e| stands(&l.log, e, seat)) {
        Fault::Stands
    } else {
        Fault::Over
    }
}

/// `reason`, why `seat`'s latest run stopped as the log stood at some
/// earlier point, with its faults as `l` has them now: a stop for a
/// setup fault is one for a fault that is over ([`Fault::Over`]) once
/// each of them is, as it is when its item merged after that point. Any
/// other reason is as it is.
pub fn reason_now(reason: StopReason, l: &Loaded, seat: &AgentName) -> StopReason {
    match (reason, of(l, seat)) {
        (StopReason::SetupFault, Fault::Over) => StopReason::FaultOver,
        _ => reason,
    }
}

/// Whether `e` is a setup fault of `seat` that stands in `log`: one that
/// records no item, or whose item has not merged after it.
pub fn stands(log: &[Event], e: &Event, seat: &AgentName) -> bool {
    match &e.structure {
        Structure::SetupFault { seat: s, about } if s == seat => {
            !about.is_some_and(|item| merged_after(log, item, e.seq))
        }
        _ => false,
    }
}

/// Whether `log` records `item`'s merge after event `seq`.
fn merged_after(log: &[Event], item: ItemId, seq: u64) -> bool {
    log.iter().any(|e| {
        e.seq > seq && matches!(&e.structure, Structure::ItemMerged { item: i, .. } if *i == item)
    })
}
