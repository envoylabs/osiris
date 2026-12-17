//! What a test that waits for a seat's run to stop prints when the wait
//! runs out: where the run stood, so that a failure names where the run
//! stuck instead of only that it did not stop.

use std::fs;
use std::path::Path;

/// How many of the run file's last lines [`run_described`] shows.
const RUN_TAIL: usize = 20;

/// Wait until `done` holds, or fail once [`super::DEADLINE`] has passed
/// naming `what` and describing `seat`'s run in the project at `root`
/// ([`run_described`]).
pub fn until_seat(root: &Path, seat: &str, what: &str, mut done: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(
            start.elapsed() < super::DEADLINE,
            "timed out: {what}\n{}",
            run_described(root, seat)
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Where `seat`'s latest run in the project at `root` stands, as files
/// under `.osiris/runs` record it: what `ris up`'s start of the seat
/// printed (`<seat>.start`), the last lines of the run's file
/// (`<seat>-<n>.jsonl`), and whether a process still owns the run lock
/// (`<seat>.lock`), which the run's process holds for as long as it
/// lives.
pub fn run_described(root: &Path, seat: &str) -> String {
    let runs = root.join(".osiris/runs");
    let start = fs::read_to_string(runs.join(format!("{seat}.start")))
        .unwrap_or_else(|e| format!("(not read: {e})"));
    let run = latest_run(&runs, seat).map_or_else(
        || "(no run file)".to_owned(),
        |file| {
            let text = fs::read_to_string(&file).unwrap_or_else(|e| format!("(not read: {e})"));
            format!("{}:\n{}", file.display(), tail(&text, RUN_TAIL))
        },
    );
    let lock = match owned(&runs.join(format!("{seat}.lock"))) {
        Some(true) => "held: the run's process is alive",
        Some(false) => "free: no process holds it",
        None => "not there or not tried",
    };
    format!(
        "{seat}'s start printed:\n{start}\n{seat}'s latest run file, last {RUN_TAIL} lines, {run}\n\
         {seat}'s run lock: {lock}"
    )
}

/// The file of `seat`'s latest run in `runs`: `<seat>-<n>.jsonl` with
/// the highest `n`.
fn latest_run(runs: &Path, seat: &str) -> Option<std::path::PathBuf> {
    let prefix = format!("{seat}-");
    fs::read_dir(runs)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let n: u64 = name
                .strip_prefix(&prefix)?
                .strip_suffix(".jsonl")?
                .parse()
                .ok()?;
            Some((n, e.path()))
        })
        .max()
        .map(|(_, path)| path)
}

/// Whether the lock on the file at `path` is owned by a process, probed
/// shared so the probe never keeps its owner from it; `None` when the
/// file cannot be opened or the lock cannot be tried.
fn owned(path: &Path) -> Option<bool> {
    let file = fs::File::open(path).ok()?;
    match file.try_lock_shared() {
        Ok(()) => Some(false),
        Err(fs::TryLockError::WouldBlock) => Some(true),
        Err(fs::TryLockError::Error(_)) => None,
    }
}

/// The last `n` lines of `text`.
fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}
