//! Keeping the machine awake while a seat runs: the seat's process that
//! `ris up` has started starts the guard against idle sleep with its own
//! process id, and the guard ends once that process is gone. A stand-in
//! named by `[runner] keep_awake_with` is the guard here, so no test
//! runs the system's own tool or changes how the machine sleeps. It
//! writes the arguments it was given to a file, waits as the system's
//! tool does until the process it was given is gone, and then writes a
//! second file.
//!
//! Whether the machine is kept awake, and what `ris up` says of it, is
//! decided by functions tested beside them (`src/tests/awake.rs`,
//! `src/cmd/tests/up.rs`).

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// The stand-in guard's name in the rig's directory of stand-ins.
const GUARD_PROGRAM: &str = "fake-guard";

/// A run that goes on until the test tells its seat to stop, then
/// finishes normally: the agent tool's result record, with only the keys
/// read.
const WAITING_AGENT: &str = concat!(
    common::until_stopped!(),
    "echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing ready\"}'\nexit 0\n"
);

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "awake",
    make: project,
};

/// A repository on `main` with one commit, a project in it and its phase
/// open. Each rig writes its own configuration.
fn project(repo: &Path) {
    common::built::repository(repo, common::built::README, common::built::Init::Local);
    fs::write(
        repo.join(common::built::CHECKS_FILE),
        common::built::CHECK_OK,
    )
    .unwrap();
    common::built::configure(repo, "");
    common::built::person(repo, &["phase", "open", "awake"]);
}

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    /// A copy of [`PROJECT`] whose builder rook runs the stand-in agent
    /// once for each `ris up`, with `guard` as `[runner] keep_awake_with`.
    fn new(name: &str, guard: &str) -> Self {
        let base = common::scratch(&format!("awake-{name}"));
        let repo = PROJECT.copy_to(&base.join("repo"));
        let bin = base.join("bin");
        fs::create_dir_all(&bin).unwrap();
        common::stand_in(&bin.join(AGENT_PROGRAM), WAITING_AGENT);
        common::built::configure(
            &repo,
            &format!(
                "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
                 wait_for_work = false\nkeep_awake_with = {}\n\
                 [agents.rook]\nrole = \"builder\"\n",
                common::built::toml_string(guard)
            ),
        );
        Self { repo, bin }
    }

    /// `ris <args>` as the person, with the stand-in agent first on PATH.
    fn ris(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        common::ris_command(&self.repo, Some("person"))
            .args(args)
            .env("PATH", path)
            .run()
    }

    fn ok(&self, args: &[&str]) -> String {
        common::printed(args, self.ris(args))
    }

    /// Tell rook's stand-in agent to stop waiting, and wait until the
    /// process `ris up` started for rook has printed that its run ended.
    fn finish_run(&self) {
        fs::write(common::stop_file(&self.repo, "rook"), "").unwrap();
        common::until_seats(&self.repo, &["rook"], "rook's start to end", || {
            fs::read_to_string(self.repo.join(".osiris/runs/rook.start"))
                .is_ok_and(|printed| printed.contains("rook stopped (exit 0)"))
        });
    }
}

/// A failing test must not leave a run or the supervisor in the
/// background: the stand-in agent is told to stop, and `ris down`
/// pauses the seat, after which the supervisor has nothing left to do.
impl Drop for Rig {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
    fn drop(&mut self) {
        let _ = fs::write(common::stop_file(&self.repo, "rook"), "");
        let _ = self.ris(&["down"]);
    }
}

#[test]
fn up_starts_the_guard_for_a_seat_s_process_and_it_ends_when_the_process_does() {
    let base = common::scratch("awake-guard-files");
    let given = base.join("given");
    let ended = base.join("ended");
    let guard_at = base.join(GUARD_PROGRAM);
    // The stand-in guard: what it was given, then, as the system's tool
    // does with `-w`, a wait until the process named third is gone.
    common::stand_in(
        &guard_at,
        &format!(
            "printf '%s\\n' \"$*\" > '{given}.part' && mv '{given}.part' '{given}'\n\
             while kill -0 \"$3\" 2>/dev/null; do sleep 0.05; done\n\
             : > '{ended}'\n",
            given = given.display(),
            ended = ended.display()
        ),
    );
    let rig = Rig::new("held", guard_at.to_str().unwrap());

    let said = rig.ok(&["up"]);
    assert!(
        said.contains(&format!(
            "the machine is kept from sleeping for want of input while a seat's run, its \
             handed-over work or the checks after a merge go (`{}`)",
            guard_at.display()
        )),
        "{said}"
    );
    assert!(
        said.contains("`keep_awake = false` under [runner] in .osiris/config.toml"),
        "{said}"
    );

    let args = common::until_some("the stand-in guard to write what it was given", || {
        fs::read_to_string(&given).ok()
    });
    let process: i32 = args
        .trim_end()
        .strip_prefix("-i -w ")
        .unwrap_or_else(|| panic!("the guard was given: {args}"))
        .parse()
        .unwrap_or_else(|e| panic!("the guard was given no process id ({e}): {args}"));
    // The run goes on until the test stops it, so the process the guard
    // was given lives, and the guard with it.
    assert!(!common::gone(process), "the guard's process is alive");
    assert!(!ended.exists(), "the guard holds while the seat's run goes");

    rig.finish_run();
    common::until("the stand-in guard to end after the seat's process", || {
        ended.exists()
    });
    assert!(common::gone(process));
}

#[test]
fn up_says_that_the_machine_is_not_kept_awake_where_the_guard_is_not_found() {
    let base = common::scratch("awake-no-guard");
    let nowhere = base.join("no-such-guard");
    let rig = Rig::new("none", nowhere.to_str().unwrap());

    let said = rig.ok(&["up"]);
    assert!(
        said.contains(&format!(
            "the machine is not kept awake: `{}`, which guards against idle sleep, is not on PATH",
            nowhere.display()
        )),
        "{said}"
    );
    // The seat runs all the same.
    assert!(said.contains("rook: started"), "{said}");
    rig.finish_run();
}
