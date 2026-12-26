//! Passing an item on: an item held by a seat whose run ended on its
//! agent tool's usage limit is returned to ready, for another seat to
//! take and build on its checkpoint (`crate::checkpoint`), where the
//! limit resets further off than `[runner] pass_on_after` says to wait,
//! or at a time its tool did not give. A limit belongs to an account
//! with a tool and not to a seat, so the seat that takes the item is in
//! practice one on another tool; no list names who may, and any seat of
//! the item's role claims it as it claims any item.
//!
//! The process that ran the agent (`ris seat start`) passes the item on
//! as the run stops, while it holds the run's lock: it records the pass
//! with a note of where the work stood, made by rule and by no agent
//! (the files the checkpoint changes and the last of the seat's own
//! words; the item's check runs are in the log already); it puts the
//! seat's worktree back on the phase branch, the work being in the
//! checkpoint; and it tells the seat so, by a handoff it reads at its
//! next start. An item is passed on only where its checkpoint was made
//! at this stop and holds the whole of the worktree: one left with an
//! unfinished rebase or unmerged paths, or of which no checkpoint was
//! made, stays with the seat, since putting its worktree back would lose
//! what only the worktree holds.

use std::path::Path;

use ris_core::event::Structure;
use ris_core::ids::{AgentName, ItemId};
use ris_core::primitives::{CheckRun, Item, ItemState};

use crate::config::PassOnAfter;
use crate::git::git;
use crate::project::Loaded;
use crate::runner::RunEnd;
use crate::schema;

/// The items to pass on from `seat`, whose run ended as `end` at `now`
/// (milliseconds since the Unix epoch), under `after`, the log being `l`
/// with the run still in it: where the run ended on a usage limit whose
/// reset `after` does not wait for (`PassOnAfter::passes_on`), each item
/// the seat has in hand, where every one of them is claimed and has a
/// checkpoint made during the run that holds the whole worktree
/// ([`kept_whole`]). None for any other end, and none where any item in
/// hand is not so: the items share the one worktree, and putting it back
/// for one would lose what only it holds of another, such as a done
/// item's commit on the seat's branch.
pub fn due(
    after: PassOnAfter,
    end: &RunEnd,
    now: u64,
    l: &Loaded,
    seat: &AgentName,
) -> Vec<ItemId> {
    let RunEnd::UsageLimit { resets_at, .. } = end else {
        return Vec::new();
    };
    let Some(&started) = l.state.running.get(seat) else {
        return Vec::new();
    };
    if !after.passes_on(*resets_at, now) {
        return Vec::new();
    }
    let passable = |i: &Item| {
        matches!(i.state, ItemState::Claimed { .. }) && kept_whole(l, i.id, seat, started)
    };
    if l.state.in_hand(seat).all(passable) {
        l.state.in_hand(seat).map(|i| i.id).collect()
    } else {
        Vec::new()
    }
}

/// Whether the latest attempt at a checkpoint of `item`, recorded after
/// the event `since`, made one of `seat`'s work that holds the whole of
/// its worktree: not one refused, one that left an unfinished rebase or
/// unmerged paths in the worktree, or one made before `since`.
fn kept_whole(l: &Loaded, item: ItemId, seat: &AgentName, since: u64) -> bool {
    l.log
        .iter()
        .rev()
        .take_while(|e| e.seq > since)
        .find_map(|e| match &e.structure {
            Structure::CheckpointMade {
                item: i,
                seat: s,
                left_unmerged,
                ..
            } if *i == item => Some(s == seat && !left_unmerged),
            Structure::CheckpointRefused { item: i, .. } if *i == item => Some(false),
            _ => None,
        })
        .unwrap_or(false)
}

/// The files the checkpoint `commit` changes from where it left the
/// phase branch `phase`, in the repository at `dir`: what the seat's
/// branch and its worktree held of the item's work.
pub fn files(dir: &Path, phase: &str, commit: &str) -> Result<Vec<String>, String> {
    let range = format!("{phase}...{commit}");
    git(dir, &["diff", "--name-only", &range]).map(|out| out.lines().map(str::to_owned).collect())
}

/// Put the worktree at `dir` back on the phase branch `phase`: its
/// branch moved to the phase branch's tip, its tracked files as they are
/// there, and the files git does not track and does not ignore removed.
/// What git ignores (a build cache) is kept. Only for a worktree whose
/// work a checkpoint holds whole, since what the reset moves past is
/// gone from the worktree.
pub fn put_back(dir: &Path, phase: &str) -> Result<(), String> {
    git(dir, &["reset", "--quiet", "--hard", phase])?;
    git(dir, &["clean", "-q", "-fd"]).map(|_| ())
}

/// What the handoff to the seat `item` was taken from says: that it was
/// returned to ready, that its work is on the checkpoint's `branch`, and
/// what became of its worktree (`put_back`, git's words where it failed).
pub fn handoff(item: ItemId, branch: &str, phase: &str, put_back: &Result<(), String>) -> String {
    let worktree = match put_back {
        Ok(()) => format!("Your worktree was put back on {phase}, holding nothing of it."),
        Err(said) => format!(
            "Your worktree could not be put back on {phase} ({}): it still holds that work, \
             which the checkpoint holds too; next, in your worktree: `git reset --hard {phase}` \
             and `git clean -fd`.",
            said.lines().next().unwrap_or("git gave no reason")
        ),
    };
    format!(
        "{item} was returned to ready when your run stopped on its usage limit, which resets \
         later than [runner] pass_on_after waits for or at a time your tool did not give, and \
         another seat may take it. You no longer hold it. Your unfinished work on it is on the \
         branch {branch}. {worktree}"
    )
}

/// Where the work on `item` stood when ris last passed it on, in the log
/// `l`: the seat it was taken from, when, the reset of that seat's limit,
/// and the note recorded with it. `None` where it was never passed on or
/// is settled: merged, retired or superseded.
pub fn standing(l: &Loaded, item: ItemId) -> Option<schema::PassedOn> {
    crate::checkpoint::unsettled(l, item)?;
    l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemPassedOn {
            item: i,
            seat,
            resets_at,
        } if *i == item => Some(schema::PassedOn {
            from: seat.clone(),
            at: e.at,
            resets_at: *resets_at,
            files: l
                .log_text(e.seq, "files")
                .map(|f| f.lines().map(str::to_owned).collect()),
            words: l.log_text(e.seq, "words").map(str::to_owned),
        }),
        _ => None,
    })
}

/// The check runs of `runs` recorded before the pass `passed`, in words:
/// each check with whether it passed, oldest first, or that none was.
pub fn checks_said(passed: &schema::PassedOn, runs: &[CheckRun]) -> String {
    let said: Vec<String> = runs
        .iter()
        .filter(|r| r.at <= passed.at)
        .map(|r| format!("{} {}", r.check, if r.passed { "passed" } else { "failed" }))
        .collect();
    if said.is_empty() {
        "none recorded".to_owned()
    } else {
        said.join(", ")
    }
}

/// The reset of the limit the item was passed on for, in words.
pub fn reset_said(passed: &schema::PassedOn) -> String {
    match passed.resets_at {
        Some(at) => format!("resets {}", crate::status::clock(at)),
        None => "resets at a time its tool did not give".to_owned(),
    }
}

/// The git commands, each as its arguments, by which a seat that takes
/// the passed-on item puts the work of its checkpoint in its worktree,
/// uncommitted: a squash of the checkpoint's `branch`, and then, where
/// the checkpoint keeps the one made before it (`keeps`, a commit), a
/// squash of that one too. Git merges the tree at the branch's tip, so
/// the first brings in nothing of a second parent whose work that tree
/// does not hold. The second is asked with `--autostash`, since git
/// refuses a merge while the index holds what the first put there.
pub fn takes_in(branch: &str, keeps: Option<&str>) -> Vec<Vec<String>> {
    let squash = |more: &[&str]| {
        ["merge", "--squash"]
            .iter()
            .chain(more)
            .map(|&word| word.to_owned())
            .collect::<Vec<String>>()
    };
    std::iter::once(squash(&[branch]))
        .chain(keeps.map(|k| squash(&["--autostash", crate::git::short(k)])))
        .collect()
}

/// How a seat that takes the passed-on item builds on its checkpoint
/// `branch`, in words, with the commands of [`takes_in`]: the squash of
/// the branch, and, where the checkpoint keeps the one made before it
/// (`keeps`), that the squash leaves that one's work out and the command
/// that takes it in as well.
pub fn build_on(branch: &str, keeps: Option<&str>) -> String {
    let commands: Vec<String> = takes_in(branch, keeps)
        .iter()
        .map(|args| format!("`git {}`", args.join(" ")))
        .collect();
    let kept = commands.get(1).map_or_else(String::new, |also| {
        format!(
            "; that squash leaves out the work of the earlier checkpoint it keeps where the \
             branch's tip does not hold it, and {also}, run after it, puts that work there too"
        )
    });
    format!(
        "{} puts its work in your worktree uncommitted; the item still lands as one commit of \
         yours{kept}",
        commands[0]
    )
}

#[cfg(test)]
#[path = "tests/pass_on.rs"]
mod tests;
