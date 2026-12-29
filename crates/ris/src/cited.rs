//! The code an item cites that merged work has changed since the item
//! was written, so that a stale item is seen before a seat is spent on
//! it. An item's goal cites files by their paths; the log records each
//! merge with its commit, after or before the event that added the
//! item; and git gives the files a commit changed. Nothing here judges a
//! goal by its wording: a word of the goal is a cited file where it is
//! the path of a file a merged commit changed, and is nothing otherwise.
//!
//! [`read`] asks git, once for a log, and [`changed_since`] works the
//! answer out for one item with no effect. An item that is merged,
//! superseded or retired is given none: nothing is left to build on it,
//! and a merged item's own commit changed the files it cites.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::CommitHash;
use ris_core::primitives::Item;

use crate::project::Loaded;
use crate::schema::CitedChange;

/// The files each merged commit changed, by commit, as git gives them.
/// A commit git does not hold (one a squashing merge elsewhere left
/// behind, since removed) has no entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergedFiles(BTreeMap<String, BTreeSet<String>>);

impl MergedFiles {
    /// The files `commit` changed, where git gave any.
    fn of(&self, commit: &CommitHash) -> Option<&BTreeSet<String>> {
        self.0.get(&commit.0)
    }
}

/// The words of `goal` that may be the path of a file: each run of
/// characters between spaces, without the brackets, quotes and
/// punctuation around it and without what follows a colon in it, so
/// that `(src/exits.rs:12).` gives `src/exits.rs`. Whether a word is a
/// file is not decided here: [`changed_since`] looks each up.
pub fn words_cited(goal: &str) -> BTreeSet<&str> {
    goal.split_whitespace()
        .map(|word| word.trim_start_matches(|c: char| !(c.is_alphanumeric() || "._/".contains(c))))
        .map(|word| word.split(':').next().unwrap_or(word))
        .map(|word| word.trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '_')))
        .filter(|word| !word.is_empty())
        .collect()
}

/// Each file `i`'s goal cites that a merge recorded after the event
/// that added `i` has changed, in path order, with the items merged at
/// those commits in the order they merged. The item is the one the log
/// records as merged at the commit, which is the one the commit's
/// `Item:` trailer cites, since a merge takes no other commit
/// (`crate::checks::require_trailer`).
///
/// `None` where git was not asked for the files (`Loaded::merged_files`)
/// and for an item that is merged, superseded or retired; an empty list
/// where no cited file changed.
pub fn changed_since(l: &Loaded, i: &Item) -> Option<Vec<CitedChange>> {
    let files = l.merged_files.as_ref().filter(|_| !i.state.is_settled())?;
    let cited = words_cited(l.text(i.at, "goal"));
    let changed = l
        .log
        .iter()
        .filter(|e| e.seq > i.at)
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { item, commit, .. } => Some((*item, files.of(commit)?)),
            _ => None,
        })
        .flat_map(|(item, changed)| {
            changed
                .iter()
                .filter(|path| cited.contains(path.as_str()))
                .map(move |path| (path.as_str(), item))
        })
        .into_group_map();
    Some(
        changed
            .into_iter()
            .sorted()
            .map(|(path, by)| CitedChange {
                path: path.to_owned(),
                by: by.into_iter().unique().collect(),
            })
            .collect(),
    )
}

/// The files each commit the log records a merge at changed, read from
/// git in `dir` in one call; `None` where git could not be run there or
/// failed, so that nothing is then said of any item. A commit recorded
/// in the log that is not written as a hash is not given to git.
pub fn read(dir: &Path, l: &Loaded) -> Option<MergedFiles> {
    let commits: String = l
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { commit, .. } => Some(commit.0.as_str()),
            _ => None,
        })
        .filter(|commit| is_hash(commit))
        .map(|commit| format!("{commit}\n"))
        .collect();
    if commits.is_empty() {
        // With no commit given, `git log` would start from HEAD.
        return crate::git::is_repository(dir).then(MergedFiles::default);
    }
    let out = crate::git::git_fed_whole(dir, &LISTING, commits.into_bytes())?;
    Some(listed(&String::from_utf8_lossy(&out)))
}

/// `git log` for the commits given on its stdin and no others, each as
/// a NUL, its hash, and the files it changed against its parent, one to
/// a line; a commit with no parent against the empty tree. A hash git
/// does not hold is left out and is no failure.
const LISTING: [&str; 7] = [
    "log",
    "--no-walk",
    "--root",
    "--name-only",
    "--format=%x00%H",
    "--ignore-missing",
    "--stdin",
];

/// Whether `word` is written as a commit's hash: 40 or 64 hex digits.
fn is_hash(word: &str) -> bool {
    matches!(word.len(), 40 | 64) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What [`LISTING`] printed, as the files each commit changed.
pub fn listed(out: &str) -> MergedFiles {
    MergedFiles(
        out.split('\0')
            .filter_map(|group| {
                let (commit, files) = group.split_once('\n').unwrap_or((group, ""));
                is_hash(commit).then(|| {
                    let files = files
                        .lines()
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned)
                        .collect();
                    (commit.to_owned(), files)
                })
            })
            .collect(),
    )
}

/// `l` with what git in `dir` gives for its merged commits ([`read`]),
/// for a command that prints the cited code that changed.
pub fn looked_up(l: Loaded, dir: &Path) -> Loaded {
    let files = read(dir, &l);
    l.with_merged_files(files)
}

#[cfg(test)]
#[path = "tests/cited.rs"]
mod tests;
