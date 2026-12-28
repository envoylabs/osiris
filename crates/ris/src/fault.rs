//! A seat's setup faults (`ris seat fault`), and when one is over.
//!
//! A fault leaves the seat to the person until `ris up` starts it again,
//! since most are what only the person can clear: a path or a command the
//! sandbox refuses. A fault the seat reported about an item it held is
//! over once that item merges after it from the seat's own claim: the
//! work the fault stood in the way of has landed as the seat's, so the
//! fault did not, or no longer does, stop it. A merge of the item another
//! seat claimed after this one released it is that seat's work, and says
//! nothing of this seat's setup. Which of the two a fault is goes by what
//! the log records, the item on the `setup_fault` event, that item's
//! `item_merged` and the `item_claimed` in force at it, and never by the
//! fault's words.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId};

use crate::project::Loaded;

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

/// Whether `e` is a setup fault of `seat` that stands in `log`: one that
/// records no item, or whose item has not merged after it from `seat`'s
/// claim. One recorded
/// while the seat does not run is a start that failed before its run
/// (`cmd::supervise::start`), which records no item and so stands.
pub fn stands(log: &[Event], e: &Event, seat: &AgentName) -> bool {
    match &e.structure {
        Structure::SetupFault { seat: s, about } if s == seat => {
            !about.is_some_and(|item| merged_by_after(log, item, seat, e.seq))
        }
        _ => false,
    }
}

/// Whether `log` records, after event `seq`, a merge of `item` while
/// `seat` held it: the claim in force at the merge is `seat`'s. A merge
/// of the item by a seat that claimed it after `seat` released it is
/// that seat's work, and leaves `seat`'s fault standing.
fn merged_by_after(log: &[Event], item: ItemId, seat: &AgentName, seq: u64) -> bool {
    log.iter().any(|e| {
        e.seq > seq
            && matches!(&e.structure, Structure::ItemMerged { item: i, .. } if *i == item)
            && claimant_at(log, item, e.seq) == Some(seat)
    })
}

/// The seat whose claim of `item` is the latest before event `seq` in
/// `log`: the one that held it there, since an item merges only claimed.
fn claimant_at(log: &[Event], item: ItemId, seq: u64) -> Option<&AgentName> {
    log.iter()
        .take_while(|e| e.seq < seq)
        .filter_map(|e| match &e.structure {
            Structure::ItemClaimed { item: i, agent } if *i == item => Some(agent),
            _ => None,
        })
        .last()
}
