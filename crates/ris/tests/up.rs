//! `ris up`, `ris down` and `ris logs`: the harness declared in
//! .osiris/config.toml is brought up by doing only the difference, as
//! docker compose up -d does, brought down without losing work, and
//! each seat's output read back. A fake agent program on PATH stands in
//! for the agent tool.

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;
use common::built::{git, git_command};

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
    common::built::repository(repo, common::built::README, common::built::Init::Local);
    fs::write(
        repo.join(common::built::CHECKS_FILE),
        common::built::CHECK_OK,
    )
    .unwrap();
    // ris up starts each seat for one run: these tests read how a run
    // ended, and the wait for more work that ris up otherwise asks for
    // is tested in wait_for_work.rs.
    common::built::configure(
        repo,
        &format!(
            "[runner]\nprogram = \"{AGENT_PROGRAM}\"\n\
         wait_for_work = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.rook]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n"
        ),
    );
    common::built::person(repo, &["phase", "open", "up"]);
}

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    fn new(name: &str, agent_script: &str) -> Self {
        let base = common::fresh(name);
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        common::stand_in(&bin.join(AGENT_PROGRAM), agent_script);
        PROJECT.copy_to(&repo);
        Self { repo, bin }
    }

    /// git in the repository ([`git`]).
    fn git(&self, args: &[&str]) {
        git(&self.repo, args);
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
        common::printed(args, self.ris(agent, args))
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
            let _ = fs::write(common::stop_file(&self.repo, seat), "");
        }
    }

    /// The process given in the lock file `name` under `.osiris/runs/`,
    /// once one is: a seat's run (`<seat>.lock`) or the supervisor
    /// (`supervisor.lock`).
    fn pid(&self, name: &str) -> String {
        let lock = self.repo.join(".osiris/runs").join(name);
        self.until(&format!("{name} gives its process"), |_| {
            fs::read_to_string(&lock).is_ok_and(|s| !s.trim().is_empty())
        });
        fs::read_to_string(&lock).unwrap().trim().to_owned()
    }

    /// Kill the process given in the lock file `name` outright, so that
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
            !common::locked(&r.repo.join(".osiris/runs").join(name))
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

/// A failing test must not leave agents running in the background:
/// they would outlive it and slow every later run.
impl Drop for Rig {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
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
const WAITING_AGENT: &str = concat!(
    "printf 'hello from %s\\n' \"$RIS_AGENT\"\n",
    common::until_stopped!(),
    ": > \"$RIS_ROOT/.osiris/gone-$RIS_AGENT\"\nexit 0\n"
);

/// The wait these tests use ends as soon as its condition holds, and
/// with a deadline as long as it is, waits no longer than that.
#[test]
fn a_wait_ends_as_soon_as_its_condition_holds() {
    let start = Instant::now();
    // Mutable by interface: `Iterator::next` takes a mutable iterator
    // to supply the next scripted answer when the wait calls its predicate.
    let mut answers = [false, false, true].into_iter();
    common::until("the third look", || {
        answers.next().expect("looked past success")
    });
    assert_eq!(answers.len(), 0, "returned before the third look");
    assert!(start.elapsed() < common::DEADLINE);
}

/// A wait for a condition that never holds still fails, saying what it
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
    common::built::reconfigure(&rig.repo, |c| {
        format!("worktrees = \".seats/{{seat}}\"\n{c}")
    });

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

    let porcelain = git(&rig.repo, &["status", "--porcelain"]);
    assert!(
        porcelain.is_empty(),
        "the main checkout stays clean: {porcelain}"
    );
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

    // First up: each writing seat, the lead included, gets its own
    // worktree (D-43); the auditor reads the main checkout. All three
    // start.
    let out = rig.ok(None, &["up"]);
    assert!(rig.repo.with_file_name("repo-rook").join("README").exists());
    assert!(
        rig.repo
            .with_file_name("repo-heron")
            .join("README")
            .exists()
    );
    assert!(!rig.repo.with_file_name("repo-wren").exists());
    rig.until("all three running", |r| running(r).len() == 3);
    // The runner's program is on PATH and the test's home holds no
    // skills: up says so, writes nothing, and gives the command.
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

    // Again, with the skills in place: nothing changes.
    let v: Value = serde_json::from_str(&rig.ok(None, &["--json", "up"])).unwrap();
    assert_eq!(v["data"]["changed"], serde_json::json!([]), "{v}");
    assert_eq!(v["data"]["skills_behind"], serde_json::json!([]), "{v}");
    assert_eq!(rig.events("run_started").len(), 3, "nothing started twice");

    // Each seat's output reads back as text.
    rig.until("rook's output", |r| {
        r.ok(None, &["logs", "rook"]).contains("hello from rook")
    });

    // Down: every seat is paused and lets its agent finish.
    let out = rig.ok(None, &["down"]);
    assert!(out.contains("rook: paused"), "{out}");
    for seat in SEATS {
        fs::write(common::stop_file(&rig.repo, seat), "").unwrap();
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

    // Up after down resumes and starts again; only the seat given.
    for seat in ["heron", "rook", "wren"] {
        fs::remove_file(common::stop_file(&rig.repo, seat)).unwrap();
    }
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: resumed") && out.contains("rook: started"),
        "{out}"
    );
    assert!(!out.contains("heron"), "{out}");
    rig.until("rook running", |r| running(r) == ["rook"]);
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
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
    assert_eq!(
        git(&rig.repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "phase/P-1"
    );
    rig.stop_all();

    rig.git(&["checkout", "-q", "--", "README"]);
    let out = rig.ok(None, &["up", "wren"]);
    assert!(out.contains("main checkout: on main"), "{out}");
    assert_eq!(
        git(&rig.repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
}

impl Rig {
    /// Move the phase branch on by one empty commit, as another seat's
    /// merge would. The new tip.
    fn advance_phase(&self) -> String {
        let next = git(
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
        git(&self.repo, &["update-ref", "refs/heads/phase/P-1", &next]);
        next
    }
}

/// A builder's worktree behind the phase branch, idle and clean as git
/// shows it, is fast-forwarded by `ris up`, and one with uncommitted
/// changes is left where it is.
#[test]
fn up_brings_an_idle_worktree_up_to_the_phase_branch() {
    let rig = Rig::new("up-stale", WAITING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    let head = || git(&wt, &["rev-parse", "HEAD"]);

    // Idle and clean: brought up, still on its own branch.
    let tip = rig.advance_phase();
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: brought up to phase/P-1 (1 commits)"),
        "{out}"
    );
    assert_eq!(head(), tip);
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]), "rook");

    // Up to date: nothing said about it.
    let out = rig.ok(None, &["up", "rook"]);
    assert!(!out.contains("phase/P-1"), "{out}");

    // Uncommitted changes, as git shows them in its worktree: left alone.
    // What else keeps a seat where it is, and the words for each, are
    // `held_back`'s, tested beside it.
    let tip = rig.advance_phase();
    fs::write(wt.join("scratch"), "work\n").unwrap();
    rig.ok(None, &["up", "rook"]);
    assert_ne!(head(), tip);
}

/// A worktree with a commit of its own is never moved by `ris up`: no
/// rebase, no reset.
#[test]
fn up_leaves_a_worktree_with_its_own_commits_alone() {
    let rig = Rig::new("up-own", WAITING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("mine"), "work\n").unwrap();
    git(&wt, &["add", "mine"]);
    git(&wt, &["commit", "-q", "-m", "mine"]);
    let own = git(&wt, &["rev-parse", "HEAD"]);
    rig.advance_phase();
    rig.ok(None, &["up", "rook"]);
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), own);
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
    git(&wt, &["add", "mine"]);
    git(&wt, &["commit", "-q", "-m", "mine"]);
    let own = git(&wt, &["rev-parse", "HEAD"]);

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
    git(&side, &["add", "AGENTS.md"]);
    git(&side, &["commit", "-q", "-m", "rules"]);
    let tip = git(&side, &["rev-parse", "HEAD"]);
    rig.git(&["update-ref", "refs/heads/phase/P-1", &tip]);
    rig.git(&["worktree", "remove", "--force", side.to_str().unwrap()]);

    // Its agent is running: left alone, as `rebase_held_back` says, the
    // rules file cited as git finds it changed.
    let out = rig.ok(None, &["up", "rook"]);
    assert!(
        out.contains("rook: 1 behind phase/P-1, which changed AGENTS.md"),
        "{out}"
    );
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), own);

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
    assert_eq!(git(&wt, &["rev-parse", "HEAD^"]), tip);
    assert_eq!(git(&wt, &["log", "-1", "--format=%s"]), "mine");
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]), "rook");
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
    git(&wt, &["add", "shared"]);
    git(&wt, &["commit", "-q", "-m", "mine"]);
    let own = git(&wt, &["rev-parse", "HEAD"]);
    let fork = git(&wt, &["rev-parse", "HEAD^"]);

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
    git(&side, &["add", "AGENTS.md", "shared"]);
    git(&side, &["commit", "-q", "-m", "rules"]);
    let tip = git(&side, &["rev-parse", "HEAD"]);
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
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), tip);
    assert_eq!(git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]), "rook");
    assert_eq!(git(&wt, &["rev-parse", &kept]), own);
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
    let pick = git_command(&wt).args(["cherry-pick", &range]).run();
    assert!(!pick.status.success());
    let unmerged = git(&wt, &["diff", "--name-only", "--diff-filter=U"]);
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
    // The lock gives the process before it starts the agent: wait for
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
    let stop = common::stop_file(&rig.repo, "rook");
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
    // With no supervisor while a run is in the log, status reads it as
    // gone and a seat as due, which `supervisor_line` says is left
    // unstarted.
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "status"]).stdout).unwrap();
    assert_eq!(v["data"]["supervisor"]["alive"], false);
    assert_eq!(v["data"]["supervisor"]["due"], true);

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

/// A supervisor killed outright records no end, and `ris status` shows
/// what it printed last, found in its output file by the start the log
/// records for it. The supervisor prints that start itself
/// (`ris::supervisor_out::start_line`, in `round_lock`), so a
/// supervisor that printed no start line, another number than the
/// log's, or printed it where the file does not receive it, leaves
/// status with nothing to show and fails this test.
#[test]
fn status_finds_what_a_supervisor_killed_outright_printed_by_its_logged_start() {
    let rig = Rig::new("up-supervisor-said", WAITING_AGENT);
    rig.ok(None, &["up"]);
    let printed =
        || fs::read_to_string(rig.repo.join(".osiris/runs/supervisor.out")).unwrap_or_default();
    let started_rook = "rook: started (brought up by the person)";
    rig.until("the supervisor says it started rook", |_| {
        printed().contains(started_rook)
    });
    let started = rig
        .events("supervisor_started")
        .last()
        .expect("up records the supervisor's start")["seq"]
        .clone();
    rig.kill("supervisor.lock");
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "status"]).stdout).unwrap();
    let run = &v["data"]["supervisor"]["latest_run"];
    assert_eq!(run["started"], started, "{v}");
    assert_eq!(run["end"], Value::Null, "{v}");
    let said = run["said"].as_array().expect("said is a list");
    assert!(
        said.iter().any(|l| l.as_str() == Some(started_rook)),
        "status shows what the supervisor printed after its start: {v}\n{}",
        printed()
    );
}

/// A run whose process is gone does not count as running in `ris
/// summary`, though the log still has it as running until `ris up`
/// clears it.
#[test]
fn summary_says_when_no_seat_is_running() {
    let rig = Rig::new("up-summary", WAITING_AGENT);
    rig.ok(None, &["item", "add", "something to do"]);
    let state = |r: &Rig| -> Value {
        let v: Value = serde_json::from_slice(&r.ris(None, &["--json", "summary"]).stdout).unwrap();
        v["data"]["phase_state"].clone()
    };
    assert_eq!(state(&rig)["running"], serde_json::json!([]));

    rig.ok(None, &["up", "rook"]);
    rig.until("rook running", |r| {
        state(r)["running"] == serde_json::json!(["rook"])
    });

    // The supervisor and its `ris seat start` killed outright: nothing
    // records the stop.
    rig.kill("supervisor.lock");
    rig.kill("rook.lock");
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
    rig.until("the gone run is not counted", |r| {
        state(r)["running"] == serde_json::json!([])
    });
    assert_eq!(rig.events("run_stopped").len(), 0, "nothing was recorded");
    // The seat is read as stopped, its run having ended with no result,
    // and given the command that starts it again, though the log still
    // has it as running; and a seat is due with no supervisor to start
    // it. The words for each are `summary_line`'s, `supervisor_line`'s
    // and the summary's opening line's, tested beside them.
    let v: Value = serde_json::from_slice(&rig.ris(None, &["--json", "summary"]).stdout).unwrap();
    let rook = v["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "rook")
        .unwrap()
        .clone();
    assert_eq!(rook["running"], false, "{rook}");
    assert_eq!(rook["stopped"]["reason"], "no_result", "{rook}");
    assert_eq!(rook["next"], "ris up rook", "{rook}");
    assert_eq!(v["data"]["supervisor"]["alive"], false);
    assert_eq!(v["data"]["supervisor"]["due"], true);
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
    // The preflight is off: on, it finds the tool missing and `ris up`
    // starts nothing (`tests/runner_codex.rs` shows that refusal).
    common::built::reconfigure(&rig.repo, |c| {
        c.replace(
            &format!("program = \"{AGENT_PROGRAM}\"\n"),
            "program = \"no-such-agent-tool\"\npreflight = false\n",
        )
    });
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
    common::built::reconfigure(&rig.repo, |c| {
        c.replace(
            "[agents.rook]\nrole = \"builder\"\n",
            "[agents.rook]\nrole = \"builder\"\nstart = false\n",
        )
    });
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

/// `ris status` and `ris summary` say why a seat that is not running
/// stopped, read from the file its last run wrote. Which reason each
/// ending, hold and pause gives is `status::stopped`'s, and the words
/// for each `seat_lines`' and `summary_line`'s, tested beside them.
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
    // The limit is dated by when the log records its run's stop, which
    // the test does not fix; its words are tested on `limit_words`.
    let rook = stopped("rook");
    assert!(rook["said_at"].is_u64(), "{rook}");
    let words = rook["words"].as_str().unwrap();
    assert!(
        words.starts_with("usage limit, as its tool said at ")
            && words.ends_with(" UTC: resets 3:20am (UTC)"),
        "{words}"
    );
    assert_eq!(
        rook,
        serde_json::json!({
            "reason": "usage_limit", "words": words,
            "resets": "3:20am (UTC)", "said_at": rook["said_at"], "restarts_at": null,
            "ready": [], "waits_on": [], "held_back": null, "last": null
        })
    );
    assert_eq!(
        stopped("heron"),
        serde_json::json!({
            "reason": "nothing_left", "words": "nothing left to claim",
            "resets": null, "said_at": null, "restarts_at": null, "ready": [], "waits_on": [],
            "held_back": null,
            "last": null
        })
    );
    assert_eq!(
        stopped("wren"),
        serde_json::json!({
            "reason": "no_result", "words": "cut off before its agent tool reported a result",
            "resets": null, "said_at": null, "restarts_at": null, "ready": [], "waits_on": [],
            "held_back": null,
            "last": null
        })
    );
    // The summary carries the same stops.
    let summary = rig.ris(None, &["--json", "summary"]).stdout;
    let summary = String::from_utf8(summary).unwrap();
    common::validate_output(&["summary"], &summary);
    let summary: Value = serde_json::from_str(&summary).unwrap();
    for name in SEATS {
        let seat = summary["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()
            .clone();
        assert_eq!(seat["stopped"], stopped(name), "{name}");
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

    // With no quiet time allowed, a seat that has said nothing since is
    // marked.
    common::built::reconfigure(&rig.repo, |c| {
        c.replace("[runner]\n", "[runner]\nquiet_after_seconds = 0\n")
    });
    // Stuck is quiet for longer than zero seconds, measured from the run
    // file's modification time, whose resolution differs between file
    // systems: wait until it shows.
    rig.until("rook is marked stuck", |r| {
        seat(&status(r), "rook")["activity"]["stuck"] == true
    });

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
const TELLING_AGENT: &str = concat!(
    "printf '%s\\n' \"$@\" > \"$RIS_ROOT/.osiris/args-$RIS_AGENT\"\n",
    common::until_stopped!(),
    "exit 0\n"
);

/// A seat's run can end in the middle of the rebase it does before `ris
/// merge`, leaving its worktree on a detached head with a conflict. The
/// worktree is still the seat's: status reads it with the rebase stated,
/// and up starts the seat in it, makes no other, and tells it the rebase
/// is unfinished.
#[test]
fn a_worktree_with_an_unfinished_rebase_is_still_the_seats() {
    let rig = Rig::new("up-mid-rebase", TELLING_AGENT);
    rig.ok(None, &["up", "rook"]);
    let wt = rig.repo.with_file_name("repo-rook");
    fs::write(wt.join("shared"), "rook's\n").unwrap();
    git(&wt, &["add", "shared"]);
    git(&wt, &["commit", "-q", "-m", "mine"]);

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
    git(&side, &["add", "shared"]);
    git(&side, &["commit", "-q", "-m", "theirs"]);
    let tip = git(&side, &["rev-parse", "HEAD"]);
    rig.git(&["update-ref", "refs/heads/phase/P-1", &tip]);
    rig.git(&["worktree", "remove", "--force", side.to_str().unwrap()]);

    rig.stop_all();
    rig.until_seats(&["rook"], "rook stopped", |r| {
        r.events("run_stopped").len() == 1
    });
    let rebase = git_command(&wt).args(["rebase", "phase/P-1"]).run();
    assert!(!rebase.status.success(), "the rebase stops on the conflict");
    assert_eq!(
        git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "HEAD",
        "git leaves the head detached"
    );

    // Status reads the rebase from git; its words are `checkout_said`'s.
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

    // The place is read as the seat's own worktree, so `ris worktree`
    // makes no other; the words it refuses with are `taken_said`'s.
    let again = rig.ris(None, &["worktree", "rook"]);
    assert!(!again.status.success(), "no second worktree is made");
    let said = String::from_utf8_lossy(&again.stderr);
    assert!(said.contains("rook's worktree is already at"), "{said}");

    // Up starts it there, making no other, and the run is told of the
    // rebase.
    fs::remove_file(common::stop_file(&rig.repo, "rook")).unwrap();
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
    let unmerged = git(&wt, &["diff", "--name-only", "--diff-filter=U"]);
    assert_eq!(unmerged, "shared", "the rebase is left as it was");
}

/// A path at a seat's place that is no worktree of the repository is
/// refused and left as it was; and a seat that cannot be started does
/// not stop the others given with it.
#[test]
fn up_refuses_a_plain_directory_at_a_seats_place_and_starts_the_others() {
    let rig = Rig::new("up-plain-dir", TELLING_AGENT);
    let place = rig.repo.with_file_name("repo-rook");
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join("notes"), "someone's\n").unwrap();

    // The place is read as no worktree of the repository; the words are
    // `taken_said`'s.
    let out = rig.ok(None, &["up", "rook", "wren"]);
    assert!(
        out.contains("rook: failed to start: ")
            && out.contains("exists and is not a worktree of this repository"),
        "{out}"
    );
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

/// `seat` as `ris status --json` gives it. The words `ris status` says
/// of each field are `seat_lines`', tested beside it.
fn status_seat(rig: &Rig, seat: &str) -> Value {
    let v: Value = serde_json::from_str(&rig.ok(None, &["--json", "status"])).unwrap();
    v["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == seat)
        .unwrap_or_else(|| panic!("{seat} in {v}"))
        .clone()
}

/// `ris down --now` ends a running seat's agent at once, the run ending
/// itself: the agent does not run to its end, its run's stop is recorded,
/// its claim stays, and what it had not committed stays in its worktree.
/// What `ris down` says of each seat is `down_said`'s, tested beside it.
#[test]
fn down_now_ends_a_running_agent_and_keeps_its_claim_and_its_changes() {
    let rig = rook_running_with_an_item("down-now");
    let tree = rig.repo.with_file_name("repo-rook");
    fs::write(tree.join("wip.txt"), "not committed\n").unwrap();

    rig.ok(None, &["down", "--now", "rook"]);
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
    let rook = status_seat(&rig, "rook");
    assert_eq!(rook["claim"], "I-1", "{rook}");
    assert_eq!(rook["uncommitted"], 1, "{rook}");
    assert_eq!(rook["paused"], true, "{rook}");
    assert_eq!(rook["running"], false, "{rook}");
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
    let events = seal(&l.state, effects, at, |_| Salt([7; 16]));
    let store = ris_store_sqlite::SqliteStore::open(&repo.join(".osiris/store.sqlite")).unwrap();
    store.append(&events).unwrap();
}

/// `ris down --now` signals no process by a number it has read (D-285).
/// The test does what a seat could: it appends to the log a
/// `run_started` of rook and a `work_begun` of rook's `ris done I-1`,
/// each giving a process that leads a group of its own and is no part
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
    assert!(common::locked(&lock), "the run still holds its lock");

    // A work directory no command made, said to be rook's, whose worker
    // the log is made to give.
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
                at_reset: false,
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
        |r| !common::locked(&lock) && r.events("run_stopped").len() == 1,
    );
    assert!(
        !rig.repo.join(".osiris/gone-rook").exists(),
        "the agent was ended, not let run to its end"
    );
    assert_eq!(
        bystander.try_wait().unwrap(),
        None,
        "the process the log and the files gave runs on"
    );

    // The stop of the run was recorded while the work made by hand still
    // holds its lock. The supervisor looks for as long as it does, and
    // ends once it is let go.
    assert!(common::locked(&work.join("out")), "the work's lock is held");
    out.unlock().unwrap();
    rig.until("the supervisor to end", |r| {
        !common::locked(&r.repo.join(".osiris/runs/supervisor.lock"))
    });
    assert_eq!(
        bystander.try_wait().unwrap(),
        None,
        "the process the log and the files gave runs on"
    );
    drop(bystander.stdin.take());
    let ended = common::finish(bystander, "the bystander, its input closed");
    assert!(ended.status.success(), "it ended by itself: {ended:?}");
}

/// `ris down --at-commit` lets a seat finish its item, commit it and hand
/// it over: `ris done` says the merge waits for `ris up`, and the work it
/// starts records the item done and makes no merge, with words that say
/// the commit is kept and the merge waits for `ris up`. After `ris up`,
/// the seat's inbox gives `ris done` for the item, which hands it over
/// again, and it lands.
#[test]
fn down_at_commit_keeps_the_commit_and_the_merge_waits_for_up() {
    let rig = rook_running_with_an_item("down-at-commit");
    rig.ok(None, &["down", "--at-commit", "rook"]);
    let rook = status_seat(&rig, "rook");
    assert_eq!(rook["stop_at"], "commit", "{rook}");
    assert_eq!(rook["running"], true, "{rook}");

    let tree = rig.repo.with_file_name("repo-rook");
    fs::write(tree.join("work.txt"), "the work\n").unwrap();
    common::built::commit_item(&tree, "feat: the work", "I-1", "rook");

    // The work `ris done` starts records the item done and is refused
    // its merge; the words of both are `handed_said`'s and the refusal's
    // (`merge_may_start`), tested beside them.
    let handed = common::worked(&tree, "rook", &["done", "I-1"]);
    let err = String::from_utf8_lossy(&handed.stderr);
    assert!(!handed.status.success(), "{err}");
    assert!(err.contains("its merge waits for `ris up rook`"), "{err}");
    let shown = rig.ok(None, &["show", "I-1"]);
    assert!(
        shown.starts_with("I-1 done "),
        "the item is done and not merged: {shown}"
    );

    // The agent ends its session; `ris up` starts it again, and its inbox
    // gives the hand-over as next.
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's run to stop", |r| {
        r.events("run_stopped").len() == 1
    });
    fs::remove_file(common::stop_file(&rig.repo, "rook")).unwrap();
    let up = rig.ok(None, &["up", "rook"]);
    assert!(up.contains("rook: resumed"), "{up}");
    let inbox = rig.ok(Some("rook"), &["inbox"]);
    assert!(inbox.contains("then ris done I-1"), "{inbox}");
    let landed = common::lands(&tree, "rook", &["done", "I-1"]);
    assert!(landed.contains("I-1 merged at"), "{landed}");
}

/// `ris up --finish` starts a paused seat that holds an item to finish
/// it, and pauses it once its run stops; a seat that holds nothing is
/// not started. That a seat finishing takes nothing new is the core's
/// (`a_seat_brought_up_to_finish_takes_nothing_new_and_is_down_once_its_run_stops`),
/// and the words for each seat `finish_said`'s.
#[test]
fn up_finish_starts_a_seat_only_to_finish_what_it_holds() {
    let rig = rook_running_with_an_item("up-finish");
    rig.ok(None, &["down", "rook"]);
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's run to stop", |r| {
        r.events("run_stopped").len() == 1
    });
    fs::remove_file(common::stop_file(&rig.repo, "rook")).unwrap();

    rig.ok(None, &["up", "--finish", "rook", "heron"]);
    rig.until_seats(&["rook"], "rook's second run to start", |r| {
        r.events("run_started").len() == 2
    });
    let rook = status_seat(&rig, "rook");
    assert_eq!(rook["finishing"], true, "{rook}");
    assert_eq!(rook["paused"], false, "{rook}");
    assert!(
        rig.events("run_started")
            .iter()
            .all(|e| e["structure"]["seat"] != "heron"),
        "heron is not started"
    );

    // Its run stops: it is down again.
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
    rig.until_seats(&["rook"], "rook's second run to stop", |r| {
        r.events("run_stopped").len() == 2
    });
    let rook = status_seat(&rig, "rook");
    assert_eq!(rook["paused"], true, "{rook}");
    assert_eq!(rook["finishing"], false, "{rook}");
}

/// Every seat's run ends on the agent tool's usage limit; rook's first
/// changes a file git tracks in its worktree and writes a new one.
const LIMITED_AGENT: &str = "case \"$RIS_AGENT\" in\n\
    rook) echo changed > README; echo new > new.txt ;;\n\
    esac\n\
    echo '{\"type\":\"result\",\"is_error\":true,\"result\":\"You have hit your 5-hour limit - resets 3:20am (UTC)\"}'\n\
    exit 0\n";

/// The branches that hold a checkpoint, by name.
fn checkpoint_branches(rig: &Rig) -> String {
    git(
        &rig.repo,
        &[
            "branch",
            "--list",
            "--format=%(refname:short)",
            "checkpoint/*",
        ],
    )
}

/// A run that ends on a usage limit while its seat holds an item leaves
/// a branch named for the item, whose commit holds the changed and the
/// new files of the seat's worktree, which stay there uncommitted; a
/// seat that holds nothing leaves none. `ris status` says so, the brief
/// of the item gives the branch for the seat that claims it next, which
/// builds on it, and the branch is gone once the item has merged. What
/// the commit holds in each state of a worktree is `checkpoint::make`'s,
/// and the words `checkpoint::said`'s, tested beside them.
#[test]
fn a_run_that_ends_on_a_limit_holding_an_item_leaves_a_checkpoint_until_the_item_merges() {
    let rig = Rig::new("checkpoint", LIMITED_AGENT);
    rig.ok(None, &["item", "add", "the work"]);
    rig.ok(Some("rook"), &["claim", "I-1"]);
    rig.ok(None, &["up"]);
    rig.until_seats(&SEATS, "every seat's run to stop", |r| {
        r.events("run_stopped").len() == SEATS.len()
    });

    // One checkpoint, of rook's item: heron and wren held nothing.
    let made = rig.events("checkpoint_made");
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(made[0]["structure"]["seat"], "rook", "{made:?}");
    assert_eq!(rig.events("checkpoint_refused").len(), 0);
    assert_eq!(checkpoint_branches(&rig), "checkpoint/I-1");
    let held = |file: &str| git(&rig.repo, &["show", &format!("checkpoint/I-1:{file}")]);
    assert_eq!(held("README"), "changed");
    assert_eq!(held("new.txt"), "new");

    // The seat's worktree is as its run left it, and status gives the
    // checkpoint.
    let rook = status_seat(&rig, "rook");
    assert_eq!(rook["uncommitted"], 2, "{rook}");
    assert_eq!(rook["checkpoints"][0]["branch"], "checkpoint/I-1", "{rook}");
    assert_eq!(rook["checkpoints"][0]["seat"], "rook", "{rook}");
    assert_eq!(rook["checkpoints_refused"], serde_json::json!([]), "{rook}");
    let status = rig.ok(None, &["--json", "status"]);
    common::validate_output(&["status"], &status);
    let status = rig.ok(None, &["status"]);
    assert!(
        status.contains("checkpoint of I-1: branch checkpoint/I-1 ("),
        "{status}"
    );

    // Released, the item is claimed by heron, whose brief gives the
    // branch; heron takes its files and finishes the item.
    rig.ok(Some("rook"), &["release", "I-1"]);
    let brief = rig.ok(Some("heron"), &["claim", "I-1"]);
    assert!(
        brief.contains("\n  checkpoint: branch checkpoint/I-1 (") && brief.contains("rook"),
        "{brief}"
    );
    let tree = rig.repo.with_file_name("repo-heron");
    let took = common::ok(&tree, "heron", &["checkpoint", "take", "I-1"]);
    assert!(took.starts_with("I-1: took in checkpoint "), "{took}");
    common::built::commit_item(&tree, "feat: the work", "I-1", "heron");
    let landed = common::lands(&tree, "heron", &["done", "I-1"]);
    assert!(landed.contains("I-1 merged at"), "{landed}");
    assert_eq!(checkpoint_branches(&rig), "");
    let shown = rig.ok(None, &["show", "I-1"]);
    assert!(!shown.contains("checkpoint"), "{shown}");
}

/// With `[runner] pass_on_after` set, a run that ends on a usage limit
/// whose reset its tool gave no time for, holding an item, returns the
/// item to ready: the seat it was taken from holds nothing, its worktree
/// is back on the phase branch, and its inbox says so. The seat that
/// claims the item next is given the note and builds on the checkpoint,
/// and the item lands as its one commit. Which stops pass an item on is
/// `pass_on::due`'s, and the words of the note `passed_on_lines`',
/// tested beside them.
#[test]
fn a_limit_too_far_off_passes_the_item_on_to_a_seat_that_builds_on_its_checkpoint() {
    let rig = Rig::new("pass-on", LIMITED_AGENT);
    let config = rig.repo.join(".osiris/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        text.replace(
            "wait_for_work = false\n",
            "wait_for_work = false\npass_on_after = \"1h\"\n",
        ),
    )
    .unwrap();
    rig.ok(None, &["item", "add", "the work"]);
    rig.ok(Some("rook"), &["claim", "I-1"]);
    rig.ok(None, &["up"]);
    rig.until_seats(&SEATS, "every seat's run to stop", |r| {
        r.events("run_stopped").len() == SEATS.len()
    });

    let passed = rig.events("item_passed_on");
    assert_eq!(passed.len(), 1, "{passed:?}");
    assert_eq!(passed[0]["structure"]["seat"], "rook", "{passed:?}");
    let shown = rig.ok(None, &["show", "I-1"]);
    assert!(shown.starts_with("I-1 ready "), "{shown}");
    assert!(shown.contains("\n  passed on: from rook at "), "{shown}");

    // rook holds nothing, its handoff says its worktree was put back (or
    // git's words where it was not), and the worktree is on the phase
    // branch with nothing of the work in it.
    let inbox = rig.ok(Some("rook"), &["inbox"]);
    assert!(inbox.contains("holding nothing"), "{inbox}");
    assert!(
        inbox.contains("I-1 was returned to ready when your run stopped on its usage limit"),
        "{inbox}"
    );
    assert!(
        inbox.contains("Your worktree was put back on phase/P-1, holding nothing of it."),
        "{inbox}"
    );
    let rook_tree = rig.repo.with_file_name("repo-rook");
    assert_eq!(git(&rook_tree, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&rook_tree, &["rev-parse", "HEAD"]),
        git(&rig.repo, &["rev-parse", "phase/P-1"])
    );

    // heron claims it, is given the note, and builds on the checkpoint.
    let brief = rig.ok(Some("heron"), &["claim", "I-1"]);
    assert!(
        brief.contains("\n  passed on: from rook at ")
            && brief.contains("    files changed: README, new.txt\n")
            && brief.contains("`ris checkpoint take I-1`"),
        "{brief}"
    );
    let tree = rig.repo.with_file_name("repo-heron");
    common::ok(&tree, "heron", &["checkpoint", "take", "I-1"]);
    assert_eq!(rig.events("checkpoint_taken").len(), 1);
    assert_eq!(fs::read_to_string(tree.join("new.txt")).unwrap(), "new\n");
    common::built::commit_item(&tree, "feat: the work", "I-1", "heron");
    let landed = common::lands(&tree, "heron", &["done", "I-1"]);
    assert!(landed.contains("I-1 merged at"), "{landed}");
    let shown = rig.ok(None, &["show", "I-1"]);
    assert!(!shown.contains("passed on"), "{shown}");
}
