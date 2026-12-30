//! Git as ris asks it: one call in a directory, and its answer.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Run git with `args` in `dir`, reading nothing from ris's own input:
/// its stdout as it printed it, or its trimmed stderr as the error.
pub fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    git_bytes_given(dir, args, &[])
}

/// [`git_bytes`], with each of `given` set in git's environment.
fn git_bytes_given(dir: &Path, args: &[&str], given: &[(&str, &Path)]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .envs(given.iter().copied())
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Run git with `args` in `dir`, given `input` on its stdin: what it
/// printed on stdout, whatever its exit, with its stderr dropped. The
/// input is written from a thread of its own, so a git that answers as
/// it reads cannot fill both pipes and stop.
pub fn git_fed(dir: &Path, args: &[&str], input: Vec<u8>) -> std::io::Result<Vec<u8>> {
    fed(dir, args, input).map(|out| out.stdout)
}

/// Run git with `args` in `dir`, given `input` on its stdin: what it
/// printed on stdout where it ran and ended well, and `None` where it
/// could not be run or failed, so that an answer cut short by a failure
/// is not read as a whole one.
pub fn git_fed_whole(dir: &Path, args: &[&str], input: Vec<u8>) -> Option<Vec<u8>> {
    fed(dir, args, input)
        .ok()
        .filter(|out| out.status.success())
        .map(|out| out.stdout)
}

/// Git run with `args` in `dir` and given `input` on its stdin, with its
/// stderr dropped: how it ended and what it printed.
fn fed(dir: &Path, args: &[&str], input: Vec<u8>) -> std::io::Result<std::process::Output> {
    // Mutable by interface: `std::process::Child` gives up the pipe to
    // its stdin only through `&mut self` (`child.stdin.take()`).
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Mutable by interface: `std::io::Write::write_all` takes the pipe
    // it writes to through `&mut self`.
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let writer = std::thread::spawn(move || {
        // A git that stops reading early has said what it will say: its
        // stdout is the answer, and the failed write is not one.
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output()?;
    let _ = writer.join();
    Ok(out)
}

/// Run git with `args` in `dir`: its trimmed stdout, or its trimmed
/// stderr as the error.
pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_given(dir, args, &[])
}

/// What git reports of the worktree at `dir` that its HEAD does not
/// hold, as `git status --porcelain` gives it with `args` after (which
/// untracked files to list): the one way ris reads a worktree's state.
/// It writes nothing, so it takes no lock that a git resetting or
/// committing in the same worktree at the same time would fail on, as
/// putting a worktree back does while another seat's start reads every
/// worktree (`crate::status::seats`). git-status(1), section BACKGROUND
/// REFRESH, git 2.50.1, read 2026-12-28: "By default, git status will
/// automatically refresh the index, updating the cached stat
/// information from the working tree and writing out the result. [...]
/// When status is run in the background, the lock held during the write
/// may conflict with other simultaneous processes, causing them to fail.
/// Scripts running status in the background should consider using git
/// --no-optional-locks status". git(1), OPTIONS, same date:
/// "--no-optional-locks: Do not perform optional operations that require
/// locks."
pub fn status(dir: &Path, args: &[&str]) -> Result<String, String> {
    let all: Vec<&str> = ["--no-optional-locks", "status", "--porcelain"]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    git(dir, &all)
}

/// [`git`], with each of `given` set in git's environment: the one
/// place git's stdout becomes text, trimmed, with what is not UTF-8
/// replaced.
fn git_given(dir: &Path, args: &[&str], given: &[(&str, &Path)]) -> Result<String, String> {
    git_bytes_given(dir, args, given).map(|out| String::from_utf8_lossy(&out).trim().to_owned())
}

/// What merging two commits as trees gave ([`merge_trees`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreesMerged {
    /// The tree of the merge. Where files conflict, it holds them with
    /// git's conflict markers.
    pub tree: String,
    /// The files that conflict, or `None` where the merge is clean.
    pub conflicts: Option<Vec<String>>,
}

/// The merge of the commits `ours` and `theirs` as trees, from where
/// their histories part, worked out in the object store alone, so
/// neither the worktree nor the index of `dir` is touched. `None` where
/// git could not say: one older than 2.38 has no `merge-tree
/// --write-tree`.
pub fn merge_trees(dir: &Path, ours: &str, theirs: &str) -> Option<TreesMerged> {
    // Git is run here and not through `git_bytes`: an exit of one is an
    // answer (the trees conflict), with the tree and the conflicting
    // files on stdout, where `git_bytes` gives back only stderr for any
    // failure.
    let out = Command::new("git")
        .args(["merge-tree", "--write-tree", "--name-only", "--no-messages"])
        .args([ours, theirs])
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    let (tree, files) = lines.split_first()?;
    let conflicts = match out.status.code() {
        Some(0) => None,
        Some(1) => Some(
            files
                .iter()
                .take_while(|l| !l.is_empty())
                .map(|l| (*l).to_owned())
                .collect(),
        ),
        _ => return None,
    };
    Some(TreesMerged {
        tree: (*tree).to_owned(),
        conflicts,
    })
}

/// [`git`], with `index` as the index git reads and writes in place of
/// the worktree's own, which it leaves as it is. git(1) of Git 2.50.1,
/// under `GIT_INDEX_FILE`, read 2026-12-24: "This environment variable
/// specifies an alternate index file. If not specified, the default of
/// $GIT_DIR/index is used."
pub fn git_with_index(dir: &Path, index: &Path, args: &[&str]) -> Result<String, String> {
    git_given(dir, args, &[("GIT_INDEX_FILE", index)])
}

/// The full hash of the commit `name` refers to in the repository at `dir`
/// (a branch, a tag, a hash, or any of them with `^1` and the like
/// after it); an error where it refers to none.
pub fn commit(dir: &Path, name: &str) -> Result<String, String> {
    git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    )
}

/// The full hash of the commit at the tip of the branch `name` in the
/// repository at `dir`; an error where it has no branch of that name.
pub fn branch_tip(dir: &Path, name: &str) -> Result<String, String> {
    commit(dir, &format!("refs/heads/{name}"))
}

/// Whether the repository at `dir` has a branch of this name.
pub fn branch_exists(dir: &Path, name: &str) -> bool {
    branch_tip(dir, name).is_ok()
}

/// The branch checked out in `dir`, or `HEAD` where it is on none.
pub fn current_branch(dir: &Path) -> Result<String, String> {
    git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
}

/// The full hash at HEAD, or git's error when HEAD cannot be resolved.
pub fn head(dir: &Path) -> Result<String, String> {
    git(dir, &["rev-parse", "HEAD"])
}

/// Whether git finds a repository from `dir`.
pub fn is_repository(dir: &Path) -> bool {
    git_bytes(dir, &["rev-parse", "--git-dir"]).is_ok()
}

/// Whether `older` is `newer` or a commit it descends from. A name git
/// does not know makes it false.
pub fn is_ancestor(dir: &Path, older: &str, newer: &str) -> bool {
    git_bytes(dir, &["merge-base", "--is-ancestor", older, newer]).is_ok()
}

/// A rebase git has left unfinished in a worktree, as git keeps it in
/// the worktree's own git directory: the branch it is of (`head-name`),
/// the commit it started from (`orig-head`) and the commit it rebases
/// onto (`onto`), each as git wrote it, trimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RebaseState {
    pub head_name: String,
    pub orig_head: String,
    pub onto: String,
}

/// The rebase left unfinished in the worktree at `dir`, if there is
/// one: its state in `rebase-merge` (the backend git rebases with by
/// default) or in `rebase-apply` (the one it used before).
/// `crate::cmd::tests::merge` holds that a rebase git stopped at a
/// conflict is read as the commit it started from and the one it
/// rebases onto.
pub fn unfinished_rebase(dir: &Path) -> Option<RebaseState> {
    ["rebase-merge", "rebase-apply"].iter().find_map(|kind| {
        let state = git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-path", kind],
        )
        .ok()?;
        let read = |name: &str| {
            std::fs::read_to_string(Path::new(&state).join(name))
                .ok()
                .map(|s| s.trim().to_owned())
        };
        Some(RebaseState {
            head_name: read("head-name")?,
            orig_head: read("orig-head")?,
            onto: read("onto")?,
        })
    })
}

/// The records of what git printed with `-z`: each ended by a NUL, the
/// empty ones left out, and bytes that are not UTF-8 replaced.
pub fn records(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| String::from_utf8_lossy(record).into_owned())
        .collect()
}

/// The lines `commit` adds and removes against its first parent, in the
/// repository at `dir`, as git counts them: none where git cannot say
/// (a commit with no parent, or one git does not hold).
pub fn lines_changed(dir: &Path, commit: &str) -> Option<ris_core::primitives::MergedLines> {
    numstat(&git(dir, &["diff", "--numstat", &format!("{commit}^"), commit]).ok()?)
}

/// One file's record in what `git diff --numstat` prints: the lines it
/// adds and removes, and its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumstatRecord<'a> {
    pub added: u64,
    pub removed: u64,
    pub path: &'a str,
}

/// One record of `git diff --numstat`, a line without `-z` or a record
/// with it: the lines added, the lines removed and the path, apart by
/// tabs, where a binary file's counts are `-`, which count none. None
/// where the record is not of that form.
pub fn numstat_record(record: &str) -> Option<NumstatRecord<'_>> {
    let count = |n: &str| match n {
        "-" => Some(0),
        n => n.parse::<u64>().ok(),
    };
    match record.splitn(3, '\t').collect::<Vec<_>>()[..] {
        [added, removed, path] => Some(NumstatRecord {
            added: count(added)?,
            removed: count(removed)?,
            path,
        }),
        _ => None,
    }
}

/// The lines `git diff --numstat` printed as `out` adds and removes,
/// summed over its files, each line read by [`numstat_record`]. None
/// where a line is not of that form.
pub fn numstat(out: &str) -> Option<ris_core::primitives::MergedLines> {
    let files: Vec<NumstatRecord> = out
        .lines()
        .filter(|line| !line.is_empty())
        .map(numstat_record)
        .collect::<Option<_>>()?;
    Some(ris_core::primitives::MergedLines {
        added: files.iter().map(|file| file.added).sum(),
        removed: files.iter().map(|file| file.removed).sum(),
    })
}

/// A commit as ris shows it to a reader: its first twelve characters.
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(12)]
}

/// Whether `word` is written as a commit's hash: 40 or 64 hex digits,
/// the lengths of a SHA-1 and a SHA-256 object name.
pub fn is_hash(word: &str) -> bool {
    matches!(word.len(), 40 | 64) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
#[path = "tests/git.rs"]
mod tests;
