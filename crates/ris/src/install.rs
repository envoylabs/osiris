//! The person's `ris` is the last build that passed every check (D-48).
//!
//! `ris merge` runs every check on a commit before it records it, so the
//! commit of the last `item_merged` event is the last good build. A
//! merge runs in the merging seat's sandbox, which cannot write outside
//! the seat's worktree, so it only records. The person's own `ris`,
//! which runs outside any sandbox, builds that commit and installs it:
//! on `ris install`, and on any other command of the person's once a
//! merge has moved the last good build on and no work runs apart from
//! its command in the installed program ([`waits`]).
//!
//! The build runs in a detached checkout of the commit kept outside the
//! repository, so a seat's work in progress never reaches it: tracked
//! files are reset to the commit and untracked ones removed before each
//! build, while ignored files (a build cache) are kept. It builds with
//! the cargo home of the person's runs, which no seat may write
//! ([`stage`]). The binary is
//! copied beside its destination and renamed over it, so the installed
//! program is never half written. Off unless `[install]` is configured.

use std::fs;
use std::path::{Path, PathBuf};

use itertools::Itertools;
use ris_core::event::{Event, Structure};
use ris_core::ids::ItemId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::git::short;
use crate::project::CliError;

/// `[install]` in `config.toml`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InstallConfig {
    /// The build command, run by `sh -c` in the checkout of the commit,
    /// for example `cargo build --release -p ris`.
    pub build: String,
    /// The built program, relative to the checkout, for example
    /// `target/release/ris`.
    pub artifact: String,
    /// Where it is installed: a path on the person's PATH. `~/` is the
    /// home directory.
    pub to: String,
    /// Where the checkout and the record of what was installed live,
    /// outside the repository and every seat's sandbox. `~/` is the home
    /// directory. Unset: `osiris/<repo>-<id>` in the user's cache
    /// directory, where `<id>` tells apart checkouts with one name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// The last good build: the commit and item of the last merge in `log`.
pub fn last_merged(log: &[Event]) -> Option<(ItemId, String)> {
    log.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemMerged { item, commit, .. } => Some((*item, commit.0.clone())),
        _ => None,
    })
}

/// `~/x` with the home directory in front; anything else as it is.
fn expand(path: &str) -> PathBuf {
    crate::home::expanded(path, crate::home::dir().as_deref())
}

/// Where an installation's files live.
pub struct Paths {
    /// The detached checkout the build runs in.
    pub src: PathBuf,
    /// The commit last installed, in full.
    pub installed: PathBuf,
    /// The commit whose build last failed, so it is not retried on every
    /// command; `ris install` retries it.
    pub failed: PathBuf,
    /// The installed program.
    pub to: PathBuf,
}

impl InstallConfig {
    pub fn paths(&self, root: &Path) -> Paths {
        let dir = match &self.dir {
            Some(d) => expand(d),
            None => {
                let cache = std::env::var_os("XDG_CACHE_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| expand("~/.cache"));
                let repo = crate::config::repo_name(root);
                let id = Sha256::digest(root.as_os_str().as_encoded_bytes());
                let id = ris_core::ids::encode_hex(&id[..4]);
                cache.join("osiris").join(format!("{repo}-{id}"))
            }
        };
        Paths {
            src: dir.join("src"),
            installed: dir.join("installed"),
            failed: dir.join("failed"),
            to: expand(&self.to),
        }
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Run the `[install]` build `command` by `sh -c` in the checkout at
/// `dir`, with the variables `env` set beside those of this process
/// ([`crate::checks::run_sh`]). A build that fails gives the last lines
/// it printed.
fn build(dir: &Path, command: &str, env: &[(&str, PathBuf)]) -> Result<(), String> {
    let (status, text) = crate::checks::run_sh(dir, &["-c".to_owned(), command.to_owned()], env)
        .map_err(|e| format!("sh: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        // The last lines say why; the rest is the build's progress.
        let lines: Vec<&str> = text.lines().collect();
        let tail = lines[lines.len().saturating_sub(15)..].join("\n");
        Err(format!("sh -c {command} failed:\n{tail}"))
    }
}

/// A built program copied beside the installed one, not yet renamed
/// over it ([`stage`], then [`place`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    /// The full hash of the commit it was built from.
    pub full: String,
    /// The copy beside the installed program.
    path: PathBuf,
}

/// Build `commit`, resolved in `root`'s repository, in the checkout,
/// and copy the program beside the installed one. Nothing installed is
/// changed: [`place`] renames it over the installed program. Left
/// staged, the next [`stage`] writes over it.
///
/// The build runs as the person, outside any sandbox, so it is given the
/// variables of the person's runs (`crate::checks::persons_environment`):
/// it builds with the cargo home no seat may write, and never with the
/// one this process has, which the seats may write as their build cache.
pub fn stage(root: &Path, cfg: &InstallConfig, commit: &str) -> Result<Staged, CliError> {
    let paths = cfg.paths(root);
    let full = crate::git::commit(root, commit).map_err(|e| unresolved(commit, &e))?;
    let env = crate::checks::persons_environment(root)?;
    let attempt = || -> Result<PathBuf, String> {
        // Untracked files go; ignored ones (the build cache) stay.
        crate::checkout::detached(root, &paths.src, &full)?;
        build(&paths.src, &cfg.build, &env)?;
        let artifact = paths.src.join(&cfg.artifact);
        let parent = paths
            .to
            .parent()
            .ok_or_else(|| "`to` has no directory".to_owned())?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let name = paths
            .to
            .file_name()
            .ok_or_else(|| "`to` gives no file".to_owned())?
            .to_string_lossy();
        let staged = parent.join(format!(".{name}.ris-install"));
        fs::copy(&artifact, &staged).map_err(|e| format!("copying the built program: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        Ok(staged)
    };
    attempt()
        .map(|path| Staged {
            full: full.clone(),
            path,
        })
        .map_err(|e| failed(&paths, &full, &e))
}

/// The error of a [`stage`] whose `commit` git did not resolve, from
/// the error [`crate::git::commit`] gave. That asks git quietly, and a
/// quiet git says nothing only where the name is no commit: an empty
/// error is that case, and its words are stated here. Any other error
/// (git could not be started, the directory is no repository) is git's
/// own account of the cause, and is passed on.
fn unresolved(commit: &str, git_error: &str) -> CliError {
    CliError::Other(if git_error.is_empty() {
        format!(
            "could not install: `{commit}` refers to no commit in this repository\n  \
             next: the build is of the last merge's commit; fetch or restore it here, then `ris install`"
        )
    } else {
        format!("could not install: resolving `{commit}` to a commit: {git_error}")
    })
}

/// Rename the staged program over the installed one, and record its
/// commit as installed; the full hash of the commit.
pub fn place(root: &Path, cfg: &InstallConfig, staged: Staged) -> Result<String, CliError> {
    let paths = cfg.paths(root);
    fs::rename(&staged.path, &paths.to)
        .map_err(|e| failed(&paths, &staged.full, &format!("installing: {e}")))?;
    fs::write(&paths.installed, format!("{}\n", staged.full))?;
    let _ = fs::remove_file(&paths.failed);
    Ok(staged.full)
}

/// Record the build of `full` as failed, so it is not retried on every
/// command, and the error that says so.
fn failed(paths: &Paths, full: &str, e: &str) -> CliError {
    let _ = crate::parent_dir::made(&paths.failed);
    let _ = fs::write(&paths.failed, format!("{full}\n"));
    CliError::Other(format!(
        "could not install the build of {}: {e}\n  next: fix the build on the phase branch, then `ris install`",
        short(full)
    ))
}

/// What the catch-up before one of the person's commands did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaughtUp {
    /// The last good build was installed; the line says so, which also
    /// says that the program now running is older than the one
    /// installed.
    Installed(String),
    /// Its build failed; a warning.
    Failed(String),
    /// It was not installed, since work runs apart from its command
    /// ([`crate::work`]) in the installed program; the line says so.
    Waits(String),
}

/// The items whose `ris done` or `ris merge` runs apart from its
/// command in the project at `root`, each once, in order. An effect: it
/// reads `.osiris/work` ([`crate::work::running`]); [`waits`] and
/// [`installed_under`] decide from what it read.
pub fn running_items(root: &Path) -> Vec<ItemId> {
    crate::work::running(root)
        .into_iter()
        .map(|r| r.item)
        .dedup()
        .collect()
}

/// The items `running` lists, as a line shows them.
fn items_line(running: &[ItemId]) -> String {
    running.iter().map(ItemId::to_string).join(", ")
}

/// The line a catch-up prints in place of installing the build of
/// `full`, the commit of `item`'s merge, while the checks or the merge
/// of the items `running` run: the installed program is not replaced
/// under them, since a command of the older build that meets an event
/// of the newer one is cut off part way. `None` when nothing runs, and
/// the build is installed.
pub fn waits(item: ItemId, full: &str, running: &[ItemId]) -> Option<String> {
    (!running.is_empty()).then(|| {
        format!(
            "a newer ris, the build of {} ({item}, the last merge), waits for the checks or merge running for {}; \
             the person's first command after they end installs it, or `ris install` does now",
            short(full),
            items_line(running)
        )
    })
}

/// The line `ris install` adds where it installs while the checks or
/// the merge of the items `running` run: they go on in the build that
/// started them. `None` when nothing runs.
pub fn installed_under(running: &[ItemId]) -> Option<String> {
    (!running.is_empty()).then(|| {
        format!(
            "the checks or merge running for {} go on in the build that started them",
            items_line(running)
        )
    })
}

/// Install the last good build when it is not what is installed, its
/// build has not already failed, and no work runs apart from its
/// command ([`waits`]). That is asked before the build, and again after
/// it, right before the rename, since work can start while the build
/// runs and a build takes minutes; where work runs then, the built
/// program is left staged and nothing is recorded, so the next catch-up
/// builds it again. The second look does not close the window: a
/// worker that starts between it and the rename runs in the program
/// renamed over, since no lock is held across every start of a worker
/// ([`crate::work`] locks each item's start apart). `None` when there
/// is nothing to do: no `[install]`, no merge yet, or already current.
pub fn catch_up(root: &Path, cfg: &InstallConfig, log: &[Event]) -> Option<CaughtUp> {
    let (item, commit) = last_merged(log)?;
    let paths = cfg.paths(root);
    let full = crate::git::commit(root, &commit).ok()?;
    if read_trimmed(&paths.installed).as_deref() == Some(full.as_str())
        || read_trimmed(&paths.failed).as_deref() == Some(full.as_str())
    {
        return None;
    }
    // Asked before the build too, so that no build is run while the
    // answer is already to wait.
    if let Some(line) = waits(item, &full, &running_items(root)) {
        return Some(CaughtUp::Waits(line));
    }
    let staged = match stage(root, cfg, &full) {
        Ok(staged) => staged,
        Err(e) => return Some(CaughtUp::Failed(format!("warning: {e}"))),
    };
    if let Some(line) = waits(item, &full, &running_items(root)) {
        return Some(CaughtUp::Waits(line));
    }
    Some(match place(root, cfg, staged) {
        Ok(full) => CaughtUp::Installed(format!(
            "installed ris from {} ({item}, the last merge) to {}",
            short(&full),
            cfg.to
        )),
        Err(e) => CaughtUp::Failed(format!("warning: {e}")),
    })
}

/// Whether the program at `exe` is the one installed at `[install].to`,
/// each path made canonical so a link to the installed program counts.
/// `None` when nothing is installed there, so there is nothing to
/// compare with. A program whose own path cannot be found is not the
/// installed one.
pub fn is_installed(root: &Path, cfg: &InstallConfig, exe: Option<&Path>) -> Option<bool> {
    let to = fs::canonicalize(cfg.paths(root).to).ok()?;
    let exe = exe.and_then(|e| fs::canonicalize(e).ok());
    Some(exe.is_some_and(|e| e == to))
}

#[cfg(test)]
#[path = "tests/install.rs"]
mod tests;
