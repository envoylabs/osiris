//! A lock let go of is free at once (`ris::lock::let_go`), whatever
//! else the process is doing. A lock belongs to the open file and not
//! to the handle, and a child process holds a copy of every open file
//! from its start until it runs its own program, so a lock that was
//! only closed is found held now and then for that long.
//!
//! Measured when this was written, over 20000 rounds of taking a lock,
//! closing its file and probing: about 600 found it held while another
//! thread started children, none with no child being started, and none
//! where the lock was unlocked before its file was closed.

use std::process::Command;

use crate::common::Run;
use ris::lock::{held, hold, let_go};

/// How many child processes the test starts, one after another, while
/// it takes and lets go of its lock.
const CHILDREN: usize = 40;

/// A lock let go of is free at once, though another thread is starting
/// child processes all the while. The probe lets go of its own hold in
/// the same way, or the next round here would find the lock owned. The
/// children are this test program itself, asked for its help, so that
/// no tool of the system is needed; each is run with the tests' bound,
/// which bounds the rounds too, since they go on while a child runs.
#[test]
fn a_lock_let_go_of_is_free_though_a_child_is_being_started() {
    let dir = std::env::temp_dir().join(format!("ris-lock-let-go-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = std::fs::canonicalize(&dir).unwrap().join("seat.wait");
    let program = std::env::current_exe().unwrap();
    let starting = std::thread::spawn(move || {
        (0..CHILDREN).for_each(|_| {
            Command::new(&program).arg("--help").run();
        })
    });
    let rounds: Vec<bool> = std::iter::repeat(())
        .take_while(|()| !starting.is_finished())
        .map(|()| {
            let file = std::fs::File::create(&path).unwrap();
            assert!(hold(&file).unwrap(), "the lock let go of is owned");
            let_go(file).unwrap();
            held(&path)
        })
        .collect();
    starting
        .join()
        .expect("the thread that starts the children");
    let found_held = rounds.iter().filter(|held| **held).count();
    assert_eq!(
        found_held,
        0,
        "of {} locks let go of while children were started, {found_held} were still held",
        rounds.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
