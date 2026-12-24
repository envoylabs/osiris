//! An interruption is an ordinary event, and ris comes back from one by
//! itself (`PLAN.md`, Principles). Any process that ris starts or is run
//! by can be cut at any moment: the agent tool, a check, a command of
//! ris, the process that started a run. After a cut four statements
//! hold:
//!
//! - nothing finished is lost ([`Statement::NothingLost`]);
//! - `ris status` tells the truth about the seat, with nothing done by
//!   the person first ([`Statement::StatusTrue`]);
//! - a seat started again reads what it has in hand and what comes next
//!   ([`Statement::SeatReadsHand`]);
//! - the command that was cut, run again, comes to the same end
//!   ([`Statement::RunAgain`]).
//!
//! Each test brings one seat, `rook`, up under the supervisor, takes its
//! item to one [`Point`] of its work, and there cuts everything at once:
//! the supervisor, the seat's run with its agent, and the worker of its
//! hand-over with the checks or the git it runs, each by its process
//! group and with SIGKILL, so that none of them records anything. A cut
//! is what closing a lid or losing the machine's power does to them.
//!
//! The checks and the rebase are held where the test wants them by
//! stand-ins that go on until the test writes a file, in a directory
//! outside the repository, so that no test waits a fixed time and
//! nothing the stand-ins write is a change to a tree.
//!
//! A statement that does not yet hold at a point is listed in
//! [`NOT_YET`] with the item that fixes it. The test fails on a listed
//! statement that holds as well as on an unlisted one that does not, so
//! the list only shrinks.

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;
use common::built::git;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::Value;

/// The one seat, and the item it works.
const SEAT: &str = "rook";
const ITEM: &str = "I-1";

/// The file the item's work writes, and what it writes there.
const WORK_FILE: &str = "work.txt";
const WORK: &str = "the work\n";

/// Where a seat's work can be cut, in the order the work passes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Point {
    /// The item claimed, its work written in the worktree and not
    /// committed.
    Claimed,
    /// The work committed, and not handed over.
    Committed,
    /// Handed over (`ris done`), in the middle of the item's checks.
    ItemChecks,
    /// The item's checks passed and the item done, its merge asked for
    /// and not yet made: it waits for the merge lock.
    BeforeMerge,
    /// In the middle of the rebase onto the phase branch that comes
    /// before a merge.
    Rebase,
    /// In the middle of the checks of the merge, after its rebase.
    MergeChecks,
    /// The seat's run ended with nothing left for it, and the supervisor
    /// waits to start it again once there is.
    Waiting,
}

/// What holds after a cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Statement {
    NothingLost,
    StatusTrue,
    SeatReadsHand,
    RunAgain,
}

/// The statements that do not yet hold at a point, each with the item
/// that fixes it. An entry comes off once its statement holds.
const NOT_YET: &[(Point, Statement, &str)] = &[
    // The rebase is left unfinished in the worktree, its HEAD the phase's
    // tip, and `ris done` again reads that HEAD and refuses it as a
    // commit with no `Item:` trailer.
    (Point::Rebase, Statement::RunAgain, "I-694"),
];

/// The stand-in agent prints who it is and goes on until the test tells
/// it to stop; then it ends as a run that found nothing to do ends, so
/// that the seat waits for work.
const AGENT: &str = concat!(
    "printf 'hello from %s\\n' \"$RIS_AGENT\"\n",
    common::until_stopped!(),
    "echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing ready\"}'\nexit 0\n"
);

/// The checks the project declares as it is built: the item's check
/// must be declared when the item is added. Each test writes the checks
/// file it runs with over it ([`checks_file`]).
const DECLARED: &str = "[checks.item]\ncommand = \"true\"\n\n[checks.merge]\ncommand = \"true\"\n";

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "cut",
    make: project,
};

/// A repository on `main` with one commit, a project in it with the
/// builder [`SEAT`] on the stand-in agent, and its phase open with one
/// item, [`ITEM`], whose check is `item`.
fn project(repo: &Path) {
    common::built::repository(repo, common::built::README, common::built::Init::Local);
    fs::write(repo.join(common::built::CHECKS_FILE), DECLARED).unwrap();
    common::built::configure(
        repo,
        &format!(
            "[runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\n\
             [agents.{SEAT}]\nrole = \"builder\"\n"
        ),
    );
    common::built::person(repo, &["phase", "open", "cut"]);
    common::built::person(repo, &["item", "add", "the work", "--check", "item"]);
}

/// A stand-in that records its run in `steer/<name>-ran` and goes on
/// until `steer/<name>-go` is there.
fn held(steer: &Path, name: &str) -> String {
    let s = steer.display();
    format!("echo $$ >> {s}/{name}-ran; while [ ! -f {s}/{name}-go ]; do sleep 0.05; done")
}

/// The checks file: the item's check and the check every merge runs,
/// each held ([`held`]).
fn checks_file(steer: &Path) -> String {
    format!(
        "[checks.item]\ncommand = {}\n\n[checks.merge]\ncommand = {}\n",
        common::built::toml_string(&held(steer, "item")),
        common::built::toml_string(&held(steer, "merge")),
    )
}

/// The hook git runs as a rebase checks out the commit it rebases onto,
/// once its state is written: held ([`held`]) while a rebase is under
/// way, and nothing at any other checkout.
fn rebase_hook(steer: &Path) -> String {
    format!(
        "if [ -d \"$(git rev-parse --git-path rebase-merge)\" ]; then {}; fi\n",
        held(steer, "rebase")
    )
}

/// A copy of [`PROJECT`], the stand-in agent first on the PATH its `ris`
/// runs with, its checks and its rebases held, and the directory they are
/// steered through.
struct Rig {
    base: PathBuf,
    repo: PathBuf,
    bin: PathBuf,
    steer: PathBuf,
}

impl Rig {
    fn new(point: Point) -> Self {
        // Canonical, as the stand-ins' commands name it.
        let base = common::fresh(&format!("cut-{point:?}"));
        let repo = PROJECT.copy_to(&base.join("repo"));
        let (bin, steer, hooks) = (base.join("bin"), base.join("steer"), base.join("hooks"));
        [&bin, &steer, &hooks]
            .iter()
            .for_each(|d| fs::create_dir_all(d).unwrap());
        common::stand_in(&bin.join(AGENT_PROGRAM), AGENT);
        common::stand_in(&hooks.join("post-checkout"), &rebase_hook(&steer));
        fs::write(repo.join(common::built::CHECKS_FILE), checks_file(&steer)).unwrap();
        git(
            &repo,
            &["config", "core.hooksPath", &hooks.display().to_string()],
        );
        Self {
            base,
            repo,
            bin,
            steer,
        }
    }

    /// The seat's worktree, where `ris up` puts it.
    fn tree(&self) -> PathBuf {
        self.repo.with_file_name(format!("repo-{SEAT}"))
    }

    /// `ris <args>` in `dir` as `agent`, with the stand-in agent first on
    /// PATH, so that a supervisor it starts runs the stand-in.
    fn ris_in(&self, dir: &Path, agent: &str, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        common::ris_command(dir, Some(agent))
            .args(args)
            .env("PATH", path)
            .run()
    }

    /// `ris <args>` as the person, which is to succeed: what it printed.
    fn ok(&self, args: &[&str]) -> String {
        common::printed(args, self.ris_in(&self.repo, "person", args))
    }

    /// `ris --json <args>` as `agent` in `dir`, which is to succeed: its
    /// data.
    fn data_in(&self, dir: &Path, agent: &str, args: &[&str]) -> Value {
        let args = [&["--json"], args].concat();
        let printed = common::printed(&args, self.ris_in(dir, agent, &args));
        serde_json::from_str::<Value>(&printed).unwrap()["data"].clone()
    }

    /// The events of the log named `name`, oldest first.
    fn events(&self, name: &str) -> Vec<Value> {
        self.ok(&["log"])
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == name)
            .map(|e| e["structure"].clone())
            .collect()
    }

    /// The item's state, the word `ris show` gives it.
    fn state(&self) -> String {
        self.ok(&["show", ITEM])
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    /// The seat as `ris status` gives it.
    fn seat_status(&self) -> (Value, Value) {
        let status = self.data_in(&self.repo, "person", &["status"]);
        let seat = status["seats"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["seat"] == SEAT)
            .cloned()
            .unwrap_or_default();
        (seat, status["supervisor"].clone())
    }

    /// The runs started in `steer/<name>-ran` so far.
    fn ran(&self, name: &str) -> usize {
        fs::read_to_string(self.steer.join(format!("{name}-ran")))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn until_ran(&self, name: &str) {
        common::until(&format!("the held {name} to run"), || self.ran(name) > 0);
    }

    /// Let what is held as `name` go on, now or when it comes to run.
    fn go(&self, name: &str) {
        let fresh = self.steer.join(format!(".{name}-go"));
        fs::write(&fresh, "").unwrap();
        fs::rename(fresh, self.steer.join(format!("{name}-go"))).unwrap();
    }

    /// Move the phase branch on by one empty commit, as another seat's
    /// merge would, so that the seat's merge rebases.
    fn advance_phase(&self) {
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
    }

    /// The seat's runs started and stopped, as the log records them.
    fn runs(&self) -> (usize, usize) {
        let of_seat = |name: &str| {
            self.events(name)
                .iter()
                .filter(|e| e["seat"] == SEAT)
                .count()
        };
        (of_seat("run_started"), of_seat("run_stopped"))
    }

    /// The lock file `name` under `.osiris/runs/`.
    fn run_lock(&self, name: &str) -> PathBuf {
        self.repo.join(".osiris/runs").join(name)
    }

    /// The `out` file of the work of the item's hand-over, which its
    /// worker holds locked for as long as it lives.
    fn work_out(&self) -> PathBuf {
        self.repo.join(format!(".osiris/work/{ITEM}.done/out"))
    }
}

/// A failing test leaves nothing running: what is held is let go, the
/// seat's agent stops, and `ris down` pauses the seat, so that the
/// supervisor, with nothing left to do, ends. A test that passed removes
/// its directory once nothing of it runs; one that failed leaves it to
/// be looked at, and does not wait in a panic.
impl Drop for Rig {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
    fn drop(&mut self) {
        ["item", "merge", "rebase"].iter().for_each(|name| {
            let _ = fs::write(self.steer.join(format!("{name}-go")), "");
        });
        let _ = fs::write(common::stop_file(&self.repo, SEAT), "");
        let _ = self.ris_in(&self.repo, "person", &["down"]);
        if std::thread::panicking() {
            return;
        }
        common::until("the supervisor, the seat and its work to end", || {
            [
                self.run_lock("supervisor.lock"),
                self.run_lock(&format!("{SEAT}.lock")),
                self.work_out(),
            ]
            .iter()
            .all(|lock| !common::locked(lock))
        });
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Bring the seat up and its item to `point`. The merge lock, where the
/// point holds the merge waiting for it, is given back, to be let go
/// before the merge is asked for again.
fn bring_to(rig: &Rig, point: Point) -> Option<ris::merge_lock::Held> {
    rig.ok(&["up"]);
    // The lock names the run's process before it starts the agent: wait
    // for the agent's first line, so that the cut finds an agent running.
    common::until("the seat's agent to start", || {
        rig.ok(&["logs", SEAT])
            .contains(&format!("hello from {SEAT}"))
    });
    if point == Point::Waiting {
        let stop = common::stop_file(&rig.repo, SEAT);
        fs::write(&stop, "").unwrap();
        common::until("the seat to wait for work", || {
            rig.seat_status().0["stopped"]["reason"] == "waiting"
        });
        // So that the seat's next run goes on until it is told to stop.
        fs::remove_file(&stop).unwrap();
        return None;
    }
    let tree = rig.tree();
    common::ok(&tree, SEAT, &["claim", ITEM]);
    fs::write(tree.join(WORK_FILE), WORK).unwrap();
    if point == Point::Claimed {
        return None;
    }
    common::built::commit_item(&tree, "feat: the work", ITEM, SEAT);
    if point == Point::Committed {
        return None;
    }
    if point != Point::ItemChecks {
        rig.go("item");
    }
    if point == Point::Rebase {
        rig.advance_phase();
    } else {
        rig.go("rebase");
    }
    if point != Point::MergeChecks {
        rig.go("merge");
    }
    let held = (point == Point::BeforeMerge).then(|| {
        let holder = ris::merge_lock::Holder {
            of: "I-9".into(),
            seat: "wren".into(),
        };
        ris::merge_lock::take(&rig.repo, &holder, |line| {
            panic!("the lock is free before the merge: {line}")
        })
        .unwrap()
    });
    let said = common::ok(&tree, SEAT, &["done", ITEM]);
    assert!(said.contains(&format!("{ITEM} handed over")), "{said}");
    match point {
        Point::ItemChecks => rig.until_ran("item"),
        Point::Rebase => rig.until_ran("rebase"),
        Point::MergeChecks => rig.until_ran("merge"),
        _ => {
            let err = rig.repo.join(format!(".osiris/work/{ITEM}.done/err"));
            common::until("the merge to wait for the lock", || {
                fs::read_to_string(&err).is_ok_and(|e| e.contains("waiting for the merge lock"))
            });
        }
    }
    held
}

/// Kill the process group `pid` leads, where the lock file `lock` shows
/// that `pid`'s process still holds it, and wait until the lock is free.
fn cut_group(lock: &Path, pid: Option<i32>) {
    if !common::locked(lock) {
        return;
    }
    let pid = pid.unwrap_or_else(|| panic!("{} is held and names no process", lock.display()));
    let group = rustix::process::Pid::from_raw(pid).expect("a process id");
    rustix::process::kill_process_group(group, rustix::process::Signal::KILL)
        .unwrap_or_else(|e| panic!("killing the group of {}: {e}", lock.display()));
    common::until(&format!("{} to be free", lock.display()), || {
        !common::locked(lock)
    });
}

/// Cut everything at once, the supervisor first, so that nothing records
/// the end of the rest: the supervisor, the seat's run with its agent,
/// and the worker of the item's hand-over with what it runs. Each leads
/// a process group of its own.
fn cut(rig: &Rig) {
    let named = |lock: &Path| {
        fs::read_to_string(lock)
            .ok()
            .and_then(|s| s.trim().parse().ok())
    };
    let worker = rig
        .events("work_begun")
        .last()
        .and_then(|e| e["process"]["group"].as_i64())
        .and_then(|g| i32::try_from(g).ok());
    [
        rig.run_lock("supervisor.lock"),
        rig.run_lock(&format!("{SEAT}.lock")),
    ]
    .iter()
    .for_each(|lock| cut_group(lock, named(lock)));
    cut_group(&rig.work_out(), worker);
}

/// Nothing finished is lost: the work stays where the seat left it, in
/// its worktree or on its branch, and the item stays the seat's, in the
/// state its checks brought it to.
fn nothing_lost(rig: &Rig, point: Point) -> Result<(), String> {
    let (started, stopped) = rig.runs();
    if point == Point::Waiting {
        return (started == 1 && stopped == 1)
            .then_some(())
            .ok_or(format!("runs started {started}, stopped {stopped}"));
    }
    let work = if point == Point::Claimed {
        fs::read_to_string(rig.tree().join(WORK_FILE)).unwrap_or_default()
    } else {
        common::built::git_command(&rig.tree())
            .args(["show", &format!("refs/heads/{SEAT}:{WORK_FILE}")])
            .run()
            .stdout
            .iter()
            .map(|&b| char::from(b))
            .collect()
    };
    let state = match point {
        Point::Claimed | Point::Committed | Point::ItemChecks => "claimed",
        _ => "done",
    };
    let found = rig.state();
    (work == WORK && found == state)
        .then_some(())
        .ok_or(format!(
            "the work reads {work:?}; the item is {found}, not {state}"
        ))
}

/// `ris status`, with nothing done first, says that the seat does not
/// run and has no work going, and that no supervisor runs to start it
/// again though one is due; where a rebase was cut, that it is
/// unfinished.
fn status_true(rig: &Rig, point: Point) -> Result<(), String> {
    let (seat, supervisor) = rig.seat_status();
    let no_work = seat["work"].as_array().is_none_or(Vec::is_empty);
    let rebase_shown = point != Point::Rebase || !seat["rebase"].is_null();
    (seat["running"] == false
        && no_work
        && rebase_shown
        && supervisor["alive"] == false
        && supervisor["due"] == true)
        .then_some(())
        .ok_or(format!("the seat: {seat}\nthe supervisor: {supervisor}"))
}

/// Brought up again, the seat is started again, the stop of its cut run
/// recorded; it starts holding what it held, and its inbox names the
/// item and the command that carries it on.
fn seat_reads_hand(rig: &Rig, point: Point) -> Result<(), String> {
    rig.ok(&["up"]);
    let again = common::found_within(
        common::DEADLINE,
        std::iter::repeat_with(|| (rig.runs() == (2, 1)).then_some(())),
    );
    let started = rig.events("run_started");
    let holding = started
        .last()
        .map(|e| e["holding"].clone())
        .unwrap_or_default();
    let inbox = rig.data_in(&rig.tree(), SEAT, &["inbox"]);
    let next = &inbox["next"];
    let done_again = format!("ris done {ITEM}");
    // A run started holding nothing records no `holding`.
    let read = if point == Point::Waiting {
        holding.as_array().is_none_or(Vec::is_empty) && next == &serde_json::json!([])
    } else {
        holding == serde_json::json!([ITEM])
            && next[0]["item"] == ITEM
            && next[0]["next"]
                .as_str()
                .is_some_and(|n| n.contains(&done_again))
    };
    (again.is_some() && read).then_some(()).ok_or(format!(
        "runs (started, stopped) {:?}; started holding {holding}; inbox next {next}",
        rig.runs()
    ))
}

/// The command that was cut, run again, comes to the same end: the item
/// merged, its work on the phase branch. Where the seat waited for work,
/// what was cut was the supervisor that waited, which `ris up` starts
/// again, and the end is the seat started again by it.
fn run_again(rig: &Rig, point: Point) -> Result<(), String> {
    if point == Point::Waiting {
        let (_, supervisor) = rig.seat_status();
        return (supervisor["alive"] == true && rig.runs().0 == 2)
            .then_some(())
            .ok_or(format!("the supervisor: {supervisor}"));
    }
    ["item", "merge", "rebase"]
        .iter()
        .for_each(|name| rig.go(name));
    let tree = rig.tree();
    if point == Point::Claimed {
        common::built::commit_item(&tree, "feat: the work", ITEM, SEAT);
    }
    let out = common::worked(&tree, SEAT, &["done", ITEM]);
    let landed = common::built::git_command(&rig.repo)
        .args(["show", &format!("phase/P-1:{WORK_FILE}")])
        .run();
    let state = rig.state();
    (state == "merged" && landed.stdout == WORK.as_bytes())
        .then_some(())
        .ok_or(format!(
            "the item is {state}; ris done printed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
}

/// Cut the seat's work at `point` and hold each statement there, against
/// [`NOT_YET`].
fn cut_at(point: Point) {
    let rig = Rig::new(point);
    let held = bring_to(&rig, point);
    cut(&rig);
    let lost = nothing_lost(&rig, point);
    let status = status_true(&rig, point);
    let hand = seat_reads_hand(&rig, point);
    drop(held);
    let again = run_again(&rig, point);
    let wrong: Vec<String> = [
        (Statement::NothingLost, lost),
        (Statement::StatusTrue, status),
        (Statement::SeatReadsHand, hand),
        (Statement::RunAgain, again),
    ]
    .into_iter()
    .filter_map(|(statement, found)| {
        let listed = NOT_YET
            .iter()
            .find(|(p, s, _)| *p == point && *s == statement);
        match (found, listed) {
            (Ok(()), None) | (Err(_), Some(_)) => None,
            (Err(why), None) => Some(format!(
                "{statement:?} does not hold after a cut at {point:?}: {why}"
            )),
            (Ok(()), Some((_, _, item))) => Some(format!(
                "{statement:?} holds after a cut at {point:?}: take its entry for {item} off NOT_YET"
            )),
        }
    })
    .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

#[test]
fn a_cut_after_the_claim_with_the_work_not_committed() {
    cut_at(Point::Claimed);
}

#[test]
fn a_cut_after_the_commit_before_the_hand_over() {
    cut_at(Point::Committed);
}

#[test]
fn a_cut_in_the_middle_of_the_items_checks() {
    cut_at(Point::ItemChecks);
}

#[test]
fn a_cut_after_the_items_checks_before_its_merge() {
    cut_at(Point::BeforeMerge);
}

#[test]
fn a_cut_in_the_middle_of_the_rebase_before_a_merge() {
    cut_at(Point::Rebase);
}

#[test]
fn a_cut_in_the_middle_of_the_checks_of_a_merge() {
    cut_at(Point::MergeChecks);
}

#[test]
fn a_cut_while_the_seat_waits_for_work() {
    cut_at(Point::Waiting);
}
