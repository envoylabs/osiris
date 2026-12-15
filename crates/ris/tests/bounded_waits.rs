//! Every wait in a test is bounded. A test that waits on a process it
//! started does so through the shared helper (`common::Run`,
//! `common::finish`, `common::exited`, `common::stop`), which fails at
//! the tests' deadline naming the command and what it printed, and
//! stops it with everything it started. The helper is tested here with
//! stand-in programs, and the test sources are read for a wait on a
//! child process made outside it.

mod common;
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

/// The message a panic carried.
fn message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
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
    let mut c = Command::new("sh");
    c.arg("-c")
        .arg("echo started; sleep 100000 & echo $$ $! > \"$1\"; wait")
        .arg("never-ending")
        .arg(pids);
    c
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
    common::until("the stand-in has started its own child", || {
        fs::read_to_string(&pids).is_ok_and(|s| s.split_whitespace().count() == 2)
    });
    let ids: Vec<i32> = fs::read_to_string(&pids)
        .unwrap()
        .split_whitespace()
        .map(|p| p.parse().unwrap())
        .collect();

    // The bound is short so that the test is: what is checked is that
    // the wait ends at its bound, which `common::DEADLINE` only lengthens.
    let bound = Duration::from_millis(300);
    let start = Instant::now();
    let failed = std::panic::catch_unwind(AssertUnwindSafe(|| {
        common::finish_within(child, "the never-ending stand-in", bound)
    }));
    let took = start.elapsed();
    let said = message(failed.expect_err("a child that never ends fails the wait"));
    assert!(took >= bound, "it waited its bound, {took:?}");
    assert!(took < common::DEADLINE, "and not the tests' deadline");
    assert!(said.contains("timed out"), "{said}");
    assert!(said.contains("the never-ending stand-in"), "{said}");
    assert!(said.contains("started"), "what it printed: {said}");
    for pid in ids {
        common::until(&format!("process {pid} of the stand-in to end"), || {
            ended(pid)
        });
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_command_run_past_its_bound_is_named_in_the_failure() {
    let dir = scratch("named");
    let failed = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // A short bound, as above: the length is what the test checks.
        never_ending(&dir.join("pids")).run_within(Duration::from_millis(300))
    }));
    let said = message(failed.expect_err("a command that never ends fails"));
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
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    let tree = parser.parse(source, None).unwrap();
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "call_expression" && waits(node, source) {
            found.push(node.start_position().row + 1);
        }
        stack.extend(node.children(&mut cursor));
    }
    found.sort_unstable();
    found
}

/// Whether the call `call` is one [`unbounded_waits`] names.
fn waits(call: tree_sitter::Node, source: &str) -> bool {
    let text = |n: tree_sitter::Node| &source[n.byte_range()];
    let Some(function) = call.child_by_field_name("function") else {
        return false;
    };
    let Some(arguments) = call.child_by_field_name("arguments") else {
        return false;
    };
    match function.kind() {
        "field_expression" => {
            arguments.named_child_count() == 0
                && function
                    .child_by_field_name("field")
                    .is_some_and(|f| UNBOUNDED.contains(&text(f)))
        }
        "scoped_identifier" => {
            let named = function
                .child_by_field_name("name")
                .is_some_and(|n| UNBOUNDED.contains(&text(n)));
            let of_a_process = function.child_by_field_name("path").is_some_and(|p| {
                let last = text(p).rsplit("::").next().unwrap_or_default();
                last == "Command" || last == "Child"
            });
            named && of_a_process
        }
        _ => false,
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

/// Every `.rs` file under `dir`, leaving out the fixtures, which are
/// sources of other projects the tests read and never run.
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "fixtures") {
                sources(&path, found);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_test_waits_on_a_child_process_outside_the_helper() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let helper = tests.join("common").join("run.rs");
    let mut files = Vec::new();
    sources(&tests, &mut files);
    files.sort();
    assert!(files.len() > 1, "the test sources are read");
    let mut found = Vec::new();
    for file in files.iter().filter(|f| **f != helper) {
        let source = fs::read_to_string(file).unwrap();
        for line in unbounded_waits(&source) {
            let name = file.strip_prefix(&tests).unwrap().display();
            found.push(format!("tests/{name}:{line}"));
        }
    }
    assert!(
        found.is_empty(),
        "waits on a child process with no bound; use common::Run, common::finish, \
         common::exited or common::stop:\n  {}",
        found.join("\n  ")
    );
}
