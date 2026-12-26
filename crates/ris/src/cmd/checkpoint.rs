//! `ris checkpoint`: a seat takes the work of an item's checkpoint
//! (`ris::checkpoint`) into its worktree, and the log records that it
//! did.

use std::path::Path;

use ris::checkpoint::{self, Took};
use ris::project::{Appended, CliError, Project};
use ris::render::Output;
use ris_core::command::{Command, apply};
use ris_core::ids::{Actor, CommitHash, ItemId};

use super::agent_only;

/// `ris checkpoint take`: put the work of `item`'s checkpoint in the
/// worktree the command runs in.
pub(crate) fn take(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    take_into(p, actor, item, &std::env::current_dir()?)
}

/// Put the work of the checkpoint that stands for `item` in the worktree
/// at `dir`, the seat's that runs the command, uncommitted: each
/// checkpoint the log does not say that worktree holds
/// (`checkpoint::to_take`), in order, each recorded as taken in once git
/// has put its work there. One that leaves files with conflicts is
/// recorded too, its work being there for the seat to put right, and
/// ends the run before the next, which the command takes in when it is
/// run again. The core refuses a seat that does not hold the item before
/// git is asked anything, and a worktree with unmerged paths, of which
/// git writes no tree, is refused.
pub(crate) fn take_into(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    dir: &Path,
) -> Result<Output, CliError> {
    let seat = agent_only(actor)?;
    let l = p.load()?;
    let record = |commit: &str| Command::CheckpointTake {
        item,
        seat: seat.clone(),
        commit: CommitHash(commit.to_owned()),
    };
    let Some(pending) = checkpoint::to_take(&l, item, &seat) else {
        return Ok(said(item, false, &[], &[], &[]));
    };
    if let Some(first) = pending.first() {
        apply(&l.state, &record(first))?;
        if checkpoint::unmerged(dir).map_err(CliError::Other)? {
            return Err(CliError::Other(format!(
                "your worktree has unmerged paths, so {item}'s checkpoint is not taken in\n  \
                 next: put right the paths `git status` shows unmerged, `git add` them, and \
                 run `ris checkpoint take {item}` again"
            )));
        }
    }
    let (took, _) = pending.iter().try_fold(
        (Vec::new(), Appended::none()),
        |(took, appended): (Vec<Took>, Appended), commit| {
            if matches!(took.last(), Some(Took::Conflicts(_))) {
                return Ok((took, appended));
            }
            let one = checkpoint::take_in(dir, commit).map_err(|git| not_taken(item, &git))?;
            let (_, _, appended) = p.run_after(&appended, &record(commit))?;
            Ok::<_, CliError>((took.into_iter().chain([one]).collect(), appended))
        },
    )?;
    let (taken, left) = pending.split_at(took.len());
    let conflicts = match took.last() {
        Some(Took::Conflicts(files)) => files.as_slice(),
        _ => &[],
    };
    Ok(said(item, true, taken, conflicts, left))
}

/// The refusal of a checkpoint of `item` that git did not put in the
/// worktree, with the first line of what `git` said.
fn not_taken(item: ItemId, git: &str) -> CliError {
    CliError::Other(format!(
        "git did not take {item}'s checkpoint in: {}\n  next: `git status` shows what your \
         worktree holds; nothing of that checkpoint is recorded as taken in",
        git.lines().next().unwrap_or("it gave no reason")
    ))
}

/// What `ris checkpoint take` gives back for `item`: whether a
/// checkpoint `stands` for it, the checkpoints the run took in
/// (`taken`), the files the last of them left with `conflicts`, and the
/// checkpoints still to take (`left`).
fn said(
    item: ItemId,
    stands: bool,
    taken: &[String],
    conflicts: &[String],
    left: &[String],
) -> Output {
    let data = ris::schema::CheckpointTaken {
        item,
        stands,
        taken: taken.to_vec(),
        conflicts: conflicts.to_vec(),
        left: left.to_vec(),
    };
    Output::of(ris::render::item_calls::checkpoint_taken(&data), &data)
}

#[cfg(test)]
#[path = "tests/checkpoint.rs"]
mod tests;
