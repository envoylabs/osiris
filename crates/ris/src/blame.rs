//! What git blames for some lines of a file: the commit that last
//! changed one of them, and the merged item whose work that commit is.
//! `ris leap` asks it for each place it draws, and `ris item changed`
//! for one line.

use std::ops::RangeInclusive;
use std::path::Path;

use ris_core::ids::ItemId;

use crate::project::Loaded;

/// The commit that last changed one of `lines` (counted from 1) of
/// `path`, as `git blame` gives it in `dir` at `revision`, or in the
/// checkout where `revision` is `None`; with the item whose work it is
/// (`crate::checks::item_of_commit`). `Ok(None)` where every line is
/// not committed yet; `Err` with what git said where it could not
/// blame them.
pub fn last_changed(
    l: &Loaded,
    dir: &Path,
    revision: Option<&str>,
    path: &str,
    lines: RangeInclusive<u64>,
) -> Result<Option<(String, Option<ItemId>)>, String> {
    let range = format!("{},{}", lines.start(), lines.end());
    let args: Vec<&str> = ["blame", "--porcelain", "-L", &range]
        .into_iter()
        .chain(revision)
        .chain(["--", path])
        .collect();
    let blame = crate::git::git(dir, &args)?;
    Ok(latest_blamed(&blame).map(|commit| {
        let named = crate::checks::item_named_at(dir, commit);
        (
            commit.to_owned(),
            crate::checks::item_of_commit(l, commit, named),
        )
    }))
}

/// The commit `git blame --porcelain` output gives with the latest
/// committer time: the last to change any of the lines blamed. `None`
/// where it gives none, or only lines not committed yet, which blame
/// gives as a commit of zeros.
pub fn latest_blamed(blame: &str) -> Option<&str> {
    let lines: Vec<&str> = blame.lines().collect();
    // The time is in the group of the commit's first line blamed, which
    // its header opens.
    lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| {
            let time = line
                .strip_prefix("committer-time ")?
                .trim()
                .parse::<u64>()
                .ok()?;
            let commit = lines[..at].iter().rev().find_map(|l| blame_header(l))?;
            Some((commit, time))
        })
        .filter(|(c, _)| !c.bytes().all(|b| b == b'0'))
        .max_by_key(|(_, time)| *time)
        .map(|(c, _)| c)
}

/// The commit a line of `git blame --porcelain` opens a group with, or
/// `None` for any other line. A line of the file itself follows a tab,
/// and is never a header.
fn blame_header(line: &str) -> Option<&str> {
    (!line.starts_with('\t'))
        .then(|| line.split_whitespace().next())
        .flatten()
        .filter(|w| matches!(w.len(), 40 | 64) && w.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
#[path = "tests/blame.rs"]
mod tests;
