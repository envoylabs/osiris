//! The work of a hand-over (`ris done`: the item's checks, then its
//! merge) and of `ris merge` runs in a process of ris's own, apart from
//! the command (D-229), which returns at once (D-247, D-242): the
//! outcome is recorded in the log when the work ends; the command run
//! again while the work runs starts no second; a failure is first in the
//! seat's inbox; plain `ris down` lets the work run to its end, and `ris
//! down --now` has it end itself; and `ris status` shows the
//! seat's work and where it stands.
//!
//! The checks are a stand-in that records each run and then goes on
//! until the test writes a file saying whether it passes, so no test
//! waits a fixed time.

use crate::common;
use common::built::git;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// A project at width one with one builder seat, `heron`, an item `I-1`
/// whose one check is the stand-in, and the directory the stand-in is
/// steered through, which is outside the repository so that nothing it
/// writes is a change to the tree.
struct Project {
    base: PathBuf,
    dir: PathBuf,
    steer: PathBuf,
}

/// The checks a project here declares as it is built: the item's check
/// must be declared when the item is added. Each test writes the checks
/// file it runs with over it.
const DECLARED: &str = "[checks.ok]\ncommand = \"true\"\n\n[checks.slow]\ncommand = \"true\"\n\n\
                        [checks.dies]\ncommand = \"true\"\n";

/// A repository on `main` with a project in it at width one, the lead
/// `heron`, and the phase open with one item, `I-1`, whose one check is
/// `check`; the main checkout is on the phase branch.
fn build(dir: &Path, check: &str) {
    common::built::repository(dir, common::built::README, common::built::Init::Local);
    fs::write(dir.join(".osiris/checks.toml"), DECLARED).unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n",
    )
    .unwrap();
    common::built::person(dir, &["phase", "open", "work apart"]);
    git(dir, &["switch", "-q", "phase/P-1"]);
    common::built::person(dir, &["item", "add", "first", "--check", check]);
}

/// The project whose item's check is the stand-in, `slow`.
const SLOW: common::Build = common::Build {
    name: "work-apart-slow",
    make: |dir| build(dir, "slow"),
};

/// The project whose item's check is `ok`, which passes at once.
const OK: common::Build = common::Build {
    name: "work-apart-ok",
    make: |dir| build(dir, "ok"),
};

/// The project whose item's check is `dies`, which kills its worker.
const DIES: common::Build = common::Build {
    name: "work-apart-dies",
    make: |dir| build(dir, "dies"),
};

impl Project {
    /// A copy of the project whose item's check is `item_check`, `slow`,
    /// `ok` or `dies`, with I-1 claimed by heron.
    fn new(name: &str, item_check: &str) -> Self {
        let built = match item_check {
            "slow" => &SLOW,
            "ok" => &OK,
            "dies" => &DIES,
            other => panic!("no project here has an item whose check is {other}"),
        };
        // Canonical, as the stand-in's command and the project name it.
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ris-work-apart-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (dir, steer) = (built.copy_to(&base.join("repo")), base.join("steer"));
        fs::create_dir_all(&steer).unwrap();
        // The stand-in records its run and its process, then goes on
        // until `go` is there, and passes when it says `pass`.
        let s = steer.display();
        let stand_in = format!(
            "echo $$ >> {s}/runs; while [ ! -f {s}/go ]; do sleep 0.05; done; \
             test \"$(cat {s}/go)\" = pass"
        );
        // A worker that dies on its own, neither stopped by `ris down` nor
        // killed from outside: the check, run by the worker, puts a line
        // in the worker's error output and kills the worker, so that it
        // leaves no exit code. Every declared check is one `ris merge`
        // runs, so it is declared only where the item's check is it.
        let dies = format!(
            "echo 'worker fault: the stand-in ended its worker' >> {}/.osiris/work/I-1.done/err; \
             kill -9 $PPID",
            dir.display()
        );
        let dies = match item_check {
            "dies" => format!("\n[checks.dies]\ncommand = {}\n", toml_string(&dies)),
            _ => String::new(),
        };
        fs::write(
            dir.join(".osiris/checks.toml"),
            format!(
                "[checks.ok]\ncommand = \"true\"\n\n[checks.slow]\ncommand = {}\n{dies}",
                toml_string(&stand_in),
            ),
        )
        .unwrap();
        ok(&dir, "heron", &["claim", "I-1"]);
        Self { base, dir, steer }
    }

    /// Whether the worker of any work in the project still runs: whether
    /// any work's `out` lock is held.
    fn workers_run(&self) -> bool {
        fs::read_dir(self.dir.join(".osiris/work"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|work| locked_exclusively(&work.path().join("out")))
    }

    /// The stand-in's runs so far, by the process each ran in.
    fn runs(&self) -> Vec<String> {
        fs::read_to_string(self.steer.join("runs"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn until_runs(&self, n: usize) {
        common::until(&format!("{n} run(s) of the stand-in check"), || {
            self.runs().len() >= n
        });
    }

    /// Let the stand-in end, passing or not.
    fn go(&self, pass: bool) {
        let fresh = self.steer.join(".go");
        fs::write(&fresh, if pass { "pass" } else { "fail" }).unwrap();
        fs::rename(fresh, self.steer.join("go")).unwrap();
    }

    fn work(&self, name: &str) -> PathBuf {
        self.dir.join(".osiris/work").join(name)
    }

    /// The item's state, the word `ris show` gives it.
    fn state(&self) -> String {
        let shown = ok(&self.dir, "person", &["show", "I-1"]);
        shown
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }
}

impl Drop for Project {
    /// A stand-in still waiting when a test fails would wait for ever, so
    /// it is let go first. The project is removed once no worker runs,
    /// so nothing is taken from under one; a test that failed leaves it
    /// to be looked at, and does not wait in a panic.
    // Mutable by interface: `std::ops::Drop` hands `drop` a mutable
    // reference to the value.
    fn drop(&mut self) {
        let _ = fs::write(self.steer.join("go"), "fail");
        if std::thread::panicking() {
            return;
        }
        common::until("every worker to end", || !self.workers_run());
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether some process holds the lock on `path`, as a shared probe
/// finds it.
fn locked_exclusively(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
}

/// A commit of `file`, written afresh, for I-1, with heron's trailers.
fn commit(p: &Project, file: &str) {
    fs::write(p.dir.join(file), format!("{file}\n")).unwrap();
    git(&p.dir, &["add", "-A"]);
    git(
        &p.dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {file}"),
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
}

/// Wait until the work in `work` has ended.
fn until_ended(work: &Path) {
    common::until(&format!("the work in {} to end", work.display()), || {
        !locked_exclusively(&work.join("out"))
    });
}

/// I-1 done and not merged: handed over at two commits, its check passes
/// and its merge is refused for the second; the two are then made one.
fn done_not_merged(p: &Project) {
    commit(p, "a.txt");
    commit(p, "b.txt");
    let out = common::worked(&p.dir, "heron", &["done", "I-1"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("2 commits"), "{err}");
    git(&p.dir, &["reset", "-q", "--soft", "HEAD~2"]);
    git(
        &p.dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a and b",
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
    assert_eq!(p.state(), "done");
}

/// `ris done` hands the item over and returns while its check still
/// runs; the check's outcome is recorded once it ends, and the merge
/// that follows does not run the item's check again on the tree it
/// passed on. `ris done` again while the work runs starts no second
/// copy, and `ris status` shows the work and where it stands. What `ris
/// done` says either time, and its refusal of a head that carries no
/// item, are function tests (`cmd::work`, `checks`).
#[test]
fn done_hands_over_and_returns_before_its_check_has_ended() {
    let p = Project::new("handed", "slow");
    commit(&p, "a.txt");
    ok(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    let work = p.work("I-1.done");
    assert!(
        locked_exclusively(&work.join("out")),
        "its check still runs"
    );
    assert_eq!(p.state(), "claimed", "no outcome before the check ends");
    let status = ok(&p.dir, "person", &["--json", "status"]);
    let seats: serde_json::Value = serde_json::from_str(&status).unwrap();
    let running = &seats["data"]["seats"][0]["work"][0];
    assert_eq!(running["item"], "I-1", "{status}");
    assert_eq!(running["command"], "done", "{status}");
    assert_eq!(running["stage"], "checks", "{status}");

    let again = ris(&p.dir, "heron", &["--json", "done", "I-1"]);
    let again: serde_json::Value = serde_json::from_slice(&again.stdout).unwrap();
    assert_eq!(again["data"]["started"], false, "{again}");
    p.go(true);
    until_ended(&work);
    assert_eq!(p.state(), "merged");
    assert_eq!(p.runs().len(), 1, "the check ran once: {:?}", p.runs());
    let printed = fs::read_to_string(work.join("out")).unwrap();
    assert!(
        printed.contains("I-1: check slow passed on this tree at its hand-over; not run again"),
        "{printed}"
    );
}

/// A failed check is recorded when its work ends, and is the first thing
/// in the seat's inbox; the item stays claimed. Fixed and handed over
/// again, the check runs once more, and the item lands.
#[test]
fn a_failed_check_is_first_in_the_inbox_and_a_fix_hands_over_again() {
    let p = Project::new("failed", "slow");
    commit(&p, "a.txt");
    ok(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    p.go(false);
    let work = p.work("I-1.done");
    until_ended(&work);
    assert_eq!(p.state(), "claimed");
    let inbox = ok(&p.dir, "heron", &["inbox"]);
    assert!(
        inbox.starts_with("I-1: its hand-over did not land"),
        "{inbox}"
    );
    assert!(inbox.contains("check slow FAILED"), "{inbox}");

    // The fix changes the one commit, and is handed over again.
    git(&p.dir, &["commit", "-q", "--amend", "--no-edit"]);
    p.go(true);
    ok(&p.dir, "heron", &["done", "I-1"]);
    until_ended(&work);
    assert_eq!(p.state(), "merged");
    assert_eq!(p.runs().len(), 2, "one run for each hand-over");
}

/// `ris merge` of a done item returns while its merge's checks still
/// run; the merge lands when they end, and run again once it has, it
/// starts nothing. What `ris merge` says each time is `cmd::work`'s
/// function test.
#[test]
fn merge_returns_before_the_merge_has_landed_and_run_again_starts_nothing() {
    let p = Project::new("merge", "ok");
    done_not_merged(&p);
    ok(&p.dir, "person", &["merge", "I-1"]);
    p.until_runs(1);
    assert_eq!(p.state(), "done", "it has not landed yet");
    p.go(true);
    until_ended(&p.work("I-1.merge"));
    assert_eq!(p.state(), "merged");
    let again = ris(&p.dir, "person", &["--json", "merge", "I-1"]);
    let again: serde_json::Value = serde_json::from_slice(&again.stdout).unwrap();
    assert!(
        again["data"]["commit"].is_string(),
        "the merge recorded: {again}"
    );
    assert_eq!(p.runs().len(), 1, "the merge landed once and ran no more");
}

/// Whether the process `pid` still runs.
fn alive(pid: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("kill -0 {pid} 2>/dev/null")])
        .run()
        .status
        .success()
}

/// Plain `ris down` lets a merge that is running land (D-240): the seat
/// is paused, and its merge's checks go on to their end.
#[test]
fn a_plain_down_leaves_a_running_merge_to_land() {
    let p = Project::new("down-plain", "ok");
    done_not_merged(&p);
    ok(&p.dir, "heron", &["merge", "I-1"]);
    p.until_runs(1);
    let check = p.runs()[0].clone();
    let said = ok(&p.dir, "person", &["down", "heron"]);
    assert!(
        said.contains(
            "heron: paused; its merge of I-1 is running and lands, then it stops at its next claim"
        ),
        "{said}"
    );
    assert!(alive(&check), "the merge's check runs on");
    assert!(locked_exclusively(&p.work("I-1.merge").join("out")));
    p.go(true);
    until_ended(&p.work("I-1.merge"));
    assert_eq!(p.state(), "merged");
}

/// `ris down --now` ends a merge that is running, which ends itself with
/// its checks: the item stays done and not merged, and the seat's inbox
/// says its hand-over did not land.
#[test]
fn down_now_ends_a_running_merge_and_the_item_stays_done() {
    let p = Project::new("down-now", "ok");
    done_not_merged(&p);
    ok(&p.dir, "heron", &["merge", "I-1"]);
    p.until_runs(1);
    let check = p.runs()[0].clone();
    let work = p.work("I-1.merge");
    let said = ok(&p.dir, "person", &["down", "--now", "heron"]);
    assert!(
        said.contains("heron: paused now; ris ends `ris merge I-1`; I-1 stays done and not merged"),
        "{said}"
    );
    common::until("the merge to end", || {
        !locked_exclusively(&work.join("out"))
    });
    common::until("the merge's check to end", || !alive(&check));
    assert_eq!(p.state(), "done");
    let inbox = ok(&p.dir, "heron", &["inbox"]);
    assert!(
        inbox.starts_with("I-1: its hand-over did not land"),
        "{inbox}"
    );
    common::until("the supervisor to end", || {
        !locked_exclusively(&p.dir.join(".osiris/runs/supervisor.lock"))
    });
}

/// `ris down --now` ends the checks of a hand-over that are running; the
/// item stays claimed.
#[test]
fn down_now_stops_a_seats_work_with_its_checks() {
    let p = Project::new("down", "slow");
    commit(&p, "a.txt");
    ok(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    let check = p.runs()[0].clone();
    let work = p.work("I-1.done");
    let said = ok(&p.dir, "person", &["down", "--now", "heron"]);
    assert!(
        said.contains("heron: paused now; ris ends `ris done I-1`; I-1 stays claimed"),
        "{said}"
    );
    common::until("the work to end", || !locked_exclusively(&work.join("out")));
    // The check's own process is stopped with it.
    common::until("the stand-in check to end", || !alive(&check));
    assert_eq!(p.state(), "claimed");
    common::until("the supervisor to end", || {
        !locked_exclusively(&p.dir.join(".osiris/runs/supervisor.lock"))
    });
}

/// A worker that dies on its own leaves a failure that the seat's inbox
/// shows first, naming no cause it does not know. Since the log records
/// no failure of the item, what the worker printed, which stands in a
/// file any seat may write, is not shown.
#[test]
fn a_worker_that_dies_on_its_own_shows_its_failure_and_names_no_cause() {
    let p = Project::new("dies", "dies");
    commit(&p, "a.txt");
    ok(&p.dir, "heron", &["done", "I-1"]);
    until_ended(&p.work("I-1.done"));
    assert_eq!(p.state(), "claimed");
    let inbox = ok(&p.dir, "heron", &["inbox"]);
    assert!(
        inbox.starts_with("I-1: its hand-over did not land"),
        "{inbox}"
    );
    assert!(
        inbox.contains("ris recorded no failure of it since the hand-over"),
        "{inbox}"
    );
    assert!(
        !inbox.contains("worker fault: the stand-in ended its worker"),
        "what the worker printed, unrecorded, is not shown: {inbox}"
    );
    assert!(
        !inbox.contains("ris down"),
        "no cause it does not know: {inbox}"
    );
}
