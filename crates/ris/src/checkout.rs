//! A checkout of one commit, detached, in a worktree that ris keeps for
//! one job: what `ris install` builds in, and what the checks that run
//! after merges run in (`crate::after_merge`). A checkout made before is
//! moved to the commit, and its untracked files removed, while what git
//! ignores (a build cache) is kept for the next time.

use std::path::Path;

/// Check `commit` out, detached, in the worktree at `dir` of the
/// repository at `root`, making the worktree where there is none; then
/// remove the untracked files it holds, keeping the ignored ones. The
/// error says which git command failed, and what git said.
pub fn detached(root: &Path, dir: &Path, commit: &str) -> Result<(), String> {
    if dir.join(".git").exists() {
        step(dir, &["checkout", "-q", "--detach", "--force", commit])?;
    } else {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // A checkout removed by hand leaves its registration behind.
        step(root, &["worktree", "prune"])?;
        let to = dir.to_string_lossy();
        step(
            root,
            &["worktree", "add", "-q", "--detach", "--force", &to, commit],
        )?;
    }
    step(dir, &["clean", "-q", "-ffd"])
}

/// One step of [`detached`]: git with `args` in `dir`, run as the library
/// runs it (`crate::git::git`), its failure naming the command.
fn step(dir: &Path, args: &[&str]) -> Result<(), String> {
    crate::git::git(dir, args)
        .map(|_| ())
        .map_err(|said| format!("git {} failed:\n{said}", args.join(" ")))
}
