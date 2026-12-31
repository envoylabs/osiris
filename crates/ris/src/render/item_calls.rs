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

/// What `ris claim` prints when it claims `item`: the line that says so,
/// then `brief`. Where the brief said that cited code had changed and the
/// record `ris metrics` counts such claims by was not written,
/// `not_recorded` is why, and a last line says that the count leaves this
/// claim out; the claim stands either way.
pub fn claim_printed(item: ItemId, brief: &str, not_recorded: Option<&str>) -> String {
    let gap = not_recorded.map(|why| {
        format!(
            "\nnot recorded: that this brief showed changed cited code ({why}); the claim \
             stands, and `ris metrics` does not count it among claims shown cited change"
        )
    });
    format!("{}\n{brief}{}", claimed(item), gap.unwrap_or_default())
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

/// What `ris checkpoint take` prints of what it took in (`t`): that no
/// checkpoint stands, that the worktree held its work already, or the
/// checkpoints taken in, with what the seat does next where the last
/// left files with conflicts and where more are still to take.
pub fn checkpoint_taken(t: &crate::schema::CheckpointTaken) -> String {
    let item = t.item;
    if !t.stands {
        return format!("{item} has no checkpoint: nothing to take in");
    }
    if t.taken.is_empty() {
        return format!(
            "{item}: the log says your worktree holds its checkpoint's work already; nothing \
             taken in"
        );
    }
    let commits = |of: &[String]| {
        crate::render::comma_list(&of.iter().map(|c| crate::git::short(c)).collect::<Vec<_>>())
    };
    let again = if t.left.is_empty() {
        String::new()
    } else {
        format!(
            ", then run `ris checkpoint take {item}` again for {}",
            commits(&t.left)
        )
    };
    let next = if !t.conflicts.is_empty() {
        format!(
            "put right {}, which git could not merge and left with its conflict markers{again}",
            crate::render::comma_list(&t.conflicts)
        )
    } else {
        "carry the work on; the item still lands as one commit of yours".to_owned()
    };
    format!(
        "{item}: took in checkpoint {}; its work is in your worktree, uncommitted\n  next: {next}",
        commits(&t.taken)
    )
}

/// The line `ris release` prints when it releases `item`.
pub fn released(item: ItemId) -> String {
    format!("{} it is ready again", released_from(item))
}

#[cfg(test)]
#[path = "tests/item_calls.rs"]
mod tests;
