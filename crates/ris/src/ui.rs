//! The one window on the work (`ris ui`): which view it opens on, the
//! lock that makes it the only one for a project, and whether a window
//! may be started.
//!
//! The window is held by a process of its own, `ris` run again
//! ([`holder`]), so the command that starts it gives the prompt back
//! and the window stays: across `ris up` and `ris down`, and from one
//! phase to the next, since what it shows is followed from the store
//! and not handed to it once.
//!
//! That process holds a lock on a file in the project for as long as it
//! lives ([`take`]). The operating system releases the lock however the
//! process ends, so a window that died leaves nothing to clear: the
//! file stays, unlocked, and the next window takes it.

use std::fs::File;
use std::path::{Path, PathBuf};

use ris_core::ids::Actor;

use crate::map::Opener;
use crate::project::Project;

/// The command of `ris` that opens the window, and the flag that makes
/// it the process that holds one.
pub const COMMAND: &str = "ui";
pub const HOLD: &str = "--hold";

/// A view of the window's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The progress of the work.
    Progress,
    /// The map of the open phase.
    Map,
    /// The items outside the open phase.
    Backlog,
    /// The decisions taken, to read through.
    Decisions,
    /// What the work cost and how it went, by phase and by item.
    Metrics,
}

impl View {
    /// Every view, in the order the page's bar has them.
    pub const ALL: &[View] = &[
        View::Progress,
        View::Map,
        View::Backlog,
        View::Decisions,
        View::Metrics,
    ];

    /// The view's name: as `--view` takes it, as the page's address
    /// keeps it, and as the page's own script names it.
    pub fn as_str(self) -> &'static str {
        match self {
            View::Progress => "progress",
            View::Map => "map",
            View::Backlog => "backlog",
            View::Decisions => "decisions",
            View::Metrics => "metrics",
        }
    }

    /// The view by its name.
    pub fn parse(name: &str) -> Option<View> {
        Self::ALL.iter().copied().find(|v| v.as_str() == name)
    }

    /// The view as the page's bar titles it.
    pub fn title(self) -> &'static str {
        match self {
            View::Progress => "Progress",
            View::Map => "Map",
            View::Backlog => "Backlog",
            View::Decisions => "Decisions",
            View::Metrics => "Metrics",
        }
    }
}

/// The file the window's process holds a lock on.
pub fn lock_file(p: &Project) -> PathBuf {
    p.root.join(crate::project::DIR).join("ui.lock")
}

/// Whether a live process holds the lock on `file`: whether a window on
/// the project is open. With no such file, none ever was.
pub fn held(file: &Path) -> bool {
    match File::open(file) {
        // Taken here, it was free, and is let go of at once, not left
        // to the closing of the file (`crate::lock::let_go` says why).
        // Where it cannot be let go of, it is held.
        Ok(lock) => lock.try_lock().is_err() || crate::lock::let_go(lock).is_err(),
        Err(_) => false,
    }
}

/// Take the lock on `file`, making the file if it is not there. The
/// lock is held for as long as what is returned lives; `None` when
/// another process holds it.
pub fn take(file: &Path) -> std::io::Result<Option<File>> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)?;
    Ok(lock.try_lock().is_ok().then_some(lock))
}

/// What is said when a window is asked for and one is open.
pub const ALREADY_OPEN: &str = "a window on this project is already open";

/// Whether `actor` may start a window: `Err` with the refusal. A window
/// is the person's; there is one for a project (`open` says one is
/// there); and it needs a `ris` built with one (`window`).
pub fn may_start(actor: &Actor, open: bool, window: bool) -> Result<(), String> {
    if *actor != Actor::Person {
        return Err(
            "refused: a window is the person's; a seat never opens one\n  \
             next: `ris summary` gives the same picture as text"
                .to_owned(),
        );
    }
    if open {
        return Err(format!(
            "refused: {ALREADY_OPEN}, and there is one for a project\n  \
             next: use that one; it follows the work until you close it"
        ));
    }
    if !window {
        return Err(
            "refused: this ris is built without a window, and a page in a browser cannot \
             follow the work without a port, which osiris does not open\n  \
             next: build ris with `--features window` (the build command of [install] in \
             .osiris/config.toml can say it), or run `ris summary` for the same picture as text"
                .to_owned(),
        );
    }
    Ok(())
}

/// How the window's own process is started: `ris`, the program at
/// `ris`, run again to hold a window that opens on `view`. It says the
/// window is shown, or why it is not, as the first line of its output
/// (`crate::map::SHOWN`), and is left running.
pub fn holder(ris: &Path, view: View) -> Opener {
    Opener {
        program: ris.to_string_lossy().into_owned(),
        args: [COMMAND, HOLD, "--view", view.as_str()]
            .iter()
            .map(|a| (*a).to_owned())
            .collect(),
        stays: true,
    }
}

#[cfg(test)]
#[path = "tests/ui.rs"]
mod tests;
