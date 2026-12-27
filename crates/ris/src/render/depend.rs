//! What ris says of the dependencies it recorded for an item
//! (`ris item depend`).

use ris_core::ids::ItemId;

use crate::schema::ItemDepends;

/// The item and every item it now depends on, those it depended on
/// before with those just added; then, where a dependency has not
/// merged, what it waits on; then, where a seat holds it, what that seat
/// does next.
pub fn recorded(r: &ItemDepends) -> String {
    let item = r.item;
    let waits = (!r.waiting_on.is_empty()).then(|| {
        format!(
            "  waits on {}: `ris ready` leaves it out until {} merged",
            listed(&r.waiting_on),
            if r.waiting_on.len() == 1 {
                "it has"
            } else {
                "each has"
            }
        )
    });
    let next = r.holder.as_ref().map(|holder| {
        format!("  next: {holder} holds it, and releases it with `ris release {item}`")
    });
    std::iter::once(format!("{item} depends on {}", listed(&r.depends_on)))
        .chain(waits)
        .chain(next)
        .collect::<Vec<_>>()
        .join("\n")
}

fn listed(items: &[ItemId]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
#[path = "tests/depend.rs"]
mod tests;
