//! Waiting on a process a test started, with a bound. A test that waits
//! on a child with no bound (`Command::output`, `Command::status`,
//! `Child::wait`, `Child::wait_with_output`) waits for ever when the
//! child does not end, and the suite then reports nothing until the
//! check's own limit ends it. Every such wait in the tests goes through
//! here instead, so a child that does not end fails its test at
//! [`DEADLINE`], naming the command and what it had printed, and is
//! stopped with everything it started.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{DEADLINE, until};

/// How often a wait looks again at the child and its output.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Running a [`Command`] to its end with a bound on the wait.
pub trait Run {
    /// Run to its end and return what it printed, as `Command::output`
    /// does: no input, stdout and stderr captured. The command runs in
    /// a process group of its own. Panics when it cannot be started,
    /// and when it has not ended, with its output closed, by
    /// [`DEADLINE`]: then the group is killed and the panic names the
    /// command and what it had printed.
    fn run(&mut self) -> Output;

    /// As [`Run::run`], with `bound` in place of [`DEADLINE`].
    fn run_within(&mut self, bound: Duration) -> Output;

    /// As [`Run::run`], returning the error when the command cannot be
    /// started, for a caller that reports that instead of failing. It
    /// still panics when the command does not end in time.
    fn try_run(&mut self) -> std::io::Result<Output>;
}

impl Run for Command {
    fn run(&mut self) -> Output {
        self.run_within(DEADLINE)
    }

    fn run_within(&mut self, bound: Duration) -> Output {
        let what = describe(self);
        let child = start(self).unwrap_or_else(|e| panic!("`{what}` could not start: {e}"));
        finish_within(child, &what, bound)
    }

    fn try_run(&mut self) -> std::io::Result<Output> {
        let what = describe(self);
        let child = start(self)?;
        Ok(finish_within(child, &what, DEADLINE))
    }
}

/// Spawn `command` as [`Run::run`] runs it.
fn start(command: &mut Command) -> std::io::Result<Child> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
}

/// The command as a person would type it, for a failure's message.
pub fn describe(command: &Command) -> String {
    let mut words = vec![command.get_program().to_string_lossy().into_owned()];
    words.extend(command.get_args().map(|a| a.to_string_lossy().into_owned()));
    words.join(" ")
}

/// Wait for `child`, which a test spawned, to end and close its output,
/// and return what it printed on whichever of stdout and stderr were
/// piped, as `Child::wait_with_output` does. Panics as [`Run::run`]
/// does when [`DEADLINE`] passes first; `what` names the child.
pub fn finish(child: Child, what: &str) -> Output {
    finish_within(child, what, DEADLINE)
}

/// As [`finish`], with `bound` in place of [`DEADLINE`].
pub fn finish_within(mut child: Child, what: &str, bound: Duration) -> Output {
    let stdout = Drain::start(child.stdout.take());
    let stderr = Drain::start(child.stderr.take());
    let start = Instant::now();
    let mut status = None;
    loop {
        if status.is_none() {
            status = child.try_wait().expect("the child's status");
        }
        if let Some(status) = status
            && stdout.ended()
            && stderr.ended()
        {
            return Output {
                status,
                stdout: stdout.join(),
                stderr: stderr.join(),
            };
        }
        if start.elapsed() >= bound {
            hung(&mut child, what, bound, [&stdout, &stderr]);
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// How long a hung child's output is still read once it is stopped.
/// Its pipes close when its group has ended, so this passes only where
/// something outside the group holds them open; what was read by then
/// is shown.
const READ_REST: Duration = Duration::from_secs(5);

/// Stop a child that ran past `bound` and fail, naming it and showing
/// what it printed.
fn hung(child: &mut Child, what: &str, bound: Duration, [stdout, stderr]: [&Drain; 2]) -> ! {
    stop(child);
    let start = Instant::now();
    while !(stdout.ended() && stderr.ended()) && start.elapsed() < READ_REST {
        std::thread::sleep(LOOK_AGAIN);
    }
    panic!(
        "timed out after {bound:?} waiting for `{what}` to end; it was stopped\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        String::from_utf8_lossy(&stdout.so_far()),
        String::from_utf8_lossy(&stderr.so_far()),
    );
}

/// Wait for `child` to end and return how it ended, for a child whose
/// output the test reads itself. When [`DEADLINE`] passes first, the
/// child is stopped and the test fails naming `what`.
pub fn exited(child: &mut Child, what: &str) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the child's status") {
            return status;
        }
        if start.elapsed() >= DEADLINE {
            stop(child);
            panic!("timed out after {DEADLINE:?} waiting for `{what}` to end; it was stopped");
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// Stop `child` and everything in its process group, and wait, bounded,
/// for it to end. For a long-running child a test has finished with,
/// and for one that has run past its deadline. A child that is not the
/// leader of a group of its own is killed alone: no group has its id.
pub fn stop(child: &mut Child) {
    let group = rustix::process::Pid::from_child(child);
    // No such group (the child was not started in one of its own, or
    // everything in it has ended) leaves nothing to stop.
    let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    let _ = child.kill();
    until("a stopped child to end", || {
        child.try_wait().is_ok_and(|s| s.is_some())
    });
}

/// One of a child's output pipes, read on a thread of its own as the
/// child runs, so a child that prints a lot does not stall on a full
/// pipe, and what it printed so far can be shown when it hangs.
struct Drain {
    read: Arc<Mutex<Vec<u8>>>,
    thread: Option<JoinHandle<()>>,
}

impl Drain {
    fn start(pipe: Option<impl Read + Send + 'static>) -> Self {
        let read = Arc::new(Mutex::new(Vec::new()));
        let thread = pipe.map(|mut pipe| {
            let read = Arc::clone(&read);
            std::thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    read.lock().unwrap().extend_from_slice(&chunk[..n]);
                }
            })
        });
        Drain { read, thread }
    }

    /// Whether the pipe has closed, or there was none.
    fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn so_far(&self) -> Vec<u8> {
        self.read.lock().unwrap().clone()
    }

    /// Everything read, once [`Drain::ended`] holds.
    fn join(mut self) -> Vec<u8> {
        if let Some(thread) = self.thread.take() {
            thread.join().expect("the pipe's reader");
        }
        self.so_far()
    }
}
