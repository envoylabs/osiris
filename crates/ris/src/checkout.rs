//! A checkout of one commit, detached, in a worktree that ris keeps for
//! one job: what `ris install` builds in, and what the checks that run
//! after merges run in (`crate::after_merge`). A checkout made before is
//! moved to the commit, and its untracked files removed, while what git
//! ignores (a build cache) is kept for the next time.

use std::path::Path;
use std::process::Command;

/// Check `commit` out, detached, in the worktree at `dir` of the
/// repository at `root`, making the worktree where there is none; then
/// remove the untracked files it holds, keeping the ignored ones. The
/// error says which git command failed, and how.
pub fn detached(root: &Path, dir: &Path, commit: &str) -> Result<(), String> {
    if dir.join(".git").exists() {
        git(dir, &["checkout", "-q", "--detach", "--force", commit])?;
    } else {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // A checkout removed by hand leaves its registration behind.
        git(root, &["worktree", "prune"])?;
        let to = dir.to_string_lossy();
        git(
            root,
            &["worktree", "add", "-q", "--detach", "--force", &to, commit],
        )?;
    }
    git(dir, &["clean", "-q", "-ffd"]).map(|_| ())
}

/// Run git with `args` in `dir`: what it printed, or what it said on
/// failing.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    let said = [out.stdout.as_slice(), out.stderr.as_slice()].concat();
    let text = String::from_utf8_lossy(&said).trim().to_owned();
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("git {} failed:\n{text}", args.join(" ")))
    }
}
