//! The first run of a program in a test binary, made once per program
//! and shared by every test that asks, with its outcome.
//!
//! The operating system holds back the first run of a program file it
//! has not run before (`FIRST_RUN` in `ris.rs` beside this file says
//! what was measured). A test that runs such a program pays the hold inside
//! its own deadline unless the program has run once already; [`first_run`]
//! makes that run, under a bound of its own, before the test's command.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Run;

/// How the first run of one program ended: how long it took, or why it
/// failed. Kept so that every caller sees the same outcome.
type Outcome = Result<Duration, String>;

/// Run `program` with `args` once in this test binary, the first time
/// any thread asks for that program, with `bound` on the run; every
/// thread that asks for the same program, then or later, waits for that
/// one run and gets its outcome. A run that fails or passes `bound` is
/// not made again: its failure is every caller's.
///
/// How long the run took, or that it failed, is written to the test
/// binary's standard error past the tests' capture of their output, so
/// the check's evidence holds it whether or not a test fails.
pub fn first_run(program: &Path, args: &[&str], bound: Duration) -> Outcome {
    // The cells live as long as the binary; the map only finds them.
    static RUNS: OnceLock<Mutex<BTreeMap<PathBuf, Arc<OnceLock<Outcome>>>>> = OnceLock::new();
    let cell = RUNS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(program.to_path_buf())
        .or_default()
        .clone();
    cell.get_or_init(|| {
        let outcome = run_once(program, args, bound);
        let said = match &outcome {
            Ok(took) => format!("first run of {}: {took:?}", program.display()),
            Err(why) => format!("first run of {} failed: {why}", program.display()),
        };
        // Past the capture: libtest takes only what print! and eprint!
        // write, so this reaches the binary's own stderr.
        let _ = writeln!(std::io::stderr(), "{said}");
        outcome
    })
    .clone()
}

/// Run `program` with `args` to its end within `bound`: how long it
/// took, or why it failed. A run past `bound` is stopped by
/// [`Run::run_within`], whose panic is caught here and given as the
/// failure, so that it is kept as an outcome rather than leaving the
/// run to be made again.
fn run_once(program: &Path, args: &[&str], bound: Duration) -> Outcome {
    let start = Instant::now();
    let ran = std::panic::catch_unwind(|| {
        Command::new(program)
            .args(args)
            .current_dir(std::env::temp_dir())
            .run_within(bound)
    });
    let out = ran.map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_else(|| "it panicked".to_owned())
    })?;
    if out.status.success() {
        Ok(start.elapsed())
    } else {
        Err(format!(
            "it ended {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}
