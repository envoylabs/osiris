//! Git as the commands ask it: one call, its answer, and whether it
//! could commit.

use std::path::Path;

use ris::project::CliError;

/// Run git in `dir`, as the library runs it (`ris::git::git`).
pub(crate) use ris::git::git;
pub(super) use ris::git::{
    branch_exists, branch_tip, current_branch, head, is_ancestor, is_repository,
};

pub(super) fn tracked_changes(dir: &Path) -> Result<String, String> {
    git(dir, &["status", "--porcelain", "--untracked-files=no"])
}

/// The item `commit`'s message names, read as the merge reads it
/// (`ris::checks::named_item`), or `None` where git gives no message.
pub(super) fn named_item(dir: &Path, commit: &str) -> Option<ris_core::ids::ItemId> {
    ris::checks::commit_message(dir, commit)
        .ok()
        .and_then(|message| ris::checks::named_item(&message))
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
    refuse_without_identity(git_identity_missing(dir, what))
}

/// The refusal for an identity git is `missing` (what
/// [`git_identity_missing`] gives), with the opening every refusal has,
/// or `Ok` where nothing is missing.
pub(crate) fn refuse_without_identity(missing: Option<String>) -> Result<(), CliError> {
    match missing {
        None => Ok(()),
        Some(why) => Err(CliError::refused(format!("{why}, then run it again"))),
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
pub(crate) fn no_identity(what: &str) -> String {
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
