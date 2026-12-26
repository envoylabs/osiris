//! Keeping the machine awake while the work goes: each process that
//! holds the guard against idle sleep (a seat's process that `ris up`
//! has started, the worker of an item handed over, the run of the checks
//! after merges) starts it with its own process id, and the guard ends
//! once that process is gone. A stand-in named by `[runner]
//! keep_awake_with` is the guard here, so no test runs the system's own
//! tool or changes how the machine sleeps. It writes the arguments it
//! was given to a file named for the process it was given, waits as the
//! system's tool does until that process is gone, and then writes a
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
use std::process::{Command, Output, Stdio};

/// The stand-in guard's name in the rig's directory.
const GUARD_PROGRAM: &str = "fake-guard";

/// A run that goes on until the test tells its seat to stop, then
/// finishes normally: the agent tool's result record, with only the keys
/// read.
const WAITING_AGENT: &str = concat!(
    common::until_stopped!(),
    "echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing ready\"}'\nexit 0\n"
);

/// A builder, whose run `ris up` starts.
const BUILDER: &str = "[agents.rook]\nrole = \"builder\"\n";

/// A lead, who hands an item over from the main checkout.
const LEAD: &str = "[agents.heron]\nrole = \"lead\"\n";

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "awake",
    make: project,
};

/// A repository on `main` with one commit, a project in it and its phase
/// open. Each rig writes its own configuration and its own checks.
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
    base: PathBuf,
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    /// A copy of [`PROJECT`] with the seats of `seats`, each running the
    /// stand-in agent once for each `ris up`, and `guard` as `[runner]
    /// keep_awake_with`.
    fn guarded_by(name: &str, seats: &str, guard: impl FnOnce(&Path) -> PathBuf) -> Self {
        let base = common::scratch(&format!("awake-{name}"));
        let repo = PROJECT.copy_to(&base.join("repo"));
        let bin = base.join("bin");
        fs::create_dir_all(&bin).unwrap();
        common::stand_in(&bin.join(AGENT_PROGRAM), WAITING_AGENT);
        common::built::configure(
            &repo,
            &format!(
                "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
                 wait_for_work = false\nkeep_awake_with = {}\n{seats}",
                common::built::toml_string(guard(&base).to_str().unwrap())
            ),
        );
        Self { base, repo, bin }
    }

    /// [`Rig::guarded_by`] the stand-in guard, which leaves its files in
    /// a directory of the rig's ([`Rig::given`], [`Rig::ended`]): what
    /// it was given, then, as the system's tool does with `-w`, a wait
    /// until the process named third is gone.
    fn new(name: &str, seats: &str) -> Self {
        Self::guarded_by(name, seats, |base| {
            let held = base.join("held");
            fs::create_dir_all(&held).unwrap();
            let at = base.join(GUARD_PROGRAM);
            common::stand_in(
                &at,
                &format!(
                    "printf '%s\\n' \"$*\" > '{held}/part.'\"$3\" && \
                     mv '{held}/part.'\"$3\" '{held}/given.'\"$3\"\n\
                     while kill -0 \"$3\" 2>/dev/null; do sleep 0.05; done\n\
                     : > '{held}/ended.'\"$3\"\n",
                    held = held.display()
                ),
            );
            at
        })
    }

    /// [`Rig::new`] with a lead, heron, whose checkout is the main one on
    /// the phase's branch.
    fn with_lead(name: &str) -> Self {
        let rig = Self::new(name, LEAD);
        common::built::git(&rig.repo, &["switch", "-q", "phase/P-1"]);
        rig
    }

    /// Write the project's checks file: `ok`, which runs at `ris done`
    /// and `ris merge`, and `e2e`, which runs after merges, each the
    /// command given.
    fn checks(&self, ok: &str, e2e: &str) {
        fs::write(
            self.repo.join(common::built::CHECKS_FILE),
            format!(
                "[checks.ok]\ncommand = '{ok}'\n\n\
                 [checks.e2e]\ncommand = '{e2e}'\nwhen = \"after-merge\"\n"
            ),
        )
        .unwrap();
    }

    /// Where the stand-in guard is.
    fn guard(&self) -> PathBuf {
        self.base.join(GUARD_PROGRAM)
    }

    /// The file the stand-in guard started for `process` writes what it
    /// was given to.
    fn given(&self, process: i32) -> PathBuf {
        self.base.join(format!("held/given.{process}"))
    }

    /// The file the stand-in guard started for `process` writes as it
    /// ends.
    fn ended(&self, process: i32) -> PathBuf {
        self.base.join(format!("held/ended.{process}"))
    }

    /// A file of the test's own, outside the repository, as a check's
    /// command names it.
    fn file(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }

    /// `ris <args>` as `agent`, with the stand-in agent first on PATH,
    /// not yet run.
    fn command(&self, agent: &str, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        // Mutable by interface: `std::process::Command` takes its
        // arguments and its environment through `&mut self`.
        let mut command = common::ris_command(&self.repo, Some(agent));
        command.args(args).env("PATH", path);
        command
    }

    /// [`Rig::command`], run to its end.
    fn ris(&self, agent: &str, args: &[&str]) -> Output {
        self.command(agent, args).run()
    }

    fn ok(&self, agent: &str, args: &[&str]) -> String {
        common::printed(args, self.ris(agent, args))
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

    /// The one process the stand-in guard has been started for, by the
    /// file it wrote: for a rig in which one process holds the guard.
    fn guarded(&self) -> i32 {
        common::until_some("the stand-in guard to write what it was given", || {
            fs::read_dir(self.base.join("held"))
                .unwrap()
                .find_map(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_str()?
                        .strip_prefix("given.")?
                        .parse()
                        .ok()
                })
        })
    }

    /// The process that runs a check whose command is
    /// [`Rig::noting_its_runner`], once the check has started.
    fn runner_of_check(&self) -> i32 {
        let noted = common::until_some("the check to note the process that runs it", || {
            fs::read_to_string(self.file("runner")).ok()
        });
        noted
            .trim_end()
            .parse()
            .unwrap_or_else(|e| panic!("the check noted no process id ({e}): {noted}"))
    }

    /// A check's command that notes the process that runs it, which ris
    /// starts it from, for [`Rig::runner_of_check`], and then waits until
    /// the test opens the gate ([`Rig::open_gate`]).
    fn noting_its_runner(&self) -> String {
        format!(
            "echo $PPID > {runner}.part && mv {runner}.part {runner}; \
             while [ ! -e {gate} ]; do sleep 0.05; done",
            runner = self.file("runner").display(),
            gate = self.file("gate").display()
        )
    }

    /// Let the check that waits on the gate end.
    fn open_gate(&self) {
        fs::write(self.file("gate"), "").unwrap();
    }

    /// The guard was started for `process` with the arguments the
    /// system's tool takes, and holds while that process lives.
    fn holds_for(&self, process: i32) {
        let args = common::until_some(
            &format!("the stand-in guard to be started for process {process}"),
            || fs::read_to_string(self.given(process)).ok(),
        );
        assert_eq!(args, format!("-i -w {process}\n"));
        assert!(!common::gone(process), "the guard's process is alive");
        assert!(
            !self.ended(process).exists(),
            "the guard holds while its process lives"
        );
    }

    /// The guard started for `process` ends once that process is gone.
    fn ends_after(&self, process: i32) {
        common::until("the stand-in guard to end after its process", || {
            self.ended(process).exists()
        });
        assert!(common::gone(process));
    }

    /// Add an item, claim it as heron and commit its work: the item.
    fn committed_item(&self) -> &'static str {
        self.ok("person", &["item", "add", "one.rs", "--check", "ok"]);
        self.ok("heron", &["claim", "I-1"]);
        fs::write(self.repo.join("one.rs"), "pub fn one() {}\n").unwrap();
        common::built::commit_item(&self.repo, "feat: one.rs", "I-1", "heron");
        "I-1"
    }
}

/// A failing test must not leave a run, a check or the supervisor in the
/// background: the stand-in agent is told to stop, the gate a check
/// waits on is opened, and `ris down` pauses the seats, after which the
/// supervisor has nothing left to do.
impl Drop for Rig {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
    fn drop(&mut self) {
        let _ = fs::write(common::stop_file(&self.repo, "rook"), "");
        let _ = fs::write(self.file("gate"), "");
        let _ = self.ris("person", &["down"]);
    }
}

#[test]
fn up_starts_the_guard_for_a_seat_s_process_and_it_ends_when_the_process_does() {
    let rig = Rig::new("held", BUILDER);

    let said = rig.ok("person", &["up"]);
    assert!(
        said.contains(&format!(
            "the machine is kept from sleeping for want of input while a seat's run, its \
             handed-over work or the checks after a merge go (`{}`)",
            rig.guard().display()
        )),
        "{said}"
    );
    assert!(
        said.contains("`keep_awake = false` under [runner] in .osiris/config.toml"),
        "{said}"
    );

    // The run goes on until the test stops it, so the process the guard
    // was given lives, and the guard with it.
    let process = rig.guarded();
    rig.holds_for(process);

    rig.finish_run();
    rig.ends_after(process);
}

/// The worker that runs a handed-over item's checks and its merge holds
/// the guard: the item's check notes the process that runs it, and waits
/// while the test looks.
#[test]
fn the_worker_of_a_handed_over_item_holds_the_guard_until_it_ends() {
    let rig = Rig::with_lead("worker");
    rig.checks(&rig.noting_its_runner(), "true");
    let item = rig.committed_item();

    let asked = rig.ris("heron", &["done", item]);
    let worker = rig.runner_of_check();
    rig.holds_for(worker);

    rig.open_gate();
    let worked = common::work_after(&rig.repo, &["done", item], asked);
    assert!(worked.status.success(), "{worked:?}");
    rig.ends_after(worker);
}

/// The run of the checks after merges holds the guard: the test starts
/// `ris after-merge` itself, whose check waits while the test looks.
#[test]
fn the_run_of_the_checks_after_merges_holds_the_guard_until_it_ends() {
    let rig = Rig::with_lead("after-merge");
    rig.checks("true", &rig.noting_its_runner());
    let item = rig.committed_item();
    common::lands(&rig.repo, "heron", &["done", item]);

    let child = rig
        .command("person", &["after-merge"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let process = child.id().cast_signed();
    let run = common::Spawned::new(child);
    // The check is run by the process the test started, and the guard is
    // held for that one.
    assert_eq!(rig.runner_of_check(), process);
    rig.holds_for(process);

    rig.open_gate();
    let out = run.finish("ris after-merge");
    assert!(out.status.success(), "{out:?}");
    rig.ends_after(process);
}

#[test]
fn up_says_that_the_machine_is_not_kept_awake_where_the_guard_is_not_found() {
    let rig = Rig::guarded_by("none", BUILDER, |base| base.join("no-such-guard"));

    let said = rig.ok("person", &["up"]);
    assert!(
        said.contains(&format!(
            "the machine is not kept awake: `{}`, which guards against idle sleep, is not found",
            rig.base.join("no-such-guard").display()
        )),
        "{said}"
    );
    // The seat runs all the same.
    assert!(said.contains("rook: started"), "{said}");
    rig.finish_run();
}
