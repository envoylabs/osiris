//! Every wait in a test is bounded. A test that waits on a process it
//! started does so through the shared helper (`common::Run`,
//! `common::finish`, `common::exited`, `common::stop`), which fails at
//! the tests' deadline naming the command and what it printed, and
//! stops it with everything it started. The helper is tested here with
//! stand-in programs, and the test sources are read for a wait on a
//! child process made outside it.

use crate::common;
use common::Run;

use std::fs;
use std::os::unix::process::CommandExt;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-bounded-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(&dir).unwrap()
}

/// Whether the process `pid` has ended and been reaped: no process has
/// its id. The stand-in is reaped by the helper that stopped it, and its
/// own child, once orphaned, by the system.
fn ended(pid: i32) -> bool {
    rustix::process::Pid::from_raw(pid)
        .is_none_or(|pid| rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH))
}

/// A stand-in that never ends: it prints a line, starts a child of its
/// own that never ends either, writes both ids to `pids`, and waits.
fn never_ending(pids: &Path) -> Command {
    // Mutable by interface: `Command::arg` takes a mutable receiver.
    let mut c = Command::new("sh");
    c.arg("-c")
        .arg("echo started; sleep 100000 & echo $$ $! > \"$1\"; wait")
        .arg("never-ending")
        .arg(pids);
    c
}

/// The ids of the never-ending stand-in and of its own child, once it
/// has written both to `pids`.
fn started(pids: &Path) -> Vec<i32> {
    common::until("the stand-in has started its own child", || {
        fs::read_to_string(pids).is_ok_and(|s| s.split_whitespace().count() == 2)
    });
    fs::read_to_string(pids)
        .unwrap()
        .split_whitespace()
        .map(|p| p.parse().unwrap())
        .collect()
}

/// Wait until each of the processes `ids` has ended.
fn until_ended(ids: &[i32]) {
    ids.iter().for_each(|pid| {
        common::until(&format!("process {pid} of the stand-in to end"), || {
            ended(*pid)
        })
    });
}

#[test]
fn a_child_that_never_ends_fails_its_test_at_the_deadline_and_is_stopped() {
    let dir = scratch("never");
    let pids = dir.join("pids");
    let child = never_ending(&pids)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let ids = started(&pids);

    // The bound is short so that the test is: what is checked is that
    // the wait ends at its bound, which `common::DEADLINE` only lengthens.
    let bound = Duration::from_millis(300);
    let start = Instant::now();
    let failed = std::panic::catch_unwind(AssertUnwindSafe(|| {
        common::finish_within(child, "the never-ending stand-in", bound)
    }));
    let took = start.elapsed();
    let said = common::panic_text(failed.expect_err("a child that never ends fails the wait"));
    assert!(took >= bound, "it waited its bound, {took:?}");
    assert!(took < common::DEADLINE, "and not the tests' deadline");
    assert!(said.contains("timed out"), "{said}");
    assert!(said.contains("the never-ending stand-in"), "{said}");
    assert!(said.contains("started"), "what it printed: {said}");
    until_ended(&ids);
    let _ = fs::remove_dir_all(&dir);
}

/// A guard dropped with its child not yet finished stops the child and
/// what the child started in its group.
#[test]
fn a_spawned_child_dropped_unfinished_is_stopped_with_its_group() {
    let dir = scratch("dropped");
    let pids = dir.join("pids");
    let child = common::Spawned::new(
        never_ending(&pids)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap(),
    );
    let ids = started(&pids);
    drop(child);
    until_ended(&ids);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_command_run_past_its_bound_is_named_in_the_failure() {
    let dir = scratch("named");
    let failed = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // A short bound, as above: the length is what the test checks.
        never_ending(&dir.join("pids")).run_within(Duration::from_millis(300))
    }));
    let said = common::panic_text(failed.expect_err("a command that never ends fails"));
    assert!(said.contains("sh -c echo started"), "{said}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_command_that_ends_in_time_is_returned_as_output_returns_it() {
    let out = Command::new("sh")
        .args(["-c", "printf out; printf err >&2; exit 3"])
        .run();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(out.stdout, b"out");
    assert_eq!(out.stderr, b"err");
    // No input, as `Command::output` gives: a reader of it ends at once.
    let cat = Command::new("cat").run();
    assert!(cat.status.success());
    assert!(cat.stdout.is_empty());
}

#[test]
fn a_command_that_cannot_start_is_an_error_to_try_run() {
    let missing = Command::new("ris-bounded-waits-no-such-program").try_run();
    assert!(missing.is_err());
}

/// The methods that wait on a child process with no bound.
const UNBOUNDED: [&str; 4] = ["output", "status", "wait", "wait_with_output"];

/// The lines of `source` that wait on a child process with no bound: a
/// call with no arguments of one of [`UNBOUNDED`] as a method
/// (`cmd.output()`, `child.wait()`), or as a function of `Command` or
/// `Child` given the receiver (`Child::wait(&mut child)`). Text inside
/// a string or a comment is not code and is not read. A method of
/// another type with one of these names is read as a wait all the
/// same; such a call is written in the path form, with its type named
/// (`Barrier::wait(&b)`).
fn unbounded_waits(source: &str) -> Vec<usize> {
    common::calls(source)
        .iter()
        .filter(|call| waits(call))
        .map(|call| call.line)
        .collect()
}

/// Whether `call` is one [`unbounded_waits`] names.
fn waits(call: &common::Call) -> bool {
    UNBOUNDED.contains(&call.name.as_str())
        && match &call.called {
            common::Called::Method => call.arguments == 0,
            common::Called::Path(path) => {
                let last = path.rsplit("::").next().unwrap_or_default();
                last == "Command" || last == "Child"
            }
            common::Called::Bare => false,
        }
}

/// The reading finds each way of waiting with no bound, and passes over
/// what only looks like one.
#[test]
fn the_reading_finds_an_unbounded_wait() {
    let planted = r#"
fn a(dir: &Path) {
    let out = Command::new("git").current_dir(dir).output().unwrap();
    let ok = Command::new("git")
        .status()
        .unwrap();
    child.wait().unwrap();
    let all = child.wait_with_output().unwrap();
    std::process::Child::wait(&mut child).unwrap();
    Command::output(&mut cmd).unwrap();
}

fn b() {
    // child.wait() in a comment is not a call.
    let s = "cmd.output().unwrap()";
    assert!(out.status.success());
    let out = cmd.run();
    std::sync::Barrier::wait(&barrier);
    let r = rx.recv_timeout(left);
}
"#;
    assert_eq!(unbounded_waits(planted), [3, 4, 7, 8, 9, 10]);
}

#[test]
fn no_test_waits_on_a_child_process_outside_the_helper() {
    let tests = common::tests_dir();
    let helper = tests.join("common").join("run.rs");
    let files = common::test_sources();
    assert!(files.len() > 1, "the test sources are read");
    let found: Vec<_> = files
        .iter()
        .filter(|f| **f != helper)
        .flat_map(|file| {
            let source = fs::read_to_string(file).unwrap();
            let name = file.strip_prefix(&tests).unwrap().display().to_string();
            unbounded_waits(&source)
                .into_iter()
                .map(move |line| format!("tests/{name}:{line}"))
        })
        .collect();
    assert!(
        found.is_empty(),
        "waits on a child process with no bound; use common::Run, common::finish, \
         common::exited or common::stop:\n  {}",
        found.join("\n  ")
    );
}
