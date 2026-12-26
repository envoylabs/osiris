//! Keeping the machine awake while ris works with nobody at it.
//!
//! A machine left alone sleeps for want of input, and a sleep cuts what
//! ris runs in the middle: a seat's run, the checks and the merge of an
//! item handed over, the checks that run after merges. Each of those
//! processes, as it begins, holds the system's own guard against idle
//! sleep for as long as it lives ([`hold_own`]): a program of the
//! system's, started with the process's id, which keeps the machine
//! awake until that process is gone and then ends by itself. Nothing
//! stops the guard and nothing records it: however the process it
//! watches ends, the guard ends after it.
//!
//! The guard is a port with one adapter for each system ([`of_system`]).
//! On macOS it is `caffeinate`, whose manual (caffeinate(8), section
//! DESCRIPTION, "Available options", read 2026-12-24 on Darwin 25.5)
//! says of `-i`: "Create an assertion to prevent the system from idle
//! sleeping." and of `-w`: "Waits for the process with the specified pid
//! to exit. Once the the process exits, the assertion is also released."
//! A system with no adapter is not kept awake, and `ris up` says so.
//! `[runner] keep_awake = false` turns the guard off, and `[runner]
//! keep_awake_with` names a program to run in the system's place, with
//! the arguments `caffeinate` takes.
//!
//! The guard is against idle sleep alone. A sleep the system begins for
//! another cause, a closed lid among them, is outside it, and seats
//! stopped that way are started again with `ris up`.

use std::process::{Command, Stdio};

use crate::config::RunnerConfig;

/// A program that keeps the machine from idle sleep while a process
/// lives: it is run with `args` and then the process's id, and ends by
/// itself once that process is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    pub program: String,
    pub args: Vec<String>,
}

/// macOS's own guard, as it is found on PATH.
const CAFFEINATE: &str = "caffeinate";

/// `program` run as `caffeinate` is: against idle sleep (`-i`), until
/// the process whose id follows is gone (`-w`).
fn as_caffeinate(program: &str) -> Guard {
    Guard {
        program: program.to_owned(),
        args: vec!["-i".to_owned(), "-w".to_owned()],
    }
}

/// The guard of the system named `os`, as `std::env::consts::OS` names
/// it: the adapter for that system, and none where ris has none.
pub fn of_system(os: &str) -> Option<Guard> {
    (os == "macos").then(|| as_caffeinate(CAFFEINATE))
}

/// Whether the machine is kept awake, and by what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The configuration turns the guard off.
    Off,
    /// ris has no guard for this system, and the configuration names
    /// none.
    NoGuard,
    /// The guard's program is not found.
    Missing(String),
    /// This guard is held.
    By(Guard),
}

/// Whether a machine whose system is `os`, with programs found on
/// `path`, is kept awake under `runner`, and by what: the program the
/// configuration names where it names one, else the system's own.
pub fn kept(runner: &RunnerConfig, os: &str, path: Option<&str>) -> Kept {
    if !runner.keep_awake {
        return Kept::Off;
    }
    let guard = runner
        .keep_awake_with
        .as_deref()
        .map(as_caffeinate)
        .or_else(|| of_system(os));
    match guard {
        None => Kept::NoGuard,
        Some(guard) if !crate::preflight::on_path(&guard.program, path) => {
            Kept::Missing(guard.program)
        }
        Some(guard) => Kept::By(guard),
    }
}

/// How this machine is kept awake under `runner`: [`kept`] for the
/// system ris runs on and the PATH of this process.
pub fn kept_here(runner: &RunnerConfig) -> Kept {
    let path = std::env::var("PATH").ok();
    kept(runner, std::env::consts::OS, path.as_deref())
}

/// What `guard` is run with for the process whose id is `process`: its
/// own arguments and then the id.
fn arguments(guard: &Guard, process: u32) -> Vec<String> {
    guard
        .args
        .iter()
        .cloned()
        .chain([process.to_string()])
        .collect()
}

/// Start `guard` for the process whose id is `process`. It reads and
/// prints nothing, and is reaped by a thread of its own when it ends,
/// which is once that process is gone.
pub fn hold(guard: &Guard, process: u32) -> std::io::Result<()> {
    // Mutable by interface: `std::process::Child` is waited on, by
    // `wait`, through `&mut self`.
    let mut child = Command::new(&guard.program)
        .args(arguments(guard, process))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Keep the machine awake for as long as this process lives, where
/// `runner` and the system have a guard for it. A guard that cannot be
/// started stops nothing: the work goes on, and the process says on its
/// error output that the machine is not kept awake.
pub fn hold_own(runner: &RunnerConfig) {
    if let Kept::By(guard) = kept_here(runner)
        && let Err(e) = hold(&guard, std::process::id())
    {
        eprintln!(
            "the machine is not kept awake: `{}` could not be run: {e}",
            guard.program
        );
    }
}

#[cfg(test)]
#[path = "tests/awake.rs"]
mod tests;
