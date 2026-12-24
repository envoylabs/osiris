//! The exits: scanning what leaves the machine.
//!
//! Harness state is scanned as it is written. Commits leave too, so
//! `ris merge` scans a commit's message and the lines its diff adds, and
//! `ris scan` runs the same scan over files in the tree for anyone who
//! wants to look before committing. Hits name a file, a line and a
//! category; never the matched text. There is no allowance mechanism:
//! a test fixture that needs a secret-shaped string assembles it at
//! runtime so the literal is never in the tree.

use std::path::Path;

use ris_core::text::{Category, Policy, scan};

use crate::diff::Side;
use crate::git::{git_bytes, records};
use crate::project::CliError;

/// One line that failed the scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The file, relative to the repository root, or a label such as
    /// `commit message`.
    pub file: String,
    /// 1-based line number within the file, when known.
    pub line: Option<usize>,
    pub category: Category,
}

impl std::fmt::Display for Hit {
    // Mutable by interface: `std::fmt::Display::fmt` hands its
    // implementer the formatter through `&mut`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(n) => write!(f, "{}:{n}: {}", self.file, self.category.description()),
            None => write!(f, "{}: {}", self.file, self.category.description()),
        }
    }
}

/// Scan `text` line by line, labelling hits with `file`.
pub fn scan_lines(file: &str, text: &str, policy: &Policy) -> Vec<Hit> {
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            scan(line, policy).map(|category| Hit {
                file: file.to_owned(),
                line: Some(i + 1),
                category,
            })
        })
        .collect()
}

/// Scan the lines a unified diff of any number of files adds. Removed
/// and context lines are not scanned: they are already in history or
/// unchanged. A hit names the file its part of the diff names as the
/// new one, or `?` where it names none.
pub fn scan_diff(diff: &str, policy: &Policy) -> Vec<Hit> {
    crate::diff::files(diff)
        .into_iter()
        .flat_map(|file| {
            let name = crate::diff::new_name(file).unwrap_or("?");
            crate::diff::placed(file)
                .into_iter()
                .filter(|line| line.side == Side::Added)
                .filter_map(move |line| {
                    scan(line.text, policy).map(|category| Hit {
                        file: name.to_owned(),
                        line: usize::try_from(line.now).ok(),
                        category,
                    })
                })
        })
        .collect()
}

/// The diff a commit introduces against its first parent (or against
/// nothing for a root commit), with no colour and no context lines.
///
/// A commit with two parents is asked for in the same format as any
/// other. Left to itself `git show` writes a combined diff for one,
/// which is another format (`diff --cc`, `@@@` hunk headers, a sign for
/// each parent) that [`crate::diff`] does not read, and which leaves out
/// what one parent already held. git-show(1) of Git 2.50.1, under
/// `--diff-merges=<format>`, read 2026-12-24: "Specify diff format to
/// be used for merge commits. Default is `dense-combined` unless
/// --first-parent is in use", and of `first-parent`: "Show full diff
/// with respect to first parent. This is the same format as --patch
/// produces for non-merge commits."
pub fn commit_diff(root: &Path, commit: &str) -> Result<String, CliError> {
    git_bytes(
        root,
        &[
            "show",
            "--format=",
            "--no-color",
            "--unified=0",
            "--no-ext-diff",
            "--diff-merges=first-parent",
            commit,
        ],
    )
    .map(|out| String::from_utf8_lossy(&out).into_owned())
    .map_err(|_| CliError::Other(format!("git show {commit} failed")))
}

/// Scan a commit's message and added lines.
pub fn scan_commit(
    root: &Path,
    commit: &str,
    message: &str,
    policy: &Policy,
) -> Result<Vec<Hit>, CliError> {
    let diff = scan_diff(&commit_diff(root, commit)?, policy);
    Ok([scan_lines("commit message", message, policy), diff].concat())
}

/// The files `ris scan` reads: what git tracks plus what it would pick
/// up next (untracked and not ignored), narrowed to `paths` when any are
/// given. A path named explicitly is scanned even if git ignores it or
/// does not know it: naming a file is asking for it to be read. A named
/// path that does not exist is an error, so a typo is not reported
/// clean.
pub fn files_to_scan(root: &Path, paths: &[String]) -> Result<Vec<String>, CliError> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
    ]
    .into_iter()
    .chain(paths.iter().map(String::as_str))
    .collect::<Vec<_>>();
    let out = git_bytes(root, &args).map_err(|_| CliError::Other("git ls-files failed".into()))?;
    let named = paths
        .iter()
        .map(|p| {
            let path = root.join(p);
            if !path.exists() {
                return Err(CliError::Other(format!(
                    "{p}: no such file or directory\n  next: name a path relative to the repository root"
                )));
            }
            Ok(path
                .is_file()
                .then(|| p.strip_prefix("./").unwrap_or(p).to_owned()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let files: std::collections::BTreeSet<String> = records(&out)
        .into_iter()
        .chain(named.into_iter().flatten())
        .collect();
    Ok(files.into_iter().collect())
}

/// Scan `files` under `root`. Files that are not UTF-8 are skipped: the scan
/// is for text, and a binary is not where a secret is typed.
pub fn scan_files(root: &Path, files: &[String], policy: &Policy) -> Result<Vec<Hit>, CliError> {
    let each = files
        .iter()
        .map(|file| match std::fs::read(root.join(file)) {
            Ok(bytes) => Ok(std::str::from_utf8(&bytes)
                .map(|text| scan_lines(file, text, policy))
                .unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(CliError::from(e)),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(each.concat())
}

#[cfg(test)]
#[path = "tests/exits.rs"]
mod tests;
