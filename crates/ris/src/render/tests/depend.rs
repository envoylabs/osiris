use ris_core::ids::{AgentName, ItemId};

use super::recorded;
use crate::schema::ItemDepends;

fn depends(added: &[u32], waiting_on: &[u32], holder: Option<&str>) -> ItemDepends {
    after(&[], added, waiting_on, holder)
}

/// What the command gives back for an item that depended on `before`
/// and was given `added`.
fn after(before: &[u32], added: &[u32], waiting_on: &[u32], holder: Option<&str>) -> ItemDepends {
    let ids = |ns: &[u32]| ns.iter().map(|n| ItemId(*n)).collect::<Vec<_>>();
    ItemDepends {
        item: ItemId(7),
        added: ids(added),
        depends_on: ids(&[before, added].concat()),
        waiting_on: ids(waiting_on),
        holder: holder.map(|h| AgentName(h.to_owned())),
    }
}

/// The first line lists every dependency the item has, not only those
/// just added: an item that depended on I-2 and is given I-3 depends on
/// both.
#[test]
fn an_earlier_dependency_is_listed_with_the_one_added() {
    assert_eq!(
        recorded(&after(&[2], &[3], &[3], None)),
        "I-7 depends on I-2, I-3\n  waits on I-3: `ris ready` leaves it out until it has merged"
    );
}

/// A dependency that has merged holds nothing back, so only the
/// dependency is said.
#[test]
fn a_dependency_already_merged_is_one_line() {
    assert_eq!(recorded(&depends(&[3], &[], None)), "I-7 depends on I-3");
}

/// One not merged is said to hold the item out of `ris ready`, one or
/// several.
#[test]
fn an_unmerged_dependency_is_said_to_hold_the_item_out_of_ready() {
    assert_eq!(
        recorded(&depends(&[3], &[3], None)),
        "I-7 depends on I-3\n  waits on I-3: `ris ready` leaves it out until it has merged"
    );
    assert_eq!(
        recorded(&depends(&[3, 4], &[3, 4], None)),
        "I-7 depends on I-3, I-4\n  \
         waits on I-3, I-4: `ris ready` leaves it out until each has merged"
    );
}

/// Where a seat holds the item, the last line says that it releases it.
#[test]
fn a_held_item_is_to_be_released_by_its_holder() {
    assert_eq!(
        recorded(&depends(&[3], &[3], Some("heron"))),
        "I-7 depends on I-3\n  \
         waits on I-3: `ris ready` leaves it out until it has merged\n  \
         next: heron holds it, and releases it with `ris release I-7`"
    );
}
