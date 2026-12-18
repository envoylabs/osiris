//! The description a test prints when a seat's run does not stop in
//! time (`common::run_described`) shows what the start printed, the end
//! of the latest run file, and whether the run lock is owned.

use crate::common;

use std::fs;
use std::path::PathBuf;

/// A project root of the test's own, with its runs directory, named in
/// its canonical form.
fn root(name: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("ris-run-described-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join(".osiris/runs")).unwrap();
    fs::canonicalize(base).unwrap()
}

#[test]
fn it_shows_the_start_the_latest_run_files_end_and_the_lock_held_then_free() {
    let root = root("whole");
    let runs = root.join(".osiris/runs");
    fs::write(runs.join("rook.start"), "the start said this\n").unwrap();
    fs::write(runs.join("rook-3.jsonl"), "older run\n").unwrap();
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    fs::write(runs.join("rook-12.jsonl"), lines.join("\n")).unwrap();
    let lock = fs::File::create(runs.join("rook.lock")).unwrap();
    lock.lock().unwrap();

    let held = common::run_described(&root, "rook");
    assert!(held.contains("the start said this"), "{held}");
    assert!(held.contains("rook-12.jsonl"), "the latest run: {held}");
    assert!(!held.contains("older run"), "{held}");
    assert!(
        held.contains("line 11") && held.contains("line 30"),
        "{held}"
    );
    assert!(
        !held.contains("line 10\n"),
        "only the last 20 lines: {held}"
    );
    assert!(held.contains("run lock: held"), "{held}");

    lock.unlock().unwrap();
    let free = common::run_described(&root, "rook");
    assert!(free.contains("run lock: free"), "{free}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn it_says_so_where_the_seat_has_no_start_run_or_lock() {
    let root = root("empty");
    let none = common::run_described(&root, "rook");
    assert!(none.contains("start printed:\n(not read:"), "{none}");
    assert!(none.contains("(no run file)"), "{none}");
    assert!(none.contains("run lock: not there"), "{none}");
    let _ = fs::remove_dir_all(&root);
}
