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
//!
//! A seat takes a checkpoint's work into its worktree with `ris
//! checkpoint take` ([`take_in`]), and the log records that it did. A
//! later checkpoint of a worktree the log says holds the one it replaces
//! ([`held`]) has that work in its own tree. Any other keeps the one it
//! replaces among its parents, so an earlier seat's work stays reachable
//! from the branch after another seat's checkpoint is made, and the seat
//! that takes it in takes the kept one in after it.

use std::path::{Path, PathBuf};

use ris_core::event::Structure;
use ris_core::ids::{AgentName, ItemId};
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
/// says, the log being `l`: those in hand that wait for the seat
/// (`State::to_finish`), where the run ended on a usage limit, and none
/// for any other end. So one is due for an item the seat has claimed,
/// and for one it finished whose merge was refused, which it was
/// rebasing or putting right: the change of either is only in the
/// seat's worktree. An item handed over with no merge refused since is
/// not among them: its commit stands on the seat's branch. The log
/// decides, and never what the worktree holds.
pub fn due(end: &RunEnd, l: &Loaded, seat: &AgentName) -> Vec<ItemId> {
    if !matches!(end, RunEnd::UsageLimit { .. }) {
        return Vec::new();
    }
    l.state.to_finish(seat).map(|i| i.id).collect()
}

/// A checkpoint as made: its commit, whether the worktree held an
/// unfinished rebase or unmerged paths, which it leaves there, and the
/// checkpoint made before it that it keeps as its second parent
/// ([`earlier`]), where it keeps one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub commit: String,
    pub left_unmerged: bool,
    pub keeps: Option<String>,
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
/// is from, what it holds, and the checkpoint before it that it keeps as
/// its second parent, `earlier`, where it has one ([`earlier`]). It
/// carries no `Item:` trailer, so it names no item as a merge reads one
/// (`crate::checks::named_item`).
pub fn message(item: ItemId, seat: &str, left_unmerged: bool, earlier: Option<&str>) -> String {
    let holds = if left_unmerged {
        "It holds what the seat's branch held. The seat's worktree had an unfinished \
         rebase or unmerged paths: they are left there and are not in this commit."
    } else {
        "It holds what the seat had committed, and the changed and the new files of \
         its worktree."
    };
    let kept = earlier.map_or_else(String::new, |c| {
        format!(
            "Its second parent is the checkpoint of {item} made before it, {}, which it \
             keeps: that work is there, and this commit's tree may not hold it.\n",
            crate::git::short(c)
        )
    });
    format!(
        "chore(checkpoint): unfinished work on {item} from {seat}\n\n\
         A checkpoint ris made when the run of seat {seat} ended on a usage limit \
         while it held {item}.\n{holds}\n{kept}\
         It is no item's commit, and ris merge does not take it."
    )
}

/// The checkpoint of `item` that a new one made on `base` keeps as its
/// second parent: the tip of the item's branch ([`branch`]), where the
/// branch is there, `base` is not that tip or a commit descended from
/// it, and the tip is not `in_tree`, the checkpoint whose work the new
/// one's tree holds ([`in_tree`]). A seat that merged the earlier
/// checkpoint in has it in its history already, and a checkpoint whose
/// tree is that of a worktree holding the earlier work has that work.
/// Any other has neither, and without the parent the earlier work, which
/// a passed-on item's first seat no longer holds in its worktree
/// (`crate::pass_on`), would be reachable only from the branch's reflog.
fn earlier(dir: &Path, item: ItemId, base: &str, in_tree: Option<&str>) -> Option<String> {
    crate::git::branch_tip(dir, &branch(item))
        .ok()
        .filter(|tip| in_tree != Some(tip.as_str()) && !crate::git::is_ancestor(dir, tip, base))
}

/// The checkpoint whose work the tree of a new checkpoint holds: `holds`,
/// the one the log says the worktree holds ([`held`]), where the new
/// checkpoint's tree is the worktree's. A checkpoint that leaves the
/// worktree's files out (`left_unmerged`, [`stands_on`]) has the tree of
/// the commit it follows, and that work, which the worktree holds
/// uncommitted, is not in it.
fn in_tree(holds: Option<&str>, left_unmerged: bool) -> Option<&str> {
    holds.filter(|_| !left_unmerged)
}

/// The commits of `item`'s checkpoints whose work the worktree of `seat`
/// holds, as the log `l` records it: those ris made of that worktree
/// (`CheckpointMade`) and those the seat took into it
/// (`CheckpointTaken`), since ris last passed the item on from the seat,
/// which puts its worktree back (`crate::pass_on::put_back`). A squash
/// leaves no trace in git, and two trees cannot tell work taken in and
/// then changed from work written apart, so the log is what says it.
pub fn in_worktree(l: &Loaded, item: ItemId, seat: &AgentName) -> Vec<String> {
    let passed_on = |s: &Structure| matches!(s, Structure::ItemPassedOn { item: i, seat: by, .. } if *i == item && by == seat);
    l.log
        .iter()
        .rev()
        .take_while(|e| !passed_on(&e.structure))
        .filter_map(|e| match &e.structure {
            Structure::CheckpointMade {
                item: i,
                seat: by,
                commit,
                ..
            }
            | Structure::CheckpointTaken {
                item: i,
                seat: by,
                commit,
            } if *i == item && by == seat => Some(commit.0.clone()),
            _ => None,
        })
        .collect()
}

/// The checkpoints of `item` whose work the one that stands
/// ([`standing`]) holds or keeps, as commits, in the order to take them
/// in: the standing one, then the one it keeps, then the one that one
/// keeps, and so on through the log `l`'s `CheckpointMade` events, to
/// one that keeps nothing. A checkpoint keeps the one before it because
/// its own tree does not hold that one's work ([`earlier`]), so a run of
/// them, each keeping the one before, holds the work of all, and of no
/// fewer. `None` where no checkpoint stands. Each kept checkpoint is a
/// parent of the one that keeps it, so the run has no cycle.
pub fn chain(l: &Loaded, item: ItemId) -> Option<Vec<String>> {
    let stands = standing(l, item)?;
    Some(std::iter::successors(Some(stands.commit.0), |commit| kept_by(l, item, commit)).collect())
}

/// The checkpoint of `item` that the checkpoint `commit` keeps, as the
/// log `l` records its making, where it keeps one.
fn kept_by(l: &Loaded, item: ItemId, commit: &str) -> Option<String> {
    l.log
        .iter()
        .find_map(|e| match &e.structure {
            Structure::CheckpointMade {
                item: i,
                commit: c,
                keeps,
                ..
            } if *i == item && c.0 == commit => Some(keeps.as_ref().map(|k| k.0.clone())),
            _ => None,
        })
        .flatten()
}

/// The checkpoints of `item` whose work the worktree of `seat` has yet
/// to take in to hold all the work of the one that stands ([`standing`]),
/// as commits, in the order to take them: those of its [`chain`],
/// without those the log `l` says the worktree holds ([`in_worktree`]).
/// `None` where no checkpoint stands.
pub fn to_take(l: &Loaded, item: ItemId, seat: &AgentName) -> Option<Vec<String>> {
    let has = in_worktree(l, item, seat);
    chain(l, item).map(|all| {
        all.into_iter()
            .filter(|commit| !has.contains(commit))
            .collect()
    })
}

/// The checkpoint that stands for `item` ([`standing`]), where the log
/// `l` says the worktree of `seat` holds all its work, with nothing of
/// it left to take in ([`to_take`]). A checkpoint made of that worktree's
/// files then holds that work in its tree, and keeps nothing; one that
/// leaves the files out keeps it ([`in_tree`], [`earlier`]).
pub fn held(l: &Loaded, item: ItemId, seat: &AgentName) -> Option<String> {
    to_take(l, item, seat)
        .filter(Vec::is_empty)
        .and_then(|_| standing(l, item))
        .map(|stands| stands.commit.0)
}

/// What taking a checkpoint in left in a worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Took {
    /// Its work, whole.
    Whole,
    /// Its work, with these files holding git's conflict markers, for
    /// the seat to put right. The index holds them as it holds the
    /// rest, so `git status` does not say they are unmerged.
    Conflicts(Vec<String>),
}

/// Put the work of the checkpoint `commit` in the worktree at `dir`,
/// uncommitted, as a squash of it would, so that the item it belongs to
/// still lands as one commit of its seat's: what the worktree holds
/// ([`worktree_tree`]) is merged with the checkpoint as trees
/// (`crate::git::merge_trees`), from where the worktree's branch and the
/// checkpoint part, and the worktree and its index are then made the
/// tree that gives. The worktree's head is not moved.
///
/// It is not `git merge --squash`: git refuses that while the index
/// holds changes, as it does once a first checkpoint is taken in, and
/// with `--autostash` it leaves what it stashed in the stash, which the
/// worktrees share, where the merge or the putting back meets a
/// conflict. Merged as trees, what the worktree held is in the result,
/// conflicts and all, and nothing is put aside.
///
/// The worktree's side of the merge is a commit ris makes of that tree,
/// which no branch names. For a worktree with no unmerged path
/// ([`unmerged`]), of which git writes no tree. An error is git's words,
/// or that git could not merge trees, as one older than 2.38 cannot.
pub fn take_in(dir: &Path, commit: &str) -> Result<Took, String> {
    let head = crate::git::head(dir)?;
    let holds = worktree_tree(dir)?;
    let said = "ris: what a worktree held as it took a checkpoint in";
    let ours = git(dir, &["commit-tree", &holds, "-p", &head, "-m", said])?;
    let merged = crate::git::merge_trees(dir, &ours, commit)
        .ok_or("git could not merge the trees: `git merge-tree --write-tree` needs git 2.38")?;
    let source = format!("--source={}", merged.tree);
    git(
        dir,
        &["restore", &source, "--staged", "--worktree", "--", ":/"],
    )?;
    Ok(merged.conflicts.map_or(Took::Whole, Took::Conflicts))
}

/// Whether the index of the worktree at `dir` holds a path git could
/// not merge.
pub fn unmerged(dir: &Path) -> Result<bool, String> {
    git(dir, &["ls-files", "--unmerged"]).map(|paths| !paths.is_empty())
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
    Ok((crate::git::head(dir)?, unmerged(dir)?))
}

/// A directory made new for one checkpoint's index, under the system's
/// temporary directory, for its user alone. A checkpoint is made with
/// the person's rights, outside any seat's sandbox, of a worktree whose
/// seat could write its git directory: so nothing the checkpoint writes
/// is at a place a seat could have prepared. The name carries 128 bits
/// from the operating system's random source, which no seat can know
/// before the directory is there, and `create` fails where anything
/// stands at the name, a link included, so the directory is empty and
/// this call's own.
fn fresh_dir() -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    let half = || getrandom::u64().map_err(|e| e.to_string());
    let name = format!("ris-checkpoint-{:016x}{:016x}", half()?, half()?);
    let dir = std::env::temp_dir().join(name);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Start the index at `index` as a copy of the worktree's own, `own`,
/// so that git reads only the files that changed. Nothing is written
/// through a link: the file is made new, which fails where anything
/// stands at `index`, so a link left there is not followed. Nothing is
/// read through one either: where `own` is no regular file (none is
/// there, or a link is), no index is made, and git starts from an empty
/// one and reads every file.
///
/// The copy is given the modified time of `own`. Without it, an edit
/// made in the second the worktree's index was last written, which
/// keeps the file's size, is left out of the checkpoint: the test
/// `a_checkpoint_holds_an_edit_made_in_the_second_its_index_was_written`
/// in `crates/ris/src/tests/checkpoint.rs` shows it, failing with the
/// old content in the checkpoint when the time is not copied (run
/// against git 2.50.1). That git does so because it compares by
/// content an entry whose recorded time is not earlier than its index
/// file's modified time, and by size and time otherwise, is an
/// account of that behaviour not checked against git's documentation.
fn start_index(own: &Path, index: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let Some(written) = own
        .symlink_metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
    else {
        return Ok(());
    };
    let bytes = std::fs::read(own)?;
    // Mutable by interface: `std::io::Write::write_all` writes through
    // `&mut self`.
    let mut file = std::fs::File::create_new(index)?;
    file.write_all(&bytes)?;
    file.set_modified(written.modified()?)
}

/// The tree of the worktree at `dir` as it stands: every file git tracks
/// there or would pick up, as `git add --all` stages them, in an index
/// of its own in a directory made for it ([`fresh_dir`]), started as a
/// copy of the worktree's ([`start_index`]). The worktree's own index
/// is not written, and nothing is written in the worktree's git
/// directory, which its seat may write.
fn worktree_tree(dir: &Path) -> Result<String, String> {
    let own = git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )
    .map(PathBuf::from)?;
    let apart = fresh_dir()?;
    let index = apart.join("index");
    let tree = start_index(&own, &index)
        .map_err(|e| e.to_string())
        .and_then(|()| git_with_index(dir, &index, &["add", "--all"]))
        .and_then(|_| git_with_index(dir, &index, &["write-tree"]));
    let _ = std::fs::remove_dir_all(&apart);
    tree
}

/// Make the checkpoint of `item` from the worktree at `dir`, where
/// `seat` worked it: a commit of what the worktree holds
/// ([`stands_on`], [`worktree_tree`]), scanned under `policy` as a merge
/// scans a commit (`crate::exits::scan_commit`), and then the tip of the
/// item's branch ([`branch`]), in place of any checkpoint made before,
/// which it keeps as its second parent ([`earlier`]) unless that one is
/// `holds`, the checkpoint whose work the log says the worktree holds
/// ([`held`]), and the new one's tree is the worktree's ([`in_tree`]).
/// A commit that fails the scan is at the tip of no branch.
/// The seat's branch, worktree and index are not written.
pub fn make(
    dir: &Path,
    item: ItemId,
    seat: &str,
    holds: Option<&str>,
    policy: &Policy,
) -> Result<Made, NotMade> {
    let (base, left_unmerged) = stands_on(dir).map_err(NotMade::Git)?;
    let tree = if left_unmerged {
        git(dir, &["rev-parse", &format!("{base}^{{tree}}")])
    } else {
        worktree_tree(dir)
    }
    .map_err(NotMade::Git)?;
    let earlier = earlier(dir, item, &base, in_tree(holds, left_unmerged));
    let message = message(item, seat, left_unmerged, earlier.as_deref());
    let parents = std::iter::once(base.as_str())
        .chain(earlier.as_deref())
        .flat_map(|c| ["-p", c]);
    let args: Vec<&str> = ["commit-tree", tree.as_str()]
        .into_iter()
        .chain(parents)
        .chain(["-m", message.as_str()])
        .collect();
    let commit = git(dir, &args).map_err(NotMade::Git)?;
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
        keeps: earlier,
    })
}

/// Remove the branch of `item`'s checkpoint from the repository at
/// `root`, where it has one: the item is settled, having merged, so that
/// its work is on the branch merges land on, or been retired or
/// superseded, so that no seat will take its work up. A branch git does
/// not remove is left, and nothing names it: no checkpoint stands for a
/// settled item ([`standing`]).
pub fn remove(root: &Path, item: ItemId) {
    let name = branch(item);
    if crate::git::branch_exists(root, &name) {
        let _ = git(root, &["update-ref", "-d", &format!("refs/heads/{name}")]);
    }
}

/// The checkpoint that stands for `item` in the log `l`: the latest
/// made, until the item is settled: merged, retired or superseded.
pub fn standing(l: &Loaded, item: ItemId) -> Option<schema::Checkpoint> {
    unsettled(l, item)?;
    l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::CheckpointMade {
            item: i,
            seat,
            commit,
            left_unmerged,
            keeps,
        } if *i == item => Some(schema::Checkpoint {
            item,
            branch: branch(item),
            seat: seat.clone(),
            commit: commit.clone(),
            left_unmerged: *left_unmerged,
            keeps: keeps.clone(),
        }),
        _ => None,
    })
}

/// Why the latest attempt at a checkpoint of `item` made none, in the
/// log `l`: `None` where the latest made one, none was tried, or the
/// item is settled.
pub fn refused(l: &Loaded, item: ItemId) -> Option<String> {
    unsettled(l, item)?;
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

/// `item`, where the log `l` holds it and it is not settled
/// (`ris_core::primitives::ItemState::is_settled`): it has not merged, and was neither retired
/// nor superseded, so its work may still be taken up.
pub(crate) fn unsettled(l: &Loaded, item: ItemId) -> Option<ItemId> {
    (!l.state.items.get(&item)?.state.is_settled()).then_some(item)
}

/// A checkpoint in words, as the brief, `ris show` and `ris status` say
/// it: its branch, whose work it is and what it holds, and the
/// checkpoint made before it that it keeps, where it keeps one, whose
/// work its own tree may not hold.
pub fn said(c: &schema::Checkpoint) -> String {
    let keeps = c.keeps.as_ref().map_or_else(String::new, |k| {
        format!(
            "; it keeps the checkpoint made before it, {}, as its second parent, and holds that \
             one's work only where {} had taken it in",
            crate::git::short(&k.0),
            c.seat
        )
    });
    format!("{}{keeps}", holds_said(c))
}

/// What a checkpoint's own commit holds, in words.
fn holds_said(c: &schema::Checkpoint) -> String {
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
