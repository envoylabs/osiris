//! Running the `ris` under test. Every test runs it through here, so
//! what reaches it from the environment the tests run in is decided in
//! one place: a test that needs more adds it to the command it is given.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Duration;

use super::{GIT_IDENTITY, Run};

/// The `ris` program under test. No test names it but through this.
pub const RIS: &str = env!("CARGO_BIN_EXE_ris");

/// The bound on the first run of [`RIS`] in a test binary, which
/// [`first_run`] makes before any test's command. The operating system
/// holds back the first run of a program file it has not run before,
/// and the `ris` under test is a new file after every build. Measured
/// on macOS (Darwin 25.5) on 2026-12-17 for a script just written: 0.2 s
/// at the least, 15 to 59 s at the worst with nothing else doing the
/// same, a median of 16 s with eight threads doing it at once, and 3 ms
/// for each run after the first. Holds queue behind one another across
/// the machine. The holds were measured for scripts, not for `ris`;
/// what fits them is that the three tests of `tests/action.rs`, whose
/// `ris init` is the first run of `ris` in their binary, each timed out
/// after 180 s at once in that first run, printing nothing, on a machine
/// where several seats built and tested, and passed in seconds at other
/// times on the same code. This bound is for the hold alone, which no
/// test is about: a run of `ris --version` that does not end within it
/// is a hang, not a hold.
const FIRST_RUN: Duration = Duration::from_secs(600);

/// Run [`RIS`] once, the first time any test of this binary is about
/// to, and wait for it, so that the operating system's hold on a program
/// it has not run before (see [`FIRST_RUN`]) is paid here, under a
/// bound of its own, and not inside the [`super::DEADLINE`] of whichever
/// tests happen to run it first. Every other thread that asks meanwhile
/// waits for the same run.
fn first_run() {
    static RAN: OnceLock<()> = OnceLock::new();
    RAN.get_or_init(|| {
        let out = Command::new(RIS)
            .arg("--version")
            .current_dir(std::env::temp_dir())
            .run_within(FIRST_RUN);
        assert!(
            out.status.success(),
            "the first run of `{RIS} --version` failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    });
}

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
/// test installed. The `ris` under test has run once by the time this
/// returns ([`first_run`]).
pub fn program_command(program: &Path, dir: &Path, agent: Option<&str>) -> Command {
    first_run();
    // `Command` is built through `&mut self`: std offers no other way.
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
