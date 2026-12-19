//! The line of merges: merges onto the branch the seats share are made
//! one at a time, in the order they were asked for.
//!
//! The line is read from the log and from nothing else. A merge joins
//! it by the record that it was asked for (`MergeAsked`) and leaves it
//! by the record of how it ended: made (`ItemMerged`), refused
//! (`MergeRefused`), or gone with neither (`MergeLeft`). The merge at
//! the head of the line is the one whose turn it is; the others wait,
//! each until the log shows the line has moved, with no limit of time.
//!
//! What is decided here has no effect. A merge's process asks [`step`]
//! what to do and does it (`cmd::merge`); the supervisor's rule for a
//! merge whose process is gone (`crate::supervise::Rule::GoneMerge`) is
//! [`gone`], which a waiting merge applies too, so that the line moves
//! with no supervisor alive. The lock a merge is made under
//! (`crate::merge_lock`) stays as the guard against two at once.

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, ItemId};

/// A merge that was asked for and has not ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub item: ItemId,
    /// The seat that holds the item.
    pub seat: AgentName,
    /// When it was asked for, in milliseconds since the Unix epoch.
    pub at: u64,
}

/// The line as a log has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The merges asked for and not ended, oldest first: the first is
    /// the one whose turn it is.
    pub asked: Vec<Asked>,
    /// Since when the first has had its turn, in milliseconds since the
    /// Unix epoch: when it was asked for with no merge before it, or
    /// when the one before it left. Meaningless for an empty line.
    pub turn_since: u64,
}

/// The line as `log`, oldest first, has it. A merge asked for again
/// while it is in the line keeps its place.
pub fn line(log: &[Event]) -> Line {
    line_of(log.iter().map(|e| (e.at, &e.structure)))
}

/// The line as `records` have it: what each event of a log records,
/// oldest first, with when it was appended.
pub fn line_of<'a>(records: impl Iterator<Item = (u64, &'a Structure)>) -> Line {
    records.fold(Line::default(), |line, (at, structure)| match structure {
        Structure::MergeAsked { item, seat } if !line.asked.iter().any(|a| a.item == *item) => {
            Line {
                turn_since: if line.asked.is_empty() {
                    at
                } else {
                    line.turn_since
                },
                asked: line
                    .asked
                    .into_iter()
                    .chain(std::iter::once(Asked {
                        item: *item,
                        seat: seat.clone(),
                        at,
                    }))
                    .collect(),
            }
        }
        Structure::ItemMerged { item, .. }
        | Structure::MergeRefused { item, .. }
        | Structure::MergeLeft { item } => without(line, *item, at),
        _ => line,
    })
}

/// `line` once the merge of `item` has left it at `at`: the next has
/// its turn from then, where `item` was the first.
fn without(line: Line, item: ItemId, at: u64) -> Line {
    let was_first = line.asked.first().is_some_and(|a| a.item == item);
    Line {
        turn_since: if was_first { at } else { line.turn_since },
        asked: line.asked.into_iter().filter(|a| a.item != item).collect(),
    }
}

/// The merges in `line` whose process is gone, as `alive` says of each
/// item's merge: each leaves the line by a record (`MergeLeft`), since
/// a process that is killed writes nothing.
pub fn gone(line: &Line, alive: &dyn Fn(ItemId) -> bool) -> Vec<Asked> {
    line.asked
        .iter()
        .filter(|a| !alive(a.item))
        .cloned()
        .collect()
}

/// What the merge of an item does next, given the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// It is not in the line: it asks, and looks again.
    Ask,
    /// These merges ahead of it are gone: their leaving is recorded,
    /// and it looks again.
    Clear(Vec<Asked>),
    /// It is first: its turn has come.
    Go,
    /// It waits until the log moves, or looks again after a while in
    /// case a process ahead of it has gone: `merging` has its turn,
    /// since `since`, and `ahead` merges are before this one, `merging`
    /// among them.
    Wait {
        merging: Asked,
        since: u64,
        ahead: usize,
    },
}

/// What the merge of `item` does next with the line as `line` has it,
/// where `alive` says whether the process of an item's merge is alive.
/// It is asked only of the merges ahead of `item`'s, never of its own.
pub fn step(line: &Line, item: ItemId, alive: &dyn Fn(ItemId) -> bool) -> Step {
    let Some(ahead) = line.asked.iter().position(|a| a.item == item) else {
        return Step::Ask;
    };
    let before = Line {
        asked: line.asked[..ahead].to_vec(),
        turn_since: line.turn_since,
    };
    let gone = gone(&before, alive);
    match before.asked.first() {
        None => Step::Go,
        Some(_) if !gone.is_empty() => Step::Clear(gone),
        Some(first) => Step::Wait {
            merging: first.clone(),
            since: line.turn_since,
            ahead,
        },
    }
}

/// Where the merge of `item` stands in `line`, for `ris status`: `None`
/// where it is not in it.
pub fn place(line: &Line, item: ItemId) -> Option<usize> {
    line.asked.iter().position(|a| a.item == item)
}

/// What a waiting merge says of the line at `now` (milliseconds since
/// the Unix epoch): which item is being merged, by which seat and for
/// how long, and how many merges are ahead of it; and that its commit
/// may be changed until its turn comes.
pub fn waiting_said(merging: &Asked, since: u64, ahead: usize, now: u64) -> String {
    let lasted = crate::status::ago(now.saturating_sub(since) / 1000);
    let others = match ahead {
        1 => "1 merge is ahead of this one".to_owned(),
        n => format!("{n} merges are ahead of this one"),
    };
    format!(
        "waiting its turn to merge: {} ({}) is being merged, for {lasted}; {others}, and this \
         one is made when they have ended, however long that takes. Until its turn the commit \
         may still be changed, and the merge takes the commit it finds then",
        merging.item, merging.seat
    )
}

#[cfg(test)]
#[path = "tests/merge_line.rs"]
mod tests;
