//! Git as the commands ask it: one call, its answer, and whether it
//! could commit.

use std::path::Path;

use ris::project::CliError;

/// Run git in `dir`; the trimmed stdout, or the trimmed stderr as the
/// error.
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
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
    git(dir, &["var", "GIT_COMMITTER_IDENT"]).err().map(|_| {
        format!(
            "git has no identity to commit with here, and {what} makes a commit\n  \
             next: `git config user.name \"<your name>\"` and `git config user.email \"<your address>\"` \
             (add --global to set them for every repository)"
        )
    })
}

/// Whether two paths name one directory, however each is written.
pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
