//! Running the `ris` under test. Every test runs it through here, so
//! what reaches it from the environment the tests run in is decided in
//! one place: a test that needs more adds it to the command it is given.

use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use serde_json::Value;

use super::first_run::first_run;
use super::{GIT_IDENTITY, Run};

/// The `ris` program under test. No test refers to it but through this.
pub const RIS: &str = env!("CARGO_BIN_EXE_ris");

/// The bound on the first run of a `ris` in a test binary, which
/// [`program_command`] makes before any test's command runs it. The
/// operating system holds back the first run of a program file it has
/// not run before, and the `ris` under test is a new file after every
/// build, as is a copy a test installs. Measured on macOS (Darwin 25.5)
/// on 2026-12-17: for a script just written, 0.2 s at the least, 15 to
/// 59 s at the worst with nothing else doing the same, a median of 16 s
/// with eight threads doing it at once, and 3 ms for each run after the
/// first; for the `ris` under test just after a rebuild, its first
/// `ris init` 20.6 s and the next two 0.2 s each, and up to 48 s at a
/// load average of about 5.6. Holds queue behind one another across the
/// machine: the three tests of `tests/action.rs`, whose `ris init` is
/// the first run of `ris` in their binary, have each timed out after
/// 180 s at once in that first run, printing nothing, and passed in
/// seconds at other times on the same code. This bound is for the hold
/// alone, which no test is about: a run of `ris --version` that does not
/// end within it is a hang, not a hold.
const FIRST_RUN: Duration = Duration::from_secs(600);

/// The `ris` under test, to run in `dir` as the seat `agent`, or as no
/// seat at all with `None`. What the tests' own environment holds that
/// would change what it does is taken away: `RIS_ROOT`, and `RIS_SEAT`,
/// which a seat of `ris up` running the tests has set and which `ris`
/// reads before `RIS_AGENT`. Colour is off, and git has
/// [`GIT_IDENTITY`] for the commits `ris` makes.
pub fn ris_command(dir: &Path, agent: Option<&str>) -> Command {
    program_command(Path::new(RIS), dir, agent)
}

/// As [`ris_command`], for a build of `ris` at `program`, such as one a
/// test installed. `program` has run once in this test binary by the
/// time this returns, under [`FIRST_RUN`] ([`first_run`]), so the
/// operating system's hold on a program it has not run before is not
/// paid inside the test's own deadline; a test fails here when that run
/// did. A file put at a path after a first run there is not run again.
pub fn program_command(program: &Path, dir: &Path, agent: Option<&str>) -> Command {
    if let Err(why) = first_run(program, &["--version"], FIRST_RUN) {
        panic!(
            "the first run of `{} --version` failed: {why}",
            program.display()
        );
    }
    // Mutable by interface: `Command::env` configures a command through a mutable receiver.
    let mut command = Command::new(program);
    command
        .current_dir(dir)
        .envs(GIT_IDENTITY)
        .env_remove("RIS_ROOT")
        .env_remove("RIS_SEAT")
        .env("NO_COLOR", "1");
    match agent {
        Some(agent) => command.env("RIS_AGENT", agent),
        None => command.env_remove("RIS_AGENT"),
    };
    command
}

/// `ris <args>` in `dir` as the seat `agent`, run to its end with a
/// bound ([`Run::run`]).
pub fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    ris_command(dir, Some(agent)).args(args).run()
}

/// What `ris <args>` printed, `out`, where the command was to succeed:
/// the test fails where it did not, with what it printed to both.
pub fn passed(args: &[&str], out: Output) -> Output {
    assert!(
        out.status.success(),
        "ris {}: {}{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// What `ris <args>`, which was to succeed ([`passed`]), printed to
/// standard output, `out` being all it printed: for a test that runs ris
/// with an environment of its own.
pub fn printed(args: &[&str], out: Output) -> String {
    String::from_utf8(passed(args, out).stdout).unwrap()
}

/// `ris <args>` in `dir` as the seat `agent`, which is to succeed: what
/// it printed to standard output ([`printed`]).
pub fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    printed(args, ris(dir, agent, args))
}

/// What `ris <args>`, which was to fail, printed to standard error, the
/// refusal, `out` being all it printed: the test fails where it passed.
pub fn refusal(args: &[&str], out: Output) -> String {
    assert!(!out.status.success(), "ris {} passed", args.join(" "));
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// `ris <args>` in `dir` as the seat `agent`, which is to fail: its
/// refusal ([`refusal`]).
pub fn refused(dir: &Path, agent: &str, args: &[&str]) -> String {
    refusal(args, ris(dir, agent, args))
}

/// `ris --json <args>` in `dir` as the seat `agent`, which is to succeed:
/// the envelope it printed, as text.
pub fn json(dir: &Path, agent: &str, args: &[&str]) -> String {
    ok(dir, agent, &[&["--json"][..], args].concat())
}

/// The data of the envelope `ris --json` printed.
fn data_of(envelope: &str) -> Value {
    serde_json::from_str::<Value>(envelope).unwrap()["data"].clone()
}

/// The data of `ris --json <args>` in `dir` as the seat `agent`
/// ([`json`]).
pub fn data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    data_of(&json(dir, agent, args))
}

/// As [`data`], with the envelope held to the committed schema for the
/// command ([`super::validate_output`]).
pub fn valid_data(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let envelope = json(dir, agent, args);
    super::validate_output(args, &envelope);
    data_of(&envelope)
}

/// `ris done` or `ris merge` (in `args`) in `dir` as `agent`, and then
/// the work it started apart from itself (`ris::work`), waited for to its
/// end: what the command printed followed by what the work printed, with
/// the work's exit code, as though the command had waited for it. A
/// command refused before it hands anything over is that refusal. The
/// work's files are read where ris keeps them, under the project's
/// `.osiris/work/`, as a test reads ris's other files.
pub fn worked(dir: &Path, agent: &str, args: &[&str]) -> Output {
    work_after(dir, args, ris(dir, agent, args))
}

/// As [`worked`], for the command `args` already run in `dir`, which
/// printed `asked`: for a test that runs ris with an environment of its
/// own.
pub fn work_after(dir: &Path, args: &[&str], asked: Output) -> Output {
    use std::os::unix::process::ExitStatusExt;
    if !asked.status.success() {
        return asked;
    }
    let work = work_dir(dir, args);
    super::until(
        &format!("the work of `ris {}` to end", args.join(" ")),
        // A worker holds the lock on its output while it runs.
        || !super::locked(&work.join("out")),
    );
    let read = |name: &str| std::fs::read(work.join(name)).unwrap_or_default();
    // A worker that left no exit code died; it is read as a failure.
    let code = String::from_utf8_lossy(&read("exit"))
        .trim()
        .parse::<i32>()
        .unwrap_or(1);
    Output {
        status: std::process::ExitStatus::from_raw(code << 8),
        stdout: [asked.stdout, read("out")].concat(),
        stderr: [asked.stderr, read("err")].concat(),
    }
}

/// As [`worked`], for work that is to succeed: what the command and its
/// work printed to standard output; the test fails with their error
/// output where either failed.
pub fn lands(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = worked(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {} and its work: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The directory of the work `args` (`done I-n` or `merge I-n`, after
/// any flags) asks for, under the project whose checkout or worktree
/// `dir` is.
fn work_dir(dir: &Path, args: &[&str]) -> std::path::PathBuf {
    let at = args
        .iter()
        .position(|a| matches!(*a, "done" | "merge"))
        .unwrap_or_else(|| panic!("`ris {}` is neither done nor merge", args.join(" ")));
    let item = args[at + 1];
    let n = item.trim_start_matches("I-").trim_start_matches('I');
    let common = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(dir)
        .run();
    let common = std::path::PathBuf::from(String::from_utf8_lossy(&common.stdout).trim());
    let root = common.parent().expect("a git directory has a parent");
    root.join(".osiris/work")
        .join(format!("I-{n}.{}", args[at]))
}
