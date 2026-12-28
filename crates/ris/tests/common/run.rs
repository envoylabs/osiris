//! Waiting on a process a test started, with a bound. A test that waits
//! on a child with no bound (`Command::output`, `Command::status`,
//! `Child::wait`, `Child::wait_with_output`) waits for ever when the
//! child does not end, and the suite then reports nothing until the
//! check's own limit ends it. Every such wait in the tests goes through
//! here instead, so a child that does not end fails its test at
//! [`DEADLINE`], giving the command and what it had printed, and is
//! stopped with everything it started.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{DEADLINE, found_within, until};

/// Running a [`Command`] to its end with a bound on the wait.
pub trait Run {
    /// Run to its end and return what it printed, as `Command::output`
    /// does: no input, stdout and stderr captured. The command runs in
    /// a process group of its own. Panics when it cannot be started,
    /// and when it has not ended, with its output closed, by
    /// [`DEADLINE`]: then the group is killed and the panic gives the
    /// command and what it had printed.
    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn run(&mut self) -> Output;

    /// As [`Run::run`], with `bound` in place of [`DEADLINE`].
    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn run_within(&mut self, bound: Duration) -> Output;

    /// As [`Run::run`], returning the error when the command cannot be
    /// started, for a caller that reports that instead of failing. It
    /// still panics when the command does not end in time.
    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn try_run(&mut self) -> std::io::Result<Output>;
}

impl Run for Command {
    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn run(&mut self) -> Output {
        self.run_within(DEADLINE)
    }

    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn run_within(&mut self, bound: Duration) -> Output {
        let what = describe(self);
        let child = start(self).unwrap_or_else(|e| panic!("`{what}` could not start: {e}"));
        finish_within(child, &what, bound)
    }

    // Mutable by interface: `Command::spawn` starts a configured command through a mutable receiver.
    fn try_run(&mut self) -> std::io::Result<Output> {
        let what = describe(self);
        let child = start(self)?;
        Ok(finish_within(child, &what, DEADLINE))
    }
}

/// Spawn `command` as [`Run::run`] runs it.
// Mutable by interface: `Command::spawn` takes a mutable command.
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
    use itertools::Itertools;
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy())
        .join(" ")
}

/// Wait for `child`, which a test spawned, to end and close its output,
/// and return what it printed on whichever of stdout and stderr were
/// piped, as `Child::wait_with_output` does. Panics as [`Run::run`]
/// does when [`DEADLINE`] passes first; `what` says which child.
pub fn finish(child: Child, what: &str) -> Output {
    finish_within(child, what, DEADLINE)
}

/// As [`finish`], with `bound` in place of [`DEADLINE`].
// Mutable by interface: `Child::try_wait` takes a mutable child.
pub fn finish_within(mut child: Child, what: &str, bound: Duration) -> Output {
    let stdout = Drain::start(child.stdout.take());
    let stderr = Drain::start(child.stderr.take());
    // Ended, with its output closed. Once a child has ended `try_wait`
    // gives its status again, so each look asks afresh.
    let ended = found_within(
        bound,
        std::iter::repeat_with(|| {
            child
                .try_wait()
                .expect("the child's status")
                .filter(|_| stdout.ended() && stderr.ended())
        }),
    );
    match ended {
        Some(status) => Output {
            status,
            stdout: stdout.join(),
            stderr: stderr.join(),
        },
        None => hung(&mut child, what, bound, [&stdout, &stderr]),
    }
}

/// How long a hung child's output is still read once it is stopped.
/// Its pipes close when its group has ended, so this passes only where
/// something outside the group holds them open; what was read by then
/// is shown. A test that reaches it has already failed: it bounds what
/// is gathered to show, and no test waits on it.
const READ_REST: Duration = Duration::from_secs(5);

/// Stop a child that ran past `bound` and fail, saying which and showing
/// what it printed.
// Mutable by interface: `Child::kill` takes a mutable child.
fn hung(child: &mut Child, what: &str, bound: Duration, [stdout, stderr]: [&Drain; 2]) -> ! {
    stop(child);
    let _ = found_within(
        READ_REST,
        std::iter::repeat_with(|| (stdout.ended() && stderr.ended()).then_some(())),
    );
    panic!(
        "timed out after {bound:?} waiting for `{what}` to end; it was stopped\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        String::from_utf8_lossy(&stdout.so_far()),
        String::from_utf8_lossy(&stderr.so_far()),
    );
}

/// Wait for `child` to end and return how it ended, for a child whose
/// output the test reads itself. When [`DEADLINE`] passes first, the
/// child is stopped and the test fails giving `what`.
// Mutable by interface: `Child::try_wait` takes a mutable child.
pub fn exited(child: &mut Child, what: &str) -> ExitStatus {
    let ended = found_within(
        DEADLINE,
        std::iter::repeat_with(|| child.try_wait().expect("the child's status")),
    );
    ended.unwrap_or_else(|| {
        stop(child);
        panic!("timed out after {DEADLINE:?} waiting for `{what}` to end; it was stopped")
    })
}

/// Stop `child` and everything in its process group, and wait, bounded,
/// for it to end. For a long-running child a test has finished with,
/// and for one that has run past its deadline. A child that is not the
/// leader of a group of its own is killed alone: no group has its id.
// Mutable by interface: `Child::kill` takes a mutable child.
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

/// Whether the process `pid` has ended and been reaped: no process has
/// its id. For a process a test did not start itself and so cannot wait
/// on, such as the child of a stand-in.
pub fn gone(pid: i32) -> bool {
    rustix::process::Pid::from_raw(pid)
        .is_none_or(|pid| rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH))
}

/// A child a test spawned, held from the spawn until [`Spawned::finish`]
/// waits for it. Dropped before then, as when the test fails between
/// the spawn and its wait, it stops the child and everything in its
/// process group, so a failing test leaves nothing running.
pub struct Spawned(Option<Child>);

impl Spawned {
    /// Hold `child`, which the test has just spawned.
    pub fn new(child: Child) -> Self {
        Spawned(Some(child))
    }

    /// Wait for the child as [`finish`] does, giving it up, so that the
    /// guard has nothing left to stop.
    // Mutable by interface: `Drop` refuses a move out of a type that
    // implements it, so the child is taken out of its `Option`.
    pub fn finish(mut self, what: &str) -> Output {
        let child = self
            .0
            .take()
            .expect("a guard holds its child until finished");
        finish(child, what)
    }
}

impl Drop for Spawned {
    // Mutable by interface: `Drop::drop` is given `&mut self`, and a
    // `std::process::Child` is stopped through `&mut self`.
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            stop(child);
        }
    }
}

/// One of a child's output pipes, read on a thread of its own as the
/// child runs, so a child that prints a lot does not stall on a full
/// pipe, and what it printed so far can be shown when it hangs.
struct Drain {
    chunks: Receiver<Vec<u8>>,
    boundary: mpsc::Sender<Vec<u8>>,
    thread: Option<JoinHandle<()>>,
}

impl Drain {
    fn start(pipe: Option<impl Read + Send + 'static>) -> Self {
        let (send, chunks) = mpsc::channel();
        let boundary = send.clone();
        // Mutable by interface: `Read::read` takes a mutable reader.
        let thread = pipe.map(|mut pipe| {
            std::thread::spawn(move || {
                loop {
                    // Mutable by interface: `Read::read` writes into a mutable byte slice.
                    let mut chunk = [0u8; 8192];
                    match pipe.read(&mut chunk) {
                        Ok(n) if n > 0 => {
                            if send.send(chunk[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            })
        });
        Drain {
            chunks,
            thread,
            boundary,
        }
    }

    /// Whether the pipe has closed, or there was none.
    fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn so_far(&self) -> Vec<u8> {
        // Only nonempty reads are sent. Mark the current end so an outside
        // process still writing cannot keep timeout diagnostics running.
        self.boundary.send(Vec::new()).unwrap();
        self.chunks
            .try_iter()
            .take_while(|chunk| !chunk.is_empty())
            .flatten()
            .collect()
    }

    /// Everything read, once [`Drain::ended`] holds.
    fn join(self) -> Vec<u8> {
        if let Some(thread) = self.thread {
            thread.join().expect("the pipe's reader");
        }
        self.chunks.try_iter().flatten().collect()
    }
}
