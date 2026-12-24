//! The lines `ris claim`, `ris merge` and `ris release` print when they
//! succeed, and how the lines they print when they fail begin, stated
//! once: the commands print them, and an adapter reads a run's output
//! for them to tell whether a seat's call succeeded
//! (`crate::adapter::ItemCall`).

//! A refusal begins with `ris_core::refusal::REFUSED`, stated where the
//! core makes its refusals.

use ris_core::ids::ItemId;
use ris_core::primitives::CheckStage;

/// What an item becomes when its checks of `stage` pass: `done`, or
/// `merged`. A failure of those checks prints it ([`not_become`]), and
/// a command's JSON error gives it as the stage.
pub fn became(stage: CheckStage) -> &'static str {
    match stage {
        CheckStage::Done => "done",
        CheckStage::Merge => "merged",
    }
}

/// The words the line `ris done` or `ris merge` prints when `item`'s
/// checks of `stage` fail begin with, before the count of checks that
/// failed.
pub fn not_become(item: ItemId, stage: CheckStage) -> String {
    format!("{item} not {}", became(stage))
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
