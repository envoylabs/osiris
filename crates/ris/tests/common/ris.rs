//! Running the `ris` under test. Every test runs it through here, so
//! what reaches it from the environment the tests run in is decided in
//! one place: a test that needs more adds it to the command it is given.

use std::path::Path;
use std::process::{Command, Output};

use super::{GIT_IDENTITY, Run};

/// The `ris` program under test. No test names it but through this.
pub const RIS: &str = env!("CARGO_BIN_EXE_ris");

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
/// test installed.
pub fn program_command(program: &Path, dir: &Path, agent: Option<&str>) -> Command {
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
