//! A checkout of one commit, detached, in a worktree that ris keeps for
//! one job: what `ris install` builds in, and what the checks that run
//! after merges run in (`crate::after_merge`). A checkout made before is
//! moved to the commit, and its untracked files removed, while what git
//! ignores (a build cache) is kept for the next time. A checkout whose
//! `.git` is not the link git made for it is refused before git runs in
//! it ([`own_link`]).

use std::path::{Path, PathBuf};

/// Check `commit` out, detached, in the worktree at `dir` of the
/// repository at `root`, making the worktree where there is none; then
/// remove the untracked files it holds, keeping the ignored ones. The
/// error says which git command failed, and what git said, or why the
/// worktree there was refused.
pub fn detached(root: &Path, dir: &Path, commit: &str) -> Result<(), String> {
    if dir.join(".git").symlink_metadata().is_ok() {
        own_link(root, dir)?;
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

/// That the `.git` in `dir` is the link git made when it added the
/// worktree to the repository at `root`: a file, not a directory or a
/// symbolic link, naming an entry in the repository's own `worktrees/`,
/// whose `gitdir` names this `.git` back. Git run in a worktree whose
/// `.git` names another git directory reads that directory's
/// configuration and runs its hooks, so any other `.git` is refused
/// before git runs there, and the error says what was found there and
/// what to do.
fn own_link(root: &Path, dir: &Path) -> Result<(), String> {
    let dot_git = dir.join(".git");
    let refused = |found: String| {
        format!(
            "refused to run git in {}: its .git {found}, and is not the link git made \
             for this worktree of the repository; remove the directory, and ris makes \
             it again on the next run",
            dir.display()
        )
    };
    if !dot_git.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(refused("is not a file".to_owned()));
    }
    let named = std::fs::read_to_string(&dot_git)
        .ok()
        .and_then(|text| gitdir_of(&text).map(|to| dir.join(to)))
        .ok_or_else(|| refused("names no git directory".to_owned()))?;
    let common = crate::git::git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let worktrees = canonical(&Path::new(&common).join("worktrees"));
    let entry = canonical(&named);
    if entry.as_ref().and_then(|e| e.parent()) != worktrees.as_deref() {
        return Err(refused(format!(
            "names {}, which is not an entry in the repository's worktrees",
            named.display()
        )));
    }
    let back = entry
        .as_ref()
        .and_then(|e| {
            std::fs::read_to_string(e.join("gitdir"))
                .ok()
                .map(|text| e.join(text.trim()))
        })
        .and_then(|to| canonical(&to));
    if back != canonical(&dot_git) {
        return Err(refused(format!(
            "names {}, whose gitdir names another worktree",
            named.display()
        )));
    }
    Ok(())
}

/// The git directory a worktree's `.git` file names (`gitdir: <path>`),
/// as written. [`own_link`] takes a relative one from the directory that
/// holds the file; a link it reads wrongly that way is refused, never
/// followed.
fn gitdir_of(text: &str) -> Option<&str> {
    text.trim()
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|to| !to.is_empty())
}

/// `path` in its canonical form, or nothing where it is not there.
fn canonical(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// One step of [`detached`]: git with `args` in `dir`, run as the library
/// runs it (`crate::git::git`), its failure naming the command.
fn step(dir: &Path, args: &[&str]) -> Result<(), String> {
    crate::git::git(dir, args)
        .map(|_| ())
        .map_err(|said| format!("git {} failed:\n{said}", args.join(" ")))
}
