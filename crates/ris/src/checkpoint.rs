//! Checkpoints: the work a seat left unfinished when its run ended on
//! its agent tool's usage limit, kept as a commit on a branch named for
//! the item it held, so that another seat can build on it and a release
//! does not leave it behind.
//!
//! ris makes the commit with git, and no agent does. It is made beside
//! the seat's work and not of it: the seat's branch, its worktree and
//! its index stay as they are. It is no item's commit, since its message
//! carries no `Item:` trailer, so `ris merge` does not take it. The
//! latest checkpoint of an item stands, and its branch is removed when
//! the item merges.

use std::path::{Path, PathBuf};

use ris_core::event::Structure;
use ris_core::ids::{AgentName, ItemId};
use ris_core::primitives::ItemState;
use ris_core::text::Policy;

use crate::exits::Hit;
use crate::git::{git, git_with_index};
use crate::project::Loaded;
use crate::runner::RunEnd;
use crate::schema;

/// The branch that holds the checkpoint of `item`.
pub fn branch(item: ItemId) -> String {
    format!("checkpoint/{item}")
}

/// The items a checkpoint is due for when `seat`'s run ended as `end`
/// says, the log being `l`: those the seat has in hand of which no
/// commit stands to be read (`State::commit_stands`), where the run
/// ended on a usage limit, and none for any other end. So one is due
/// for an item the seat has claimed, and for one it finished whose
/// merge was refused, which it was rebasing or putting right: the
/// change of either is only in the seat's worktree. An item handed over
/// with no merge refused since is not among them: its commit stands on
/// the seat's branch. The log decides, and never what the worktree
/// holds.
pub fn due(end: &RunEnd, l: &Loaded, seat: &AgentName) -> Vec<ItemId> {
    if !matches!(end, RunEnd::UsageLimit { .. }) {
        return Vec::new();
    }
    l.state
        .in_hand(seat)
        .filter(|i| !l.state.commit_stands(i))
        .map(|i| i.id)
        .collect()
}

/// A checkpoint as made: its commit, and whether the worktree held an
/// unfinished rebase or unmerged paths, which it leaves there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub commit: String,
    pub left_unmerged: bool,
}

/// Why no checkpoint was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotMade {
    /// Its commit fails the scan a commit must pass to merge.
    Scan(Vec<Hit>),
    /// Git could not make it, with what git said.
    Git(String),
}

impl NotMade {
    /// The reason in words, with where the scan failed or what git
    /// said. A scan's hit names its place and its kind, never what it
    /// found.
    pub fn why(&self) -> String {
        match self {
            Self::Scan(hits) => format!(
                "{}: {}",
                self.plain(),
                hits.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Self::Git(said) => format!(
                "{}: {}",
                self.plain(),
                said.lines().next().unwrap_or_default()
            ),
        }
    }

    /// The reason with nothing taken from outside ris in it, for where
    /// [`NotMade::why`] cannot be recorded: what git said may itself
    /// fail the scan of the log's text.
    pub fn plain(&self) -> &'static str {
        match self {
            Self::Scan(_) => "its commit fails the scan a commit must pass",
            Self::Git(_) => "git could not make its commit",
        }
    }
}

/// What a checkpoint's commit says of itself: the item and the seat it
/// is from, and what it holds. It carries no `Item:` trailer, so it
/// names no item as a merge reads one (`crate::checks::named_item`).
pub fn message(item: ItemId, seat: &str, left_unmerged: bool) -> String {
    let holds = if left_unmerged {
        "It holds what the seat's branch held. The seat's worktree had an unfinished \
         rebase or unmerged paths: they are left there and are not in this commit."
    } else {
        "It holds what the seat had committed, and the changed and the new files of \
         its worktree."
    };
    format!(
        "chore(checkpoint): unfinished work on {item} from {seat}\n\n\
         A checkpoint ris made when the run of seat {seat} ended on a usage limit \
         while it held {item}.\n{holds}\n\
         It is no item's commit, and ris merge does not take it."
    )
}

/// What a checkpoint is made on in the worktree at `dir`: the commit it
/// follows, and whether the worktree's files are left out of it. With a
/// rebase unfinished there, it follows the commit the rebase started
/// from, which the seat's branch still names, and leaves the files out;
/// with unmerged paths and no rebase, it follows the worktree's head and
/// leaves them out; otherwise it follows the head and takes them.
fn stands_on(dir: &Path) -> Result<(String, bool), String> {
    if let Some(rebase) = crate::git::unfinished_rebase(dir) {
        return Ok((rebase.orig_head, true));
    }
    let unmerged = git(dir, &["ls-files", "--unmerged"])?;
    Ok((crate::git::head(dir)?, !unmerged.is_empty()))
}

/// The tree of the worktree at `dir` as it stands: every file git tracks
/// there or would pick up, as `git add --all` stages them, in an index
/// of its own beside the worktree's, which it starts as a copy of so
/// that git reads only the files that changed. The worktree's own index
/// is not written. Where there is none to copy, git starts from an
/// empty one and reads every file.
fn worktree_tree(dir: &Path) -> Result<String, String> {
    let beside = |name: &str| {
        git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-path", name],
        )
        .map(PathBuf::from)
    };
    let (own, index) = (beside("index")?, beside("ris-checkpoint-index")?);
    let _ = std::fs::copy(&own, &index);
    let tree = git_with_index(dir, &index, &["add", "--all"])
        .and_then(|_| git_with_index(dir, &index, &["write-tree"]));
    let _ = std::fs::remove_file(&index);
    tree
}

/// Make the checkpoint of `item` from the worktree at `dir`, where
/// `seat` worked it: a commit of what the worktree holds
/// ([`stands_on`], [`worktree_tree`]), scanned under `policy` as a merge
/// scans a commit (`crate::exits::scan_commit`), and then the tip of the
/// item's branch ([`branch`]), in place of any checkpoint made before.
/// A commit that fails the scan is at the tip of no branch. The seat's
/// branch, worktree and index are not written.
pub fn make(dir: &Path, item: ItemId, seat: &str, policy: &Policy) -> Result<Made, NotMade> {
    let (base, left_unmerged) = stands_on(dir).map_err(NotMade::Git)?;
    let tree = if left_unmerged {
        git(dir, &["rev-parse", &format!("{base}^{{tree}}")])
    } else {
        worktree_tree(dir)
    }
    .map_err(NotMade::Git)?;
    let message = message(item, seat, left_unmerged);
    let commit =
        git(dir, &["commit-tree", &tree, "-p", &base, "-m", &message]).map_err(NotMade::Git)?;
    let hits = crate::exits::scan_commit(dir, &commit, &message, policy)
        .map_err(|e| NotMade::Git(e.to_string()))?;
    if !hits.is_empty() {
        return Err(NotMade::Scan(hits));
    }
    git(
        dir,
        &[
            "update-ref",
            "-m",
            &format!("ris checkpoint {item}"),
            &format!("refs/heads/{}", branch(item)),
            &commit,
        ],
    )
    .map_err(NotMade::Git)?;
    Ok(Made {
        commit,
        left_unmerged,
    })
}

/// Remove the branch of `item`'s checkpoint from the repository at
/// `root`, where it has one: the item has merged, and its work is on the
/// branch merges land on. A branch git does not remove is left, and
/// nothing names it: no checkpoint stands for a merged item
/// ([`standing`]).
pub fn remove(root: &Path, item: ItemId) {
    let name = branch(item);
    if crate::git::branch_exists(root, &name) {
        let _ = git(root, &["update-ref", "-d", &format!("refs/heads/{name}")]);
    }
}

/// The checkpoint that stands for `item` in the log `l`: the latest
/// made, until the item merges.
pub fn standing(l: &Loaded, item: ItemId) -> Option<schema::Checkpoint> {
    unmerged(l, item)?;
    l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::CheckpointMade {
            item: i,
            seat,
            commit,
            left_unmerged,
        } if *i == item => Some(schema::Checkpoint {
            item,
            branch: branch(item),
            seat: seat.clone(),
            commit: commit.clone(),
            left_unmerged: *left_unmerged,
        }),
        _ => None,
    })
}

/// Why the latest attempt at a checkpoint of `item` made none, in the
/// log `l`: `None` where the latest made one, none was tried, or the
/// item has merged.
pub fn refused(l: &Loaded, item: ItemId) -> Option<String> {
    unmerged(l, item)?;
    l.log
        .iter()
        .rev()
        .find_map(|e| match &e.structure {
            Structure::CheckpointMade { item: i, .. } if *i == item => Some(None),
            Structure::CheckpointRefused { item: i, .. } if *i == item => {
                Some(Some(l.text(e.seq, "why").to_owned()))
            }
            _ => None,
        })
        .flatten()
}

/// The checkpoints that stand for the items `seat` has in hand
/// (`State::in_hand`), in the items' order.
pub fn standing_for(l: &Loaded, seat: &AgentName) -> Vec<schema::Checkpoint> {
    l.state
        .in_hand(seat)
        .filter_map(|i| standing(l, i.id))
        .collect()
}

/// The items `seat` has in hand of which the latest attempt at a
/// checkpoint made none ([`refused`]), each with why, in the items'
/// order.
pub fn refused_for(l: &Loaded, seat: &AgentName) -> Vec<schema::CheckpointRefused> {
    l.state
        .in_hand(seat)
        .filter_map(|i| refused(l, i.id).map(|why| schema::CheckpointRefused { item: i.id, why }))
        .collect()
}

/// `item`, where the log `l` holds it and it has not merged.
pub(crate) fn unmerged(l: &Loaded, item: ItemId) -> Option<ItemId> {
    let state = &l.state.items.get(&item)?.state;
    (!matches!(state, ItemState::Merged { .. })).then_some(item)
}

/// A checkpoint in words, as the brief, `ris show` and `ris status` say
/// it: its branch, whose work it is and what it holds.
pub fn said(c: &schema::Checkpoint) -> String {
    let short = crate::git::short(&c.commit.0);
    if c.left_unmerged {
        format!(
            "branch {} ({short}) holds what {}'s branch held when its run ended on a usage \
             limit; its worktree had an unfinished rebase or unmerged paths, which are left \
             there and are not in it",
            c.branch, c.seat
        )
    } else {
        format!(
            "branch {} ({short}) holds the work {} left unfinished when its run ended on a \
             usage limit: what it had committed, and the changed and new files of its worktree",
            c.branch, c.seat
        )
    }
}

#[cfg(test)]
#[path = "tests/checkpoint.rs"]
mod tests;
