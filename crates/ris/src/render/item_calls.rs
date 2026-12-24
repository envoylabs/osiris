//! The lines `ris claim`, `ris merge` and `ris release` print when they
//! succeed, and how the lines they print when they fail begin, stated
//! once: the commands print them, and an adapter reads a run's output
//! for them to tell whether a seat's call succeeded
//! (`crate::adapter::ItemCall`).

use ris_core::ids::ItemId;

/// The word a refusal ris prints begins with: a command's
/// (`refused: ...`) and the hook's (`refused by osiris: ...`).
pub const REFUSED: &str = "refused";

/// The words the line `ris done` or `ris merge` prints when `item`'s
/// checks fail begin with, `stage` being what the item did not become
/// (`done` or `merged`), before the count of checks that failed.
pub fn not_become(item: ItemId, stage: &str) -> String {
    format!("{item} not {stage}")
}

/// The first line `ris claim` prints when it claims `item`.
pub fn claimed(item: ItemId) -> String {
    format!("claimed {item}")
}

/// The words the line `ris merge` prints when `item` lands begin with,
/// before the commit it landed at.
pub fn merged_at(item: ItemId) -> String {
    format!("{item} merged at ")
}

/// The line `ris merge` prints when `item` lands at `commit`.
pub fn merged(item: ItemId, commit: &str) -> String {
    format!("{}{commit}", merged_at(item))
}

/// The words the line `ris release` prints when it releases `item`
/// begin with.
pub fn released_from(item: ItemId) -> String {
    format!("released {item};")
}

/// The line `ris release` prints when it releases `item`.
pub fn released(item: ItemId) -> String {
    format!("{} it is ready again", released_from(item))
}
