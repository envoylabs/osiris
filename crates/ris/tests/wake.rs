//! A wait in one process is woken by another process writing the log:
//! the operating system's notice of the store's write reaches the wait,
//! and the wait for the log's head ends at the event written.

mod common;
use common::Run;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ris::log_wait::{Moved, past};
use ris::project::Project;
use ris::wake::{Change, Woke};

/// How long the test waits for the notice before it fails. It bounds a
/// hang and measures no speed.
const BOUND: Duration = Duration::from_secs(60);

/// A project in a directory of the test's own, named in its canonical
/// form.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-wake-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    Project::init(&dir, false).unwrap();
    dir
}

/// Add an item to the backlog from a ris process of its own.
fn add_item_from_another_process(root: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(["item", "add", "from another process", "--phase", "none"])
        .current_dir(root)
        .env("RIS_AGENT", "person")
        .env_remove("RIS_ROOT")
        .env_remove("RIS_SEAT")
        .run();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn another_process_writing_the_log_wakes_the_wait() {
    let root = project("process");
    let p = Project::open(&root).unwrap();
    let (seen, _) = p.head().unwrap();

    // Subscribed first; then another process writes.
    let mut change = Change::of(&p);
    let writer = {
        let root = root.clone();
        std::thread::spawn(move || add_item_from_another_process(&root))
    };
    let until = Instant::now() + BOUND;
    loop {
        match change.wait(Some(until)) {
            Woke::Changed => break,
            Woke::Recheck => {}
            Woke::Deadline => panic!("no notice of the other process's write within {BOUND:?}"),
        }
    }
    writer.join().unwrap();

    // The wait for the head ends at what was written.
    assert_eq!(
        past(&p, seen, Some(Instant::now() + BOUND)).unwrap(),
        Moved::To(seen + 1)
    );
    let _ = fs::remove_dir_all(&root);
}
