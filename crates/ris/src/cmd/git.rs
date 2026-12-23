//! Git as the commands ask it: one call, its answer, and whether it
//! could commit.

use std::path::Path;

use ris::project::CliError;

/// Run git in `dir`, as the library runs it (`ris::git::git`).
pub(crate) use ris::git::git;

pub(super) fn current_branch(dir: &Path) -> Result<String, String> {
    git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
}

pub(super) fn head(dir: &Path) -> Result<String, String> {
    git(dir, &["rev-parse", "HEAD"])
}

pub(super) fn is_repository(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--git-dir"]).is_ok()
}

pub(super) fn tracked_changes(dir: &Path) -> Result<String, String> {
    git(dir, &["status", "--porcelain", "--untracked-files=no"])
}

pub(super) fn item_trailer(dir: &Path, commit: &str) -> Option<String> {
    git(
        dir,
        &[
            "log",
            "-1",
            "--format=%(trailers:key=Item,valueonly)",
            commit,
        ],
    )
    .ok()
}

pub(super) fn is_ancestor(dir: &Path, base: &str, commit: &str) -> bool {
    git(dir, &["merge-base", "--is-ancestor", base, commit]).is_ok()
}

/// Whether the repository of `dir` has a branch of this name.
pub(crate) fn branch_exists(dir: &Path, name: &str) -> bool {
    git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .is_ok()
}

/// The rules files (`ris::adapter::rules_files`, from the top of the
/// tree) that differ between `from` and `to`, one to a line as git
/// names them.
pub(crate) fn rules_changed(dir: &Path, from: &str, to: &str) -> Result<String, String> {
    let specs: Vec<String> = ris::adapter::rules_files()
        .iter()
        .map(|f| format!(":(top){f}"))
        .collect();
    let args: Vec<&str> = ["diff", "--name-only", from, to, "--"]
        .into_iter()
        .chain(specs.iter().map(String::as_str))
        .collect();
    git(dir, &args)
}

/// Refuse, before git is asked to commit in `dir`, when git has no
/// identity to commit with there. `git var GIT_COMMITTER_IDENT` fails
/// exactly when a commit would, so the person is told what is missing
/// and how to set it, instead of reading the failed merge or rebase as
/// a conflict. `what` names the step that commits.
pub(crate) fn require_git_identity(dir: &Path, what: &str) -> Result<(), CliError> {
    match git_identity_missing(dir, what) {
        None => Ok(()),
        Some(why) => Err(CliError::Other(format!(
            "refused: {why}, then run it again"
        ))),
    }
}

/// Why git cannot commit in `dir` for `what`, with the commands that
/// set an identity, or `None` when it can.
pub(crate) fn git_identity_missing(dir: &Path, what: &str) -> Option<String> {
    git(dir, &["var", "GIT_COMMITTER_IDENT"])
        .err()
        .map(|_| no_identity(what))
}

/// What is said where git has no identity and `what` makes a commit:
/// what is missing, and the commands that set it.
fn no_identity(what: &str) -> String {
    format!(
        "git has no identity to commit with here, and {what} makes a commit\n  \
         next: `git config user.name \"<your name>\"` and `git config user.email \"<your address>\"` \
         (add --global to set them for every repository)"
    )
}

/// Whether two paths name one directory, however each is written.
pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
#[path = "tests/git.rs"]
mod tests;
