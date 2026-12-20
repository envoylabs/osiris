//! `ris up`, `ris down` and `ris logs`: the harness declared in
//! .osiris/config.toml is brought up by doing only the difference, as
//! docker compose up -d does, brought down without losing work, and
//! each seat's output read back. A fake agent program on PATH stands in
//! for the agent tool.

use crate::common;
use common::Run;

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc;
use std::time::Instant;

use itertools::Itertools;
use ris_core::command::{Effect, seal};
use ris_core::event::{Salt, Structure};
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::{Process, WorkKind};
use serde_json::Value;

/// The seats [`Rig::new`] declares.
const SEATS: [&str; 3] = ["heron", "rook", "wren"];

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "up",
    make: project,
};

/// A repository on `main` with one commit, a project in it with the
/// seats [`SEATS`] and the stand-in agent as its runner, and its phase
/// open.
fn project(repo: &Path) {
    common::built::repository(repo);
    fs::write(
        repo.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    // ris up starts each seat for one run: these tests read how a run
    // ended, and the wait for more work that ris up otherwise asks for
    // is tested in wait_for_work.rs.
    fs::write(
        repo.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n[runner]\nprogram = \"fake-agent\"\n\
         wait_for_work = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.rook]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    common::built::person(repo, &["phase", "open", "up"]);
}

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    fn new(name: &str, agent_script: &str) -> Self {
        let base = std::env::temp_dir().join(format!("ris-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        common::stand_in(&bin.join("fake-agent"), agent_script);
        PROJECT.copy_to(&repo);
        Self { repo, bin }
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
            .args(args)
            .current_dir(&self.repo)
            .run();
        assert!(out.status.success(), "git {}", args.join(" "));
    }

    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        // A home of the test's own, so the skills `ris up` checks for are
        // in a folder the test controls and never the machine's.
        let home = self.bin.with_file_name("home");
        common::ris_command(&self.repo, Some(agent.unwrap_or("person")))
            .args(args)
            .env("PATH", path)
            .env("HOME", home)
            .run()
    }

    fn ok(&self, agent: Option<&str>, args: &[&str]) -> String {
        let out = self.ris(agent, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn events(&self, name: &str) -> Vec<Value> {
        self.ok(None, &["log"])
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == name)
            .collect()
    }

    /// Write every seat's stop file, so its fake agent exits.
    fn stop_all(&self) {
        for seat in ["heron", "rook", "wren"] {
            let _ = fs::write(self.repo.join(format!(".osiris/stop-{seat}")), "");
        }
    }

    /// The process named in the lock file `name` under `.osiris/runs/`,
    /// once one is: a seat's run (`<seat>.lock`) or the supervisor
    /// (`supervisor.lock`).
    fn pid(&self, name: &str) -> String {
        let lock = self.repo.join(".osiris/runs").join(name);
        self.until(&format!("{name} names its process"), |_| {
            fs::read_to_string(&lock).is_ok_and(|s| !s.trim().is_empty())
        });
        fs::read_to_string(&lock).unwrap().trim().to_owned()
    }

    /// Kill the process named in the lock file `name` outright, so that
    /// it records nothing.
    fn kill(&self, name: &str) {
        let pid = self.pid(name);
        assert!(
            Command::new("kill")
                .args(["-KILL", &pid])
                .run()
                .status
                .success(),
            "kill {name}"
        );
        self.until(&format!("{name} is free"), |r| {
            !lock_owned(&r.repo.join(".osiris/runs").join(name))
        });
    }

    /// Wait until `f` holds, or fail at the tests' deadline.
    fn until(&self, what: &str, f: impl Fn(&Self) -> bool) {
        common::until(what, || f(self));
    }

    /// As [`Rig::until`] for a wait on `seats`' runs: a failure describes
    /// where each of their runs stood ([`common::run_described`]).
    fn until_seats(&self, seats: &[&str], what: &str, f: impl Fn(&Self) -> bool) {
        common::until_seats(&self.repo, seats, what, || f(self));
    }
}

/// Whether a process holds the lock on the file at `path`, exclusively
/// as its owner does: a probe that cannot take it shared.
fn lock_owned(path: &std::path::Path) -> bool {
    fs::File::open(path).is_ok_and(|f| match f.try_lock_shared() {
        Ok(()) => false,
        Err(fs::TryLockError::WouldBlock) => true,
        Err(fs::TryLockError::Error(_)) => false,
    })
}

/// A failing test must not leave agents running in the background:
/// they would outlive it and slow every later run.
impl Drop for Rig {
    fn drop(&mut self) {
        self.stop_all();
    }
}

/// A running `ris` whose output is read line by line as it comes, so a
/// test can wait until it has printed something.
struct Follower {
    child: std::process::Child,
    lines: mpsc::Receiver<String>,
}

/// What a follower has printed so far, and whether its output has
/// closed.
#[derive(Clone, Default)]
struct Printed {
    text: String,
    closed: bool,
}

impl Follower {
    fn new(child: std::process::Child) -> Self {
        // Mutable by interface: `std::process::Child` hands over its
        // output only through `&mut self` (`stdout.take`).
        let mut child = child;
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }

    /// Read output, on from what was `printed` before, until `f` holds of
    /// all of it, and give all of it; or fail at the tests' deadline,
    /// showing what it printed.
    fn until(&self, printed: Printed, what: &str, f: impl Fn(&str) -> bool) -> Printed {
        self.read_until(printed, |p| f(&p.text))
            .unwrap_or_else(|p| panic!("timed out: {what}; printed:\n{}", p.text))
    }

    /// Everything it printed, on from what was `printed` before, once it
    /// has exited and closed its output, or fail at the tests' deadline.
    fn finish(self, printed: Printed) -> String {
        // Mutable by interface: `std::process::Child` is waited on through
        // `&mut self`.
        let mut child = self.child;
        common::exited(&mut child, "the follower");
        let follower = Self {
            child,
            lines: self.lines,
        };
        follower
            .read_until(printed, |p| p.closed)
            .unwrap_or_else(|p| {
                panic!(
                    "timed out: the follower's output to close; printed:\n{}",
                    p.text
                )
            })
            .text
    }

    /// Read output, on from `printed`, until `done` holds of what it has
    /// printed: that, or what it had printed when the deadline passed.
    fn read_until(
        &self,
        printed: Printed,
        done: impl Fn(&Printed) -> bool,
    ) -> Result<Printed, Printed> {
        let looks = std::iter::successors(Some(printed), |before| Some(self.read_on(before)))
            .map(|p| if done(&p) { Ok(p) } else { Err(p) });
        common::settled_within(common::DEADLINE, looks).map_err(Option::unwrap_or_default)
    }

    /// What it has printed once the lines it printed since `before` are
    /// taken in.
    fn read_on(&self, before: &Printed) -> Printed {
        let read: Vec<Option<String>> = std::iter::from_fn(|| match self.lines.try_recv() {
            Ok(line) => Some(Some(line)),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        })
        .take_while_inclusive(Option::is_some)
        .collect();
        Printed {
            text: read
                .iter()
                .flatten()
                .fold(before.text.clone(), |text, line| format!("{text}{line}\n")),
            closed: before.closed || read.last().is_some_and(Option::is_none),
        }
    }
}

/// The fake agent prints who it is and waits until a file appears, so
/// the test decides when each agent stops. As it exits it leaves a
/// file saying so, which a test can wait for.
const WAITING_AGENT: &str = "printf 'hello from %s\\n' \"$RIS_AGENT\"\n\
    while [ ! -f \"$RIS_ROOT/.osiris/stop-$RIS_AGENT\" ]; do sleep 0.05; done\n\
    : > \"$RIS_ROOT/.osiris/gone-$RIS_AGENT\"\nexit 0\n";

/// The wait these tests use ends as soon as its condition holds, and
/// with a deadline as long as it is, waits no longer than that.
#[test]
fn a_wait_ends_as_soon_as_its_condition_holds() {
    let start = Instant::now();
    let mut looks = 0;
    common::until("the third look", || {
        looks += 1;
        looks == 3
    });
    assert_eq!(looks, 3);
    assert!(start.elapsed() < common::DEADLINE);
}

/// A wait for a condition that never holds still fails, naming what it
/// waited for. Its bound here is short so the test is: the deadline the
/// other tests use is the same wait with a longer bound.
#[test]
#[should_panic(expected = "timed out: a condition that never holds")]
fn a_wait_for_what_never_happens_fails_naming_it() {
    common::until_within(
        std::time::Duration::from_millis(100),
        || false,
        || "a condition that never holds".to_owned(),
    );
}

/// `worktrees` in the configuration places a builder's worktree; one
/// inside the main checkout leaves that checkout clean.
#[test]
fn up_puts_a_worktree_where_the_configuration_says() {
    let rig = Rig::new("up-placed", WAITING_AGENT);
    let config = rig.repo.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("worktrees = \".seats/{{seat}}\"\n{c}")).unwrap();

    let out = rig.ok(None, &["up", "rook"]);
    assert!(out.contains("rook: worktree at .seats/rook"), "{out}");
    let wt = rig.repo.join(".seats/rook");
    assert!(wt.join("README").exists(), "a checkout of the repository");
    assert!(
        !rig.repo.with_file_name("repo-rook").exists(),
        "not at the default place"
    );

    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "status"]).stdout).unwrap();
    let rook = v["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap();
    assert_eq!(rook["worktree"], ".seats/rook", "{rook}");

    let porcelain = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&rig.repo)
        .run();
    assert!(
        porcelain.stdout.is_empty(),
        "the main checkout stays clean: {}",
        String::from_utf8_lossy(&porcelain.stdout)
    );

    // A template every seat would share is refused before anything runs.
    fs::write(&config, format!("worktrees = \"../shared\"\n{c}")).unwrap();
    let out = rig.ris(None, &["status"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("must contain {seat}"));
}

#[test]
fn up_does_only_the_difference_and_down_stops_without_losing_work() {
    let rig = Rig::new("up", WAITING_AGENT);
    let running = |r: &Rig| -> Vec<String> {
        let v: Value = serde_json::from_slice(&r.ris(None, &["--json", "status"]).stdout).unwrap();
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["running"] == true)
            .map(|s| s["seat"].as_str().unwrap().to_owned())
            .collect()
    };

    // An agent cannot bring the harness up.
    assert_eq!(rig.ris(Some("heron"), &["up"]).status.code(), Some(2));

    // First up: each writing seat, the lead included, gets its own
    // worktree (D-43); the auditor reads the main checkout. All three
    // start.
    let out = rig.ok(None, &["up"]);
    assert!(out.contains("rook: worktree at ../repo-rook"), "{out}");
    assert!(out.contains("heron: worktree at ../repo-heron"), "{out}");
    assert!(!out.contains("wren: worktree"), "{out}");
    for seat in ["heron", "rook", "wren"] {
        assert!(out.contains(&format!("{seat}: started")), "{out}");
    }
    rig.until("all three running", |r| running(r).len() == 3);
    // The runner's program is on PATH and the test's home holds no
    // skills: up says so, writes nothing, and names the command.
    assert!(
        out.contains("skills osiris ships are missing or differ for claude (.claude/skills:"),
        "{out}"
    );
    assert!(
        out.contains("next: `ris skill --install` writes them"),
        "{out}"
    );
    assert!(!rig.bin.with_file_name("home").join(".claude").exists());
    rig.ok(None, &["skill", "--install"]);

    // Again, with the skills in place: nothing to do.
    let out = rig.ok(None, &["up"]);
    assert_eq!(
        out.trim(),
        "nothing to do: the harness matches .osiris/config.toml"
    );
    assert_eq!(rig.events("run_started").len(), 3, "nothing started twice");

    // Each seat's output reads back as text.
    rig.until("rook's output", |r| {
        r.ok(None, &["logs", "rook"]).contains("hello from rook")
    });

    // Down: every seat is paused and lets its agent finish.
    let out = rig.ok(None, &["down"]);
    assert!(out.contains("rook: paused"), "{out}");
    for seat in SEATS {
        fs::write(rig.repo.join(format!(".osiris/stop-{seat}")), "").unwrap();
    }
    rig.until_seats(&SEATS, "all stopped", |r| running(r).is_empty());
    assert_eq!(rig.events("run_stopped").len(), 3);
    assert!(
        rig.repo.with_file_name("repo-rook").exists(),
        "worktrees are kept"
    );
    let out = rig.ok(None, &["down"]);
    assert!(
        out.starts_with("nothing to do"),
        "down is idempotent: {out}"
    );

    // Up after down resumes and starts again; only the named seat.
    for seat in ["heron", "rook", "wren"] {
        fs::remove_file(rig.repo.join(format!(".osiris/stop-{seat}"))).unwrap();
    }
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: resumed") && out.contains("rook: started"),
        "{out}"
    );
    assert!(!out.contains("heron"), "{out}");
    rig.until("rook running", |r| running(r) == ["rook"]);
    fs::write(rig.repo.join(".osiris/stop-rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook stopped", |r| running(r).is_empty());

    // Followed with --json, every line out is an envelope: JSON lines,
    // with no text or trailing document mixed in.
    let out = rig.ok(None, &["--json", "logs", "rook", "--follow"]);
    assert!(!out.trim().is_empty(), "nothing followed");
    for line in out.lines() {
        let v: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(v["ok"], true, "{line}");
        assert_eq!(v["data"]["seat"], "rook", "{line}");
        assert!(v["data"]["line"].is_string(), "{line}");
    }
    assert!(out.contains("hello from rook"), "{out}");

    // A seat in the log but removed from the file is reported, untouched.
    rig.ok(None, &["seat", "resume", "heron"]);
    rig.ok(Some("heron"), &["item", "add", "x"]);
    rig.ok(Some("heron"), &["claim", "I-1"]);
    rig.ok(
        Some("heron"),
        &[
            "decision",
            "raise",
            "--about",
            "I-1",
            "--question",
            "q",
            "--option",
            "a",
            "--option",
            "b",
            "--recommend",
            "0",
            "--rationale",
            "r",
        ],
    );
    let config = rig.repo.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(&config, c.replace("[agents.heron]\nrole = \"lead\"\n", "")).unwrap();
    let out = rig.ok(None, &["up", "wren"]);
    assert!(
        out.contains("in the log but not in the file, left alone: heron"),
        "{out}"
    );
    fs::write(rig.repo.join(".osiris/stop-wren"), "").unwrap();
    rig.until_seats(&["wren"], "wren stopped", |r| running(r).is_empty());
}

fn head_branch(dir: &std::path::Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .run();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A main checkout left on the phase branch by the layout before D-43
/// goes back to the main line at `ris up`, so seats' merges can move the
/// phase branch by a ref update; one with uncommitted changes is left
/// where it is, and up says so.
#[test]
fn up_takes_the_main_checkout_off_the_phase_branch() {
    let rig = Rig::new("up-layout", WAITING_AGENT);
    rig.git(&["switch", "-q", "phase/P-1"]);
    fs::write(rig.repo.join("README"), "changed\n").unwrap();
    let out = rig.ok(None, &["up", "wren"]);
    assert!(out.contains("left on phase/P-1"), "{out}");
    assert_eq!(head_branch(&rig.repo), "phase/P-1");
    rig.stop_all();

    rig.git(&["checkout", "-q", "--", "README"]);
    let out = rig.ok(None, &["up", "wren"]);
    assert!(out.contains("main checkout: on main"), "{out}");
    assert_eq!(head_branch(&rig.repo), "main");
}

impl Rig {
    /// Run git in `dir` and return its trimmed output.
    fn git_in(&self, dir: &std::path::Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
            .args(args)
            .current_dir(dir)
            .run();
        assert!(out.status.success(), "git {}", args.join(" "));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// Move the phase branch on by one empty commit, as another seat's
    /// merge would. The new tip.
    fn advance_phase(&self) -> String {
        let next = self.git_in(
            &self.repo,
            &[
                "commit-tree",
                "phase/P-1^{tree}",
                "-p",
                "phase/P-1",
                "-m",
                "merged elsewhere",
            ],
        );
        self.git_in(&self.repo, &["update-ref", "refs/heads/phase/P-1", &next]);
        next
    }
}

/// A builder's worktree behind the phase branch is fast-forwarded by
/// `ris up` only when that loses nothing: no claim, no commits of its
/// own, nothing uncommitted. Otherwise it is left where it is and up
/// says why.
#[test]
fn up_brings_an_idle_worktree_up_to_the_phase_branch() {
    let rig = Rig::new("up-stale", WAITING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    let head = |r: &Rig| r.git_in(&wt, &["rev-parse", "HEAD"]);

    // Idle and clean: brought up, still on its own branch.
    let tip = rig.advance_phase();
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: brought up to phase/P-1 (1 commits)"),
        "{out}"
    );
    assert_eq!(head(&rig), tip);
    assert_eq!(head_branch(&wt), "rook");

    // Up to date: nothing said about it.
    let out = rig.ok(None, &["up", "rook"]);
    assert!(!out.contains("phase/P-1"), "{out}");

    // Uncommitted changes: left alone.
    let tip = rig.advance_phase();
    fs::write(wt.join("scratch"), "work\n").unwrap();
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: 1 behind phase/P-1, left alone: its worktree has uncommitted changes"),
        "{out}"
    );
    assert_ne!(head(&rig), tip);
    fs::remove_file(wt.join("scratch")).unwrap();

    // A claimed item: left alone.
    rig.ok(Some("heron"), &["item", "add", "x"]);
    rig.ok(Some("rook"), &["claim", "I-1"]);
    let out = rig.ok(None, &["up", "rook"]);
    assert!(out.contains("left alone: it holds I-1"), "{out}");
    assert_ne!(head(&rig), tip);
}

/// A worktree with a commit of its own is never moved by `ris up`: no
/// rebase, no reset.
#[test]
fn up_leaves_a_worktree_with_its_own_commits_alone() {
    let rig = Rig::new("up-own", WAITING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("mine"), "work\n").unwrap();
    rig.git_in(&wt, &["add", "mine"]);
    rig.git_in(&wt, &["commit", "-q", "-m", "mine"]);
    let own = rig.git_in(&wt, &["rev-parse", "HEAD"]);
    rig.advance_phase();
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: 1 behind phase/P-1, left alone: its branch holds commits of its own"),
        "{out}"
    );
    assert_eq!(rig.git_in(&wt, &["rev-parse", "HEAD"]), own);
}

/// The one rebase `ris up` does: a seat's sandbox refuses writes to a
/// rules file, so a branch with a commit of its own behind a change to
/// one cannot be rebased by its seat. Up rebases it, keeping the commit,
/// once the seat's agent has stopped; while it runs, it is left alone
/// and up says why.
#[test]
fn up_rebases_a_seat_over_a_rules_file_change() {
    let rig = Rig::new("up-rules", WAITING_AGENT);
    // The rebase makes a commit, so it needs an identity.
    rig.git(&["config", "user.name", "ris"]);
    rig.git(&["config", "user.email", "ris@localhost"]);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("mine"), "work\n").unwrap();
    rig.git_in(&wt, &["add", "mine"]);
    rig.git_in(&wt, &["commit", "-q", "-m", "mine"]);
    let own = rig.git_in(&wt, &["rev-parse", "HEAD"]);

    // The phase branch gains a commit that adds a rules file, made in a
    // worktree of its own that is then removed.
    let side = rig.repo.with_file_name("repo-side");
    rig.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        side.to_str().unwrap(),
        "phase/P-1",
    ]);
    fs::write(side.join("AGENTS.md"), "rules\n").unwrap();
    rig.git_in(&side, &["add", "AGENTS.md"]);
    rig.git_in(&side, &["commit", "-q", "-m", "rules"]);
    let tip = rig.git_in(&side, &["rev-parse", "HEAD"]);
    rig.git(&["update-ref", "refs/heads/phase/P-1", &tip]);
    rig.git(&["worktree", "remove", "--force", side.to_str().unwrap()]);

    // Its agent is running: left alone.
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: 1 behind phase/P-1, which changed AGENTS.md"),
        "{out}"
    );
    assert!(out.contains("left alone: its agent is running"), "{out}");
    assert_eq!(rig.git_in(&wt, &["rev-parse", "HEAD"]), own);

    // Stopped: rebased, with its own commit on top of the phase branch.
    rig.stop_all();
    rig.until_seats(&["rook"], "rook stopped", |r| {
        r.events("run_stopped").len() == 1
    });
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: rebased onto phase/P-1 over its change to AGENTS.md"),
        "{out}"
    );
    assert_eq!(rig.git_in(&wt, &["rev-parse", "HEAD^"]), tip);
    assert_eq!(rig.git_in(&wt, &["log", "-1", "--format=%s"]), "mine");
    assert_eq!(head_branch(&wt), "rook");
    assert_eq!(fs::read_to_string(wt.join("AGENTS.md")).unwrap(), "rules\n");
    assert_eq!(fs::read_to_string(wt.join("mine")).unwrap(), "work\n");
}

/// A seat one commit ahead whose commit conflicts with the phase branch,
/// which has also changed a rules file: neither up nor the seat can
/// finish the rebase alone. Up keeps the commit on a branch named for
/// the seat, moves the worktree to the phase branch (writing the rules
/// file the seat's sandbox refuses), and tells the seat in its inbox to
/// cherry-pick the commit back and resolve the conflict itself.
#[test]
fn up_hands_a_conflicting_rebase_over_a_rules_file_change_back_to_the_seat() {
    let rig = Rig::new("up-rules-conflict", WAITING_AGENT);
    rig.git(&["config", "user.name", "ris"]);
    rig.git(&["config", "user.email", "ris@localhost"]);
    rig.ok(None, &["up", "rook"]);
    rig.ok(Some("heron"), &["item", "add", "x"]);
    rig.ok(Some("rook"), &["claim", "I-1"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("shared"), "rook's\n").unwrap();
    rig.git_in(&wt, &["add", "shared"]);
    rig.git_in(&wt, &["commit", "-q", "-m", "mine"]);
    let own = rig.git_in(&wt, &["rev-parse", "HEAD"]);
    let fork = rig.git_in(&wt, &["rev-parse", "HEAD^"]);

    // The phase branch adds a rules file and the same file, differently.
    let side = rig.repo.with_file_name("repo-side");
    rig.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        side.to_str().unwrap(),
        "phase/P-1",
    ]);
    fs::write(side.join("AGENTS.md"), "rules\n").unwrap();
    fs::write(side.join("shared"), "the phase's\n").unwrap();
    rig.git_in(&side, &["add", "AGENTS.md", "shared"]);
    rig.git_in(&side, &["commit", "-q", "-m", "rules"]);
    let tip = rig.git_in(&side, &["rev-parse", "HEAD"]);
    rig.git(&["update-ref", "refs/heads/phase/P-1", &tip]);
    rig.git(&["worktree", "remove", "--force", side.to_str().unwrap()]);

    rig.stop_all();
    rig.until_seats(&["rook"], "rook stopped", |r| {
        r.events("run_stopped").len() == 1
    });
    let out = rig.ok(None, &["up", "rook"]);
    let kept = format!("rook-kept-{}", &own[..12]);
    assert!(
        out.contains(&format!(
            "rook: moved to phase/P-1; its commits conflict with it (in shared) and are kept on {kept}"
        )),
        "{out}"
    );
    assert!(out.contains("told in its inbox"), "{out}");

    // The worktree is on the phase branch, still on the seat's branch,
    // and the commit is kept.
    assert_eq!(rig.git_in(&wt, &["rev-parse", "HEAD"]), tip);
    assert_eq!(head_branch(&wt), "rook");
    assert_eq!(rig.git_in(&wt, &["rev-parse", &kept]), own);
    assert_eq!(fs::read_to_string(wt.join("AGENTS.md")).unwrap(), "rules\n");

    // The seat is told, about its item, the cherry-pick that brings the
    // commit back.
    let inbox = rig.ok(Some("rook"), &["inbox"]);
    let range = format!("{}..{kept}", &fork[..12]);
    assert!(
        inbox.contains(&format!("`git cherry-pick {range}`")),
        "{inbox}"
    );
    assert!(inbox.contains("about I-1"), "{inbox}");
    assert!(inbox.contains("`ris done I-1`"), "{inbox}");

    // What it is told works: the cherry-pick stops on the conflict in
    // the seat's own file, not in a rules file.
    let pick = Command::new("git")
        .current_dir(&wt)
        .args(["cherry-pick", &range])
        .run();
    assert!(!pick.status.success());
    let unmerged = rig.git_in(&wt, &["diff", "--name-only", "--diff-filter=U"]);
    assert_eq!(unmerged, "shared");
}

/// The supervisor and a seat's `ris seat start` killed outright while
/// the run goes on record nothing, and status says no seat will be
/// started. Up starts a supervisor again, which, from the log alone,
/// records the stop of the run that ended without it and starts the
/// seat again, instead of counting it as running for good.
#[test]
fn a_supervisor_started_again_records_a_run_that_ended_without_it_and_starts_the_seat() {
    let rig = Rig::new("up-gone", WAITING_AGENT);
    let rook_runs = |r: &Rig, event: &str| {
        r.events(event)
            .iter()
            .filter(|e| e["structure"]["seat"] == "rook")
            .count()
    };
    rig.ok(None, &["up"]);
    // The lock names the process before it starts the agent: wait for
    // the agent's first line, so the kill leaves an agent behind.
    rig.until("rook's agent has started", |r| {
        r.ok(None, &["logs", "rook"]).contains("hello from rook")
    });
    // The supervisor goes first, so nothing records the run's end; then
    // the run's own process.
    rig.kill("supervisor.lock");
    rig.kill("rook.lock");
    // Its agent is left behind; let it go too, then clear the way for
    // the next one.
    let stop = rig.repo.join(".osiris/stop-rook");
    let gone = rig.repo.join(".osiris/gone-rook");
    fs::write(&stop, "").unwrap();
    rig.until("rook's left-behind agent exits", |_| gone.exists());
    fs::remove_file(&stop).unwrap();
    fs::remove_file(&gone).unwrap();
    assert_eq!(
        rook_runs(&rig, "run_stopped"),
        0,
        "the kill recorded nothing"
    );
    // With no supervisor, status says nothing will be started, and how
    // to bring it back.
    let status = rig.ok(None, &["status"]);
    assert!(
        status.contains("supervisor: not running, so no seat will be started or started again"),
        "{status}"
    );
    assert!(status.contains("next: `ris up` brings it back"), "{status}");
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "status"]).stdout).unwrap();
    assert_eq!(
        v["data"]["supervisor"],
        serde_json::json!({"alive": false, "due": true})
    );

    // Up starts a supervisor again, which records the run's stop and
    // starts the seat it was brought up.
    let out = rig.ok(None, &["up"]);
    assert!(
        out.contains("rook: its last run ended without being recorded"),
        "{out}"
    );
    assert!(out.contains("supervisor: started"), "{out}");
    rig.until("rook's stop is recorded and its second run started", |r| {
        rook_runs(r, "run_stopped") == 1 && rook_runs(r, "run_started") == 2
    });
    // The live ones are left as they are.
    assert!(!out.contains("heron:"), "{out}");
}

/// The supervisor, once alive, is the only process that starts a seat:
/// `ris up` run again starts no second one, and each seat's one run is
/// one the supervisor started, as its output says. (Which process is a
/// run's parent is not asked: the tools that say so differ between
/// systems.)
#[test]
fn up_twice_leaves_one_supervisor_and_only_it_starts_the_seats() {
    let rig = Rig::new("up-one-supervisor", WAITING_AGENT);
    rig.ok(None, &["up"]);
    let supervisor = rig.pid("supervisor.lock");
    rig.ok(None, &["up"]);
    assert_eq!(rig.pid("supervisor.lock"), supervisor);
    let printed =
        || fs::read_to_string(rig.repo.join(".osiris/runs/supervisor.out")).unwrap_or_default();
    rig.until("the supervisor says it started each seat", |_| {
        SEATS
            .iter()
            .all(|s| printed().contains(&format!("{s}: started (brought up by the person)")))
    });
    assert_eq!(
        rig.events("run_started").len(),
        SEATS.len(),
        "{}",
        printed()
    );
    assert_eq!(printed().matches(": started (").count(), SEATS.len());
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "summary"]).stdout).unwrap();
    assert_eq!(v["data"]["supervisor"]["alive"], true);
}

/// The summary's opening line names `ris up` only when no seat is
/// running, and a run whose process is gone does not count as one,
/// though the log still has it as running until `ris up` clears it.
#[test]
fn summary_says_when_no_seat_is_running() {
    let rig = Rig::new("up-summary", WAITING_AGENT);
    rig.ok(None, &["item", "add", "something to do"]);
    let state = |r: &Rig| -> Value {
        let v: Value = serde_json::from_slice(&r.ris(None, &["--json", "summary"]).stdout).unwrap();
        v["data"]["phase_state"].clone()
    };
    let none = "no seat is running: start them with `ris up`";
    let s = state(&rig);
    assert!(s["line"].as_str().unwrap().ends_with(none), "{s}");

    rig.ok(None, &["up", "rook"]);
    rig.until("rook running", |r| {
        state(r)["running"] == serde_json::json!(["rook"])
    });
    let s = state(&rig);
    assert!(!s["line"].as_str().unwrap().contains(none), "{s}");
    let text = rig.ok(None, &["summary"]);
    assert!(!text.lines().next().unwrap().contains(none), "{text}");

    // The supervisor and its `ris seat start` killed outright: nothing
    // records the stop.
    rig.kill("supervisor.lock");
    rig.kill("rook.lock");
    fs::write(rig.repo.join(".osiris/stop-rook"), "").unwrap();
    rig.until("the gone run is not counted", |r| {
        state(r)["running"] == serde_json::json!([])
    });
    let s = state(&rig);
    assert!(s["line"].as_str().unwrap().ends_with(none), "{s}");
    assert_eq!(rig.events("run_stopped").len(), 0, "nothing was recorded");
    // The seat's own line says it stopped and what starts it again,
    // though the log still has it as running.
    let text = rig.ok(None, &["summary"]);
    assert!(
        text.lines().any(|l| l.trim_start().starts_with("rook")
            && l.contains("stopped: ended")
            && l.ends_with("`ris up rook` starts it again")),
        "{text}"
    );
    // And that, with the supervisor gone while a run is in the log,
    // nothing will be started until `ris up`.
    assert!(
        text.contains("supervisor: not running, so no seat will be started or started again"),
        "{text}"
    );
}

/// `ris summary` shows the seats under its first line, one line each:
/// running and on what, or why it stopped and the command that brings
/// it back. `--json` carries the same as `seats`.
#[test]
fn summary_shows_each_seat_under_its_first_line() {
    let rig = Rig::new("summary-seats", ENDING_AGENT);
    rig.ok(None, &["item", "add", "something to do"]);
    let seats = |r: &Rig| -> Value {
        let out = r.ris(None, &["--json", "summary"]).stdout;
        common::validate_output(&["summary"], &String::from_utf8(out.clone()).unwrap());
        serde_json::from_slice::<Value>(&out).unwrap()["data"]["seats"].clone()
    };
    let seat = |v: &Value, name: &str| -> Value {
        v.as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap_or_else(|| panic!("{name} in {v}"))
            .clone()
    };
    // The seats' lines: those between the first line and the header.
    let lines = |r: &Rig| -> Vec<String> {
        let text = r.ok(None, &["summary"]);
        text.lines()
            .skip(1)
            .take_while(|l| !l.starts_with("P-1 open"))
            .map(|l| l.trim().to_owned())
            .collect()
    };

    // Before any run: every seat is there, not started, with its command.
    let v = seats(&rig);
    assert_eq!(v.as_array().unwrap().len(), 3, "{v}");
    for name in ["heron", "rook", "wren"] {
        let s = seat(&v, name);
        assert_eq!(s["running"], false, "{s}");
        assert_eq!(s["stopped"], Value::Null, "{s}");
        assert_eq!(s["next"], format!("ris up {name}"), "{s}");
    }
    assert_eq!(
        lines(&rig),
        [
            "heron      not started, idle; `ris up heron`",
            "rook       not started, idle; `ris up rook`",
            "wren       not started, idle; `ris up wren`",
        ]
    );

    // Each run ends its own way, heron's while it holds an item.
    rig.ok(Some("heron"), &["claim", "I-1"]);
    rig.ok(None, &["up"]);
    rig.until_seats(&SEATS, "every seat's run has ended", |r| {
        seats(r)
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["running"] == false && !s["stopped"].is_null())
    });
    let v = seats(&rig);
    assert_eq!(seat(&v, "heron")["claim"], "I-1");
    // Its run finished normally with the item in hand: holding.
    assert_eq!(seat(&v, "heron")["stopped"]["reason"], "holding");
    assert_eq!(seat(&v, "heron")["claim_state"], "claimed");
    assert_eq!(seat(&v, "rook")["stopped"]["reason"], "usage_limit");
    assert_eq!(seat(&v, "rook")["next"], "ris up rook");
    assert_eq!(
        lines(&rig),
        [
            "heron      stopped: finished with an item in hand, on I-1; `ris up heron` starts it again to finish what it holds",
            "rook       stopped: usage limit, resets 3:20am (UTC), idle; `ris up rook` once the limit resets",
            "wren       stopped: ended, idle; `ris logs wren` shows how it ended, `ris up wren` starts it again",
        ]
    );
}

/// A running seat's line in `ris summary` says so and names the item it
/// holds, and has no command to bring it back.
#[test]
fn summary_shows_a_running_seat_and_what_it_holds() {
    let rig = Rig::new("summary-running", WAITING_AGENT);
    rig.ok(None, &["item", "add", "something to do"]);
    rig.ok(Some("rook"), &["claim", "I-1"]);
    rig.ok(None, &["up", "rook"]);
    let rook = |r: &Rig| -> Value {
        let v: Value = serde_json::from_slice(&r.ris(None, &["--json", "summary"]).stdout).unwrap();
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == "rook")
            .unwrap()
            .clone()
    };
    rig.until("rook running", |r| rook(r)["running"] == true);
    let s = rook(&rig);
    assert_eq!(s["claim"], "I-1", "{s}");
    assert_eq!(s["next"], Value::Null, "{s}");
    assert_eq!(s["stopped"], Value::Null, "{s}");
    let text = rig.ok(None, &["summary"]);
    assert_eq!(
        text.lines().nth(2).map(str::trim),
        Some("rook       running, on I-1"),
        "{text}"
    );
}

/// A run whose agent tool cannot be run is reported as stopped, with
/// why, not as running. `ris up` says at once what it saw within its
/// window, so on a loaded machine a start that has not ended yet is said
/// to have started; in every case the run's failure ends up in the file
/// its `ris seat start` prints to, which the test waits for. Which line
/// `ris up` writes for each way a start goes is checked without a
/// window, through `start_of`.
#[test]
fn up_reports_a_start_that_fails() {
    let rig = Rig::new("up-fails", WAITING_AGENT);
    let config = rig.repo.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(&config, c.replace("fake-agent", "no-such-agent-tool")).unwrap();
    let out = rig.ok(None, &["up", "wren"]);
    let failure = "could not run `no-such-agent-tool`";
    assert!(
        out.contains(&format!("wren: started and already stopped: {failure}"))
            || out.contains("wren: started; "),
        "{out}"
    );
    let printed = rig.repo.join(".osiris/runs/wren.start");
    rig.until("wren's start prints its failure", |_| {
        fs::read_to_string(&printed).is_ok_and(|p| p.starts_with(failure))
    });
}

/// A seat marked `start = false` is attended: a person runs it. Up gives
/// it a worktree and nothing more; down does not pause it; a pause the
/// person set on it is not undone by up.
#[test]
fn up_and_down_leave_an_attended_seat_alone() {
    let rig = Rig::new("up-attended", WAITING_AGENT);
    let config = rig.repo.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        c.replace(
            "[agents.rook]\nrole = \"builder\"\n",
            "[agents.rook]\nrole = \"builder\"\nstart = false\n",
        ),
    )
    .unwrap();
    let seats_of = |r: &Rig, event: &str| -> Vec<String> {
        r.events(event)
            .iter()
            .map(|e| e["structure"]["seat"].as_str().unwrap().to_owned())
            .collect()
    };
    let rook = "rook".to_owned();

    let out = rig.ok(None, &["up"]);
    assert!(out.contains("rook: worktree at ../repo-rook"), "{out}");
    assert!(!out.contains("rook: started"), "{out}");
    assert!(
        out.contains("attended (start = false), left alone: rook"),
        "{out}"
    );
    rig.until("heron and wren started", |r| {
        seats_of(r, "run_started").len() == 2
    });
    assert!(!seats_of(&rig, "run_started").contains(&rook));

    // Down pauses the unattended seats only.
    let out = rig.ok(None, &["down"]);
    assert!(
        out.contains("heron: paused") && out.contains("wren: paused"),
        "{out}"
    );
    assert!(out.contains("left alone: rook"), "{out}");
    assert!(!seats_of(&rig, "seat_paused").contains(&rook));

    // The person pauses rook by hand; up resumes the others, not rook,
    // and still starts nothing for it.
    rig.ok(None, &["seat", "pause", "rook"]);
    let out = rig.ok(None, &["up"]);
    assert!(
        out.contains("heron: resumed") && !out.contains("rook: resumed"),
        "{out}"
    );
    assert!(!seats_of(&rig, "seat_resumed").contains(&rook));
    assert!(!seats_of(&rig, "run_started").contains(&rook));
}

/// Each seat ends its run its own way: rook on the agent tool's usage
/// limit, heron having finished with nothing held, wren cut off with no
/// result record. A result record is one line of the tool's stream
/// JSON, with only the keys read.
const ENDING_AGENT: &str = "case \"$RIS_AGENT\" in\n\
    rook) echo '{\"type\":\"result\",\"is_error\":true,\"result\":\"You have hit your 5-hour limit - resets 3:20am (UTC)\"}' ;;\n\
    heron) echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing left\"}' ;;\n\
    esac\nexit 0\n";

/// `ris status` says why a seat that is not running stopped, read from
/// how its last run ended, and `--json` carries it.
#[test]
fn status_says_why_each_stopped_seat_stopped() {
    let rig = Rig::new("stopped", ENDING_AGENT);
    let status = |r: &Rig| -> Value {
        serde_json::from_slice(&r.ris(None, &["--json", "status"]).stdout).unwrap()
    };
    // Before any run, nothing is said.
    let seats = status(&rig)["data"]["seats"].clone();
    assert!(
        seats
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["stopped"].is_null()),
        "{seats}"
    );
    rig.ok(None, &["up"]);
    rig.until_seats(&SEATS, "every seat's run has ended", |r| {
        let v = status(r);
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["running"] == false && !s["stopped"].is_null())
    });
    let v = status(&rig);
    common::validate_output(&["status"], &serde_json::to_string(&v).unwrap());
    let stopped = |name: &str| {
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()["stopped"]
            .clone()
    };
    assert_eq!(
        stopped("rook"),
        serde_json::json!({"reason": "usage_limit", "resets": "3:20am (UTC)", "ready": [], "waits_on": []})
    );
    assert_eq!(
        stopped("heron"),
        serde_json::json!({"reason": "nothing_left", "resets": null, "ready": [], "waits_on": []})
    );
    assert_eq!(
        stopped("wren"),
        serde_json::json!({"reason": "ended", "resets": null, "ready": [], "waits_on": []})
    );
    let text = rig.ok(None, &["status"]);
    let line = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name} in:\n{text}"))
            .to_owned()
    };
    assert!(
        line("rook").ends_with("stopped: usage limit, resets 3:20am (UTC)"),
        "{text}"
    );
    assert!(
        line("heron").ends_with("stopped: nothing left to claim"),
        "{text}"
    );
    assert!(line("wren").ends_with("stopped: ended"), "{text}");

    // Paused by the person, a seat whose run finished says so.
    rig.ok(None, &["seat", "pause", "heron"]);
    assert!(
        rig.ok(None, &["status"])
            .lines()
            .any(|l| l.starts_with("heron") && l.ends_with("stopped: paused by the person")),
    );
}

/// Every seat's run finishes normally holding nothing, as a seat's does
/// when it takes what it was shown for an empty list.
const FINISHING_AGENT: &str = "\
    echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing ready\"}'\nexit 0\n";

/// A seat that stops holding nothing while the open phase has an item
/// it could claim is said to have stopped with work ready, the items
/// named and the command that starts it given, in `ris status` and `ris
/// summary` and in their JSON. A seat whose role claims nothing, and
/// every seat once nothing is ready, is said to have nothing left.
#[test]
fn a_seat_that_stops_with_work_ready_for_it_is_not_said_to_have_nothing_left() {
    let rig = Rig::new("work-ready", FINISHING_AGENT);
    rig.ok(None, &["item", "add", "the work"]);
    rig.ok(None, &["up"]);
    let json = |r: &Rig, command: &str| -> Value {
        let out = r.ris(None, &["--json", command]).stdout;
        let v: Value = serde_json::from_slice(&out).unwrap();
        common::validate_output(&[command], &serde_json::to_string(&v).unwrap());
        v
    };
    rig.until_seats(&SEATS, "every seat's run has ended", |r| {
        json(r, "status")["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["running"] == false && !s["stopped"].is_null())
    });
    let stopped = |command: &str, name: &str| {
        json(&rig, command)["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()["stopped"]
            .clone()
    };
    let ready = serde_json::json!({"reason": "work_ready", "resets": null, "ready": ["I-1"], "waits_on": []});
    let none =
        serde_json::json!({"reason": "nothing_left", "resets": null, "ready": [], "waits_on": []});
    for command in ["status", "summary"] {
        assert_eq!(stopped(command, "heron"), ready, "{command}");
        assert_eq!(stopped(command, "rook"), ready, "{command}");
        // An auditor claims no item: the item is not its work.
        assert_eq!(stopped(command, "wren"), none, "{command}");
    }

    let status = rig.ok(None, &["status"]);
    let lines: Vec<&str> = status.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("rook"))
        .unwrap_or_else(|| panic!("rook in:\n{status}"));
    assert!(
        lines[at].ends_with("stopped: work ready for it: I-1"),
        "{status}"
    );
    assert_eq!(
        lines[at + 1].trim_start(),
        "next: `ris logs rook` shows why it stopped, `ris up rook` starts it again",
        "{status}"
    );
    let summary = rig.ok(None, &["summary"]);
    assert!(
        summary.lines().any(|l| l.trim_start()
            == "rook       stopped: work ready for it: I-1, idle; \
                `ris logs rook` shows why it stopped, `ris up rook` starts it again"),
        "{summary}"
    );

    // Nothing ready: the same runs are read as having nothing left.
    rig.ok(
        None,
        &["item", "retire", "I-1", "--reason", "not to be built"],
    );
    for command in ["status", "summary"] {
        for seat in ["heron", "rook", "wren"] {
            assert_eq!(stopped(command, seat), none, "{command} {seat}");
        }
    }
}

/// Watching the seats: `ris logs` with no seat prints every seat's
/// output with its seat in front, and followed it streams them all
/// until none is running; `ris status` shows what each running seat
/// last did and how long ago, and marks one quiet for longer than
/// `[runner] quiet_after_seconds` as possibly stuck.
#[test]
fn every_seat_is_watched_in_one_stream_and_a_quiet_one_is_marked() {
    let rig = Rig::new("watch-seats", WAITING_AGENT);
    let prefixed = [
        "heron | hello from heron",
        "rook  | hello from rook",
        "wren  | hello from wren",
    ];
    rig.ok(None, &["up"]);
    rig.until("every seat has spoken", |r| {
        let out = r.ok(None, &["logs"]);
        prefixed.iter().all(|p| out.lines().any(|l| l == *p))
    });

    // Status: each running seat's last activity, not stuck by default.
    let status = |r: &Rig| -> Value {
        serde_json::from_slice(&r.ris(None, &["--json", "status"]).stdout).unwrap()
    };
    let seat = |v: &Value, name: &str| -> Value {
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()
            .clone()
    };
    let rook = seat(&status(&rig), "rook");
    assert_eq!(rook["activity"]["last"], "hello from rook", "{rook}");
    assert_eq!(rook["activity"]["stuck"], false, "{rook}");
    assert!(rook["activity"]["quiet_seconds"].is_u64(), "{rook}");
    let text = rig.ok(None, &["status"]);
    assert!(text.contains("ago: hello from rook"), "{text}");
    assert!(!text.contains("possibly stuck"), "{text}");

    // With no quiet time allowed, a seat that has said nothing since is
    // marked.
    let config = rig.repo.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        c.replace("[runner]\n", "[runner]\nquiet_after_seconds = 0\n"),
    )
    .unwrap();
    // Stuck is quiet for longer than zero seconds, measured from the run
    // file's modification time, whose resolution differs between file
    // systems: wait until it shows.
    rig.until("rook is marked stuck", |r| {
        seat(&status(r), "rook")["activity"]["stuck"] == true
    });
    let text = rig.ok(None, &["status"]);
    assert!(text.contains("possibly stuck: quiet"), "{text}");

    // Followed with no seat: one stream of every seat, which ends once
    // no seat is running. With --json, one envelope per line.
    let path = format!(
        "{}:{}",
        rig.bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let follow = |args: &[&str]| {
        common::ris_command(&rig.repo, Some("person"))
            .args(args)
            .env("PATH", &path)
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap()
    };
    let text = Follower::new(follow(&["logs", "-f"]));
    let json = Follower::new(follow(&["--json", "logs", "--follow"]));
    // Both followers are reading before the seats stop: each has printed
    // every seat's line.
    let text_so_far = text.until(
        Printed::default(),
        "the text follower prints every seat",
        |out| prefixed.iter().all(|p| out.lines().any(|l| l == *p)),
    );
    let json_so_far = json.until(
        Printed::default(),
        "the json follower prints every seat",
        |out| {
            ["heron", "rook", "wren"]
                .iter()
                .all(|s| out.contains(&format!("\"seat\":\"{s}\"")))
        },
    );
    rig.stop_all();
    let text = text.finish(text_so_far);
    for p in prefixed {
        assert!(text.lines().any(|l| l == p), "{p} in:\n{text}");
    }
    let json = json.finish(json_so_far);
    // Each followed line is an envelope of the committed schema.
    common::validate_output(&["logs", "--follow"], &json);
    let seats: Vec<String> = json
        .lines()
        .map(|l| {
            let v: Value = serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}"));
            assert_eq!(v["ok"], true, "{l}");
            assert!(v["data"]["line"].is_string(), "{l}");
            v["data"]["seat"].as_str().unwrap().to_owned()
        })
        .collect();
    for s in ["heron", "rook", "wren"] {
        assert!(seats.iter().any(|x| x == s), "{s} in:\n{json}");
    }

    // Nothing running: no activity is shown.
    assert!(
        ["heron", "rook", "wren"]
            .iter()
            .all(|s| seat(&status(&rig), s)["activity"].is_null())
    );
}

/// The fake agent writes the arguments it was started with, one to a
/// line, where the test reads them, then waits as `WAITING_AGENT` does.
const TELLING_AGENT: &str = "\
    printf '%s\\n' \"$@\" > \"$RIS_ROOT/.osiris/args-$RIS_AGENT\"\n\
    while [ ! -f \"$RIS_ROOT/.osiris/stop-$RIS_AGENT\" ]; do sleep 0.05; done\n\
    exit 0\n";

/// A seat's run can end in the middle of the rebase it does before `ris
/// merge`, leaving its worktree on a detached head with a conflict. The
/// worktree is still the seat's: status shows it with the rebase named,
/// `ris worktree` says it is there and advises removing nothing, and up
/// starts the seat in it, makes no other, and tells it the rebase is
/// unfinished.
#[test]
fn a_worktree_with_an_unfinished_rebase_is_still_the_seats() {
    let rig = Rig::new("up-mid-rebase", TELLING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("shared"), "rook's\n").unwrap();
    rig.git_in(&wt, &["add", "shared"]);
    rig.git_in(&wt, &["commit", "-q", "-m", "mine"]);

    // The phase branch adds the same file, differently.
    let side = rig.repo.with_file_name("repo-side");
    rig.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        side.to_str().unwrap(),
        "phase/P-1",
    ]);
    fs::write(side.join("shared"), "the phase's\n").unwrap();
    rig.git_in(&side, &["add", "shared"]);
    rig.git_in(&side, &["commit", "-q", "-m", "theirs"]);
    let tip = rig.git_in(&side, &["rev-parse", "HEAD"]);
    rig.git(&["update-ref", "refs/heads/phase/P-1", &tip]);
    rig.git(&["worktree", "remove", "--force", side.to_str().unwrap()]);

    rig.stop_all();
    rig.until_seats(&["rook"], "rook stopped", |r| {
        r.events("run_stopped").len() == 1
    });
    let rebase = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(["rebase", "phase/P-1"])
        .current_dir(&wt)
        .run();
    assert!(!rebase.status.success(), "the rebase stops on the conflict");
    assert_eq!(head_branch(&wt), "HEAD", "git leaves the head detached");

    let text = rig.ok(None, &["status"]);
    let line = text.lines().find(|l| l.starts_with("rook ")).unwrap();
    assert!(
        line.contains("[rebase of rook onto phase/P-1 unfinished]"),
        "{text}"
    );
    assert!(!line.contains("no worktree"), "{text}");
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "status"]).stdout).unwrap();
    let rook = v["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap()
        .clone();
    assert!(rook["worktree"].is_string(), "{rook}");
    assert!(rook["branch"].is_null(), "{rook}");
    assert_eq!(rook["rebase"]["branch"], "rook", "{rook}");
    assert_eq!(rook["rebase"]["onto"], "phase/P-1", "{rook}");

    let again = rig.ris(None, &["worktree", "rook"]);
    let said = String::from_utf8_lossy(&again.stderr);
    assert!(!again.status.success());
    assert!(said.contains("rook's worktree is already at"), "{said}");
    assert!(!said.contains("git worktree remove"), "{said}");

    // Up starts it there, and the run is told of the rebase.
    fs::remove_file(rig.repo.join(".osiris/stop-rook")).unwrap();
    let args = rig.repo.join(".osiris/args-rook");
    fs::remove_file(&args).unwrap();
    let out = rig.ok(None, &["up", "rook"]);
    assert!(!out.contains("worktree at"), "no worktree is made: {out}");
    assert!(!out.contains("failed to start"), "{out}");
    rig.until("rook's run is told its arguments", |_| args.exists());
    let told = fs::read_to_string(&args).unwrap();
    assert!(
        told.contains("a rebase of rook onto phase/P-1 is unfinished in your worktree"),
        "{told}"
    );
    let unmerged = rig.git_in(&wt, &["diff", "--name-only", "--diff-filter=U"]);
    assert_eq!(unmerged, "shared", "the rebase is left as it was");
}

/// A path at a seat's place that is no worktree of the repository is
/// refused, in words that advise removing no worktree; and a seat that
/// cannot be started does not stop the others named with it.
#[test]
fn up_refuses_a_plain_directory_at_a_seats_place_and_starts_the_others() {
    let rig = Rig::new("up-plain-dir", TELLING_AGENT);
    let place = rig.repo.with_file_name("repo-rook");
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join("notes"), "someone's\n").unwrap();

    let out = rig.ok(None, &["up", "rook", "wren"]);
    assert!(
        out.contains("rook: failed to start: ")
            && out.contains("exists and is not a worktree of this repository"),
        "{out}"
    );
    assert!(!out.contains("git worktree remove"), "{out}");
    rig.until("wren started", |r| {
        r.events("run_started")
            .iter()
            .any(|e| e["structure"]["seat"] == "wren")
    });
    assert!(
        !rig.events("run_started")
            .iter()
            .any(|e| e["structure"]["seat"] == "rook"),
        "rook is not started"
    );
    assert_eq!(
        fs::read_to_string(place.join("notes")).unwrap(),
        "someone's\n",
        "what is there is left as it was"
    );

    let alone = rig.ris(None, &["worktree", "rook"]);
    let said = String::from_utf8_lossy(&alone.stderr);
    assert!(!alone.status.success());
    assert!(
        said.contains("exists and is not a worktree of this repository"),
        "{said}"
    );
    assert!(!said.contains("git worktree remove"), "{said}");
}

/// rook brought up alone, its agent running, holding I-1, an item the
/// person added.
fn rook_running_with_an_item(name: &str) -> Rig {
    let rig = Rig::new(name, WAITING_AGENT);
    rig.ok(None, &["item", "add", "the work"]);
    rig.ok(None, &["up", "rook"]);
    rig.until_seats(&["rook"], "rook's run to start", |r| {
        r.events("run_started").len() == 1
    });
    rig.ok(Some("rook"), &["claim", "I-1"]);
    rig
}

/// rook's line in `ris status`.
fn status_line(rig: &Rig, seat: &str) -> String {
    let text = rig.ok(None, &["status"]);
    text.lines()
        .find(|l| l.starts_with(seat))
        .unwrap_or_else(|| panic!("{seat} in:\n{text}"))
        .to_owned()
}

/// `ris down --now` ends a running seat's agent at once, the run ending
/// itself: the agent does not run to its end, its run's stop is recorded,
/// its claim stays, and what it had not committed stays in its worktree.
#[test]
fn down_now_ends_a_running_agent_and_keeps_its_claim_and_its_changes() {
    let rig = rook_running_with_an_item("down-now");
    let tree = rig.repo.with_file_name("repo-rook");
    fs::write(tree.join("wip.txt"), "not committed\n").unwrap();
    assert!(
        status_line(&rig, "rook").contains("running"),
        "{}",
        status_line(&rig, "rook")
    );

    let said = rig.ok(None, &["down", "--now", "rook"]);
    assert!(
        said.contains(
            "rook: paused now; ris ends its agent; I-1 stays claimed, and what is not committed \
             stays in its worktree"
        ),
        "{said}"
    );
    rig.until_seats(
        &["rook"],
        "rook's run to be ended and its stop recorded",
        |r| r.events("run_stopped").len() == 1,
    );
    assert!(
        !rig.repo.join(".osiris/gone-rook").exists(),
        "the agent was ended, not let run to its end"
    );
    assert!(
        tree.join("wip.txt").exists(),
        "what was not committed stays"
    );
    let line = status_line(&rig, "rook");
    assert!(
        line.contains("holds I-1") && line.contains("uncommitted") && line.contains("paused"),
        "{line}"
    );
    assert!(!line.contains("running"), "{line}");
}

/// Append `structures` to the log of the project in `repo` as a seat
/// could, through `ris_core` and the store, with no `ris` command: the
/// store is under `.osiris/`, which a seat's sandbox may write, and an
/// entry the chain accepts needs no secret.
fn forge(repo: &std::path::Path, structures: Vec<Structure>) {
    use ris_core::store::Store;
    let l = ris::project::Project::open(repo).unwrap().load().unwrap();
    let effects = structures
        .into_iter()
        .map(|structure| Effect {
            structure,
            text: Default::default(),
        })
        .collect();
    // Stamped with the time of the log's head, so that the test reads no
    // clock: the entries follow it, as a seat's would.
    let at = l.log.last().map_or(0, |e| e.at);
    let events = seal(&l.state, effects, at, || Salt([7; 16]));
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`.
    let mut store =
        ris_store_sqlite::SqliteStore::open(&repo.join(".osiris/store.sqlite")).unwrap();
    store.append(&events).unwrap();
}

/// `ris down --now` signals no process by a number it has read (D-285).
/// The test does what a seat could: it appends to the log a
/// `run_started` of rook and a `work_begun` of rook's `ris done I-1`,
/// each naming a process that leads a group of its own and is no part
/// of rook's run, writes that process's id in the run's held lock file,
/// and makes a work directory for the `ris done` whose lock it holds.
/// That process runs on, and rook's own run is ended all the same.
#[test]
fn down_now_stops_no_process_that_the_log_or_a_file_names() {
    let rig = rook_running_with_an_item("down-now-forged");
    // A process that runs until its input closes, as it does when the
    // test lets go of it or ends.
    // Mutable by interface: `std::process::Child` is asked whether it
    // has ended, and gives up its input, through `&mut self`.
    let mut bystander = Command::new("cat")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let named = Process {
        id: bystander.id(),
        group: bystander.id(),
    };

    // In the lock file of rook's run, which the run goes on holding.
    let lock = rig.repo.join(".osiris/runs/rook.lock");
    rig.pid("rook.lock");
    fs::write(&lock, format!("{}\n", named.id)).unwrap();
    assert!(lock_owned(&lock), "the run still holds its lock");

    // A work directory no command made, said to be rook's, whose worker
    // the log is made to name.
    let work = rig.repo.join(".osiris/work/I-1.done");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("seat"), "rook").unwrap();
    let out = fs::File::create(work.join("out")).unwrap();
    out.lock().unwrap();
    let rook = AgentName("rook".to_owned());
    forge(
        &rig.repo,
        vec![
            Structure::RunStarted {
                seat: rook.clone(),
                by: Some(Actor::Person),
                holding: vec![ItemId(1)],
                process: Some(named),
            },
            Structure::WorkBegun {
                item: ItemId(1),
                kind: WorkKind::Done,
                by: Actor::Agent(rook),
                process: named,
            },
        ],
    );

    rig.ok(None, &["down", "--now", "rook"]);
    rig.until_seats(
        &["rook"],
        "rook's run to end and its stop to be recorded",
        |r| !lock_owned(&lock) && r.events("run_stopped").len() == 1,
    );
    assert!(
        !rig.repo.join(".osiris/gone-rook").exists(),
        "the agent was ended, not let run to its end"
    );
    assert_eq!(
        bystander.try_wait().unwrap(),
        None,
        "the process the log and the files named runs on"
    );

    // The stop of the run was recorded while the work made by hand still
    // holds its lock. The supervisor looks for as long as it does, and
    // ends once it is let go.
    assert!(lock_owned(&work.join("out")), "the work's lock is held");
    out.unlock().unwrap();
    rig.until("the supervisor to end", |r| {
        !lock_owned(&r.repo.join(".osiris/runs/supervisor.lock"))
    });
    assert_eq!(
        bystander.try_wait().unwrap(),
        None,
        "the process the log and the files named runs on"
    );
    drop(bystander.stdin.take());
    let ended = common::finish(bystander, "the bystander, its input closed");
    assert!(ended.status.success(), "it ended by itself: {ended:?}");
}

/// `ris down --at-commit` lets a seat finish its item, commit it and hand
/// it over: `ris done` says the merge waits for `ris up`, and the work it
/// starts records the item done and makes no merge, with words that say
/// the commit is kept and the merge waits for `ris up`. After `ris up`,
/// the seat's inbox names `ris done` for the item, which hands it over
/// again, and it lands.
#[test]
fn down_at_commit_keeps_the_commit_and_the_merge_waits_for_up() {
    let rig = rook_running_with_an_item("down-at-commit");
    let said = rig.ok(None, &["down", "--at-commit", "rook"]);
    assert!(
        said.contains(
            "rook: paused at its commit; it finishes and hands over I-1, which ris checks, and \
             once they pass its merge waits for `ris up rook`"
        ),
        "{said}"
    );
    assert!(
        status_line(&rig, "rook").contains("paused: finishing, stops at its commit"),
        "{}",
        status_line(&rig, "rook")
    );

    let tree = rig.repo.with_file_name("repo-rook");
    fs::write(tree.join("work.txt"), "the work\n").unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
            .args(args)
            .current_dir(&tree)
            .run();
        assert!(out.status.success(), "git {}", args.join(" "));
    };
    git(&["add", "-A"]);
    git(&[
        "commit",
        "-q",
        "-m",
        "feat: the work",
        "-m",
        "Item: I-1\nAgent: rook",
    ]);

    let handed = common::worked(&tree, "rook", &["done", "I-1"]);
    let out = String::from_utf8_lossy(&handed.stdout);
    assert!(
        out.contains("I-1 handed over at")
            && out.contains("you are paused at your commit, so its merge waits for `ris up`"),
        "{out}"
    );
    let err = String::from_utf8_lossy(&handed.stderr);
    assert!(!handed.status.success(), "{err}");
    assert!(
        err.contains(
            "refused: rook is paused by the person at its commit: the commit of I-1 is kept, and \
             its merge waits for `ris up rook`"
        ),
        "{err}"
    );
    let shown = rig.ok(None, &["show", "I-1"]);
    assert!(
        shown.starts_with("I-1 done "),
        "the item is done and not merged: {shown}"
    );

    // The agent ends its session; `ris up` starts it again, and its inbox
    // names the hand-over as next.
    fs::write(rig.repo.join(".osiris/stop-rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's run to stop", |r| {
        r.events("run_stopped").len() == 1
    });
    fs::remove_file(rig.repo.join(".osiris/stop-rook")).unwrap();
    let up = rig.ok(None, &["up", "rook"]);
    assert!(up.contains("rook: resumed"), "{up}");
    let inbox = rig.ok(Some("rook"), &["inbox"]);
    assert!(inbox.contains("then ris done I-1"), "{inbox}");
    let landed = common::lands(&tree, "rook", &["done", "I-1"]);
    assert!(landed.contains("I-1 merged at"), "{landed}");
}

/// `ris up --finish` starts a paused seat that holds an item to finish
/// it, taking nothing new, and pauses it once its run stops; a seat that
/// holds nothing is not started, and the command says so.
#[test]
fn up_finish_starts_a_seat_only_to_finish_what_it_holds() {
    let rig = rook_running_with_an_item("up-finish");
    rig.ok(None, &["item", "add", "more work"]);
    rig.ok(None, &["down", "rook"]);
    fs::write(rig.repo.join(".osiris/stop-rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's run to stop", |r| {
        r.events("run_stopped").len() == 1
    });
    fs::remove_file(rig.repo.join(".osiris/stop-rook")).unwrap();

    let out = rig.ok(None, &["up", "--finish", "rook", "heron"]);
    assert!(
        out.contains(
            "rook: brought up to finish I-1; it takes nothing new, and is paused once its run \
             stops"
        ),
        "{out}"
    );
    assert!(
        out.contains("heron: not started: it holds nothing to finish"),
        "{out}"
    );
    assert!(!out.contains("rook: resumed"), "{out}");
    rig.until_seats(&["rook"], "rook's second run to start", |r| {
        r.events("run_started").len() == 2
    });
    assert!(
        status_line(&rig, "rook").contains("finishing: takes nothing new"),
        "{}",
        status_line(&rig, "rook")
    );
    let claim = rig.ris(Some("rook"), &["claim", "I-2"]);
    assert!(
        String::from_utf8_lossy(&claim.stderr).contains("paused by the person"),
        "{}",
        String::from_utf8_lossy(&claim.stderr)
    );
    assert!(
        rig.events("run_started")
            .iter()
            .all(|e| e["structure"]["seat"] != "heron"),
        "heron is not started"
    );

    // Its run stops: it is down again.
    fs::write(rig.repo.join(".osiris/stop-rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's second run to stop", |r| {
        r.events("run_stopped").len() == 2
    });
    let line = status_line(&rig, "rook");
    assert!(
        line.contains("paused") && !line.contains("finishing"),
        "{line}"
    );
}
