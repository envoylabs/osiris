//! The checks of `ris done` and the checks and merge of `ris merge` run
//! in a process of ris's own, apart from the command (D-229): a command
//! cut off while they run leaves them running to their end, with their
//! outcome in the log; the same command run again joins the work rather
//! than starting it again, and ends as it ends; plain `ris down` lets it
//! run to its end, and `ris down --now` has the supervisor stop it; and
//! `ris status` shows the seat waiting on it.
//!
//! The checks are a stand-in that records each run and then goes on
//! until the test writes a file saying whether it passes, so no test
//! waits a fixed time.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
}

fn command(dir: &Path, agent: &str, args: &[&str]) -> Command {
    // `Command` is built through `&mut self`: std offers no other way.
    let mut cmd = common::ris_command(dir, Some(agent));
    cmd.args(args);
    cmd
}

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

/// Start `ris` with `args` in a process group of its own, as an agent
/// tool runs a command, without waiting for it.
fn spawn(dir: &Path, agent: &str, args: &[&str]) -> Child {
    command(dir, agent, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap()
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

impl Project {
    fn new(name: &str, item_check: &str) -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Canonical, as the stand-in's command and the project name it.
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ris-work-apart-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (dir, steer) = (base.join("repo"), base.join("steer"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&steer).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        fs::write(dir.join("README"), "base\n").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "base"]);
        ok(&dir, "person", &["init", "--local"]);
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
        fs::write(
            dir.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n",
        )
        .unwrap();
        ok(&dir, "person", &["phase", "open", "work apart"]);
        git(&dir, &["switch", "-q", "phase/P-1"]);
        ok(
            &dir,
            "person",
            &["item", "add", "first", "--check", item_check],
        );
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

/// Whether a command waits for the work in `dir`.
fn waited(dir: &Path) -> bool {
    let Ok(file) = fs::File::open(dir.join("waiting")) else {
        return false;
    };
    matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
}

#[test]
fn a_done_cut_off_runs_on_and_the_command_run_again_joins_it() {
    let p = Project::new("done", "slow");
    let mut first = spawn(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    // The agent tool ends the command, and everything in its group.
    common::stop(&mut first);
    let work = p.work("I-1.done");
    assert!(
        locked_exclusively(&work.join("out")),
        "the work runs on without its command"
    );
    common::until("no command to wait for the work", || !waited(&work));
    let status = ok(&p.dir, "person", &["--json", "status"]);
    let seats: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(
        seats["data"]["seats"][0]["work"],
        serde_json::json!([{"item": "I-1", "command": "done", "waited": false, "merge_lock": null, "merge_line": null}]),
        "{status}"
    );

    // Run again, the command joins the work: it waits on it, and the
    // stand-in has run once.
    let again = spawn(&p.dir, "heron", &["done", "I-1"]);
    common::until("the command run again to wait for the work", || {
        waited(&work)
    });
    p.go(true);
    let out = common::finish(again, "ris done I-1, run again");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("I-1: check slow passed"), "{text}");
    assert!(
        text.contains("I-1 done with 1 piece(s) of evidence"),
        "{text}"
    );
    assert_eq!(p.runs().len(), 1, "one run of the check, joined");
    assert_eq!(p.state(), "done");
}

#[test]
fn a_failed_check_ends_a_joined_command_as_it_ends_the_first() {
    let p = Project::new("failed", "slow");
    let mut first = spawn(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    let work = p.work("I-1.done");
    // The first command is cut off, so that the one waiting next is
    // known to be the second, which has then joined the work.
    common::stop(&mut first);
    common::until("no command to wait for the work", || !waited(&work));
    let second = spawn(&p.dir, "heron", &["done", "I-1"]);
    common::until("the second command to wait", || waited(&work));
    p.go(false);
    let second = common::finish(second, "ris done I-1, joined");
    let err = String::from_utf8_lossy(&second.stderr);
    assert_eq!(
        second.status.code(),
        Some(3),
        "a failed check exits 3: {err}"
    );
    assert!(err.contains("slow"), "the failed check is named: {err}");
    assert_eq!(p.runs().len(), 1, "no second run of the check");
    assert_eq!(p.state(), "claimed");
}

#[test]
fn a_merge_cut_off_lands_and_run_again_says_where() {
    let p = Project::new("merge", "ok");
    ok(&p.dir, "heron", &["done", "I-1"]);
    fs::write(p.dir.join("a.txt"), "a\n").unwrap();
    git(&p.dir, &["add", "-A"]);
    git(
        &p.dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a",
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
    let mut merge = spawn(&p.dir, "person", &["merge", "I-1"]);
    p.until_runs(1);
    common::stop(&mut merge);
    p.go(true);
    common::until("the merge cut off to land", || p.state() == "merged");
    let again = ok(&p.dir, "person", &["merge", "I-1"]);
    assert!(again.starts_with("I-1 merged at "), "{again}");
    assert_eq!(p.runs().len(), 1, "the merge landed once and ran no more");
}

/// I-1 done by heron and committed with its trailers.
fn done_and_committed(p: &Project) {
    ok(&p.dir, "heron", &["done", "I-1"]);
    fs::write(p.dir.join("a.txt"), "a\n").unwrap();
    git(&p.dir, &["add", "-A"]);
    git(
        &p.dir,
        &[
            "commit",
            "-q",
            "-m",
            "feat: a",
            "-m",
            "Item: I-1\nAgent: heron",
        ],
    );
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
    done_and_committed(&p);
    let merge = spawn(&p.dir, "heron", &["merge", "I-1"]);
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
    let out = common::finish(merge, "ris merge I-1");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(p.state(), "merged");
}

/// `ris down --now` has the supervisor end a merge that is running, with
/// its checks: the item stays done and not merged.
#[test]
fn down_now_ends_a_running_merge_and_the_item_stays_done() {
    let p = Project::new("down-now", "ok");
    done_and_committed(&p);
    let merge = spawn(&p.dir, "heron", &["merge", "I-1"]);
    p.until_runs(1);
    let check = p.runs()[0].clone();
    let work = p.work("I-1.merge");
    let said = ok(&p.dir, "person", &["down", "--now", "heron"]);
    assert!(
        said.contains(
            "heron: paused now; the supervisor ends `ris merge I-1`; I-1 stays done and not merged"
        ),
        "{said}"
    );
    common::until("the merge to end", || {
        !locked_exclusively(&work.join("out"))
    });
    common::until("the merge's check to end", || !alive(&check));
    let out = common::finish(merge, "ris merge I-1");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("ended without an outcome"), "{err}");
    assert_eq!(p.state(), "done");
    common::until("the supervisor to end", || {
        !locked_exclusively(&p.dir.join(".osiris/runs/supervisor.lock"))
    });
}

/// `ris down --now` ends the checks of a `ris done` that is running; the
/// item stays claimed.
#[test]
fn down_now_stops_a_seats_work_with_its_checks() {
    let p = Project::new("down", "slow");
    let done = spawn(&p.dir, "heron", &["done", "I-1"]);
    p.until_runs(1);
    let check = p.runs()[0].clone();
    let work = p.work("I-1.done");
    let said = ok(&p.dir, "person", &["down", "--now", "heron"]);
    assert!(
        said.contains("heron: paused now; the supervisor ends `ris done I-1`; I-1 stays claimed"),
        "{said}"
    );
    common::until("the work to end", || !locked_exclusively(&work.join("out")));
    // The check's own process is stopped with it.
    common::until("the stand-in check to end", || !alive(&check));
    let out = common::finish(done, "ris done I-1");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("ended without an outcome"), "{err}");
    assert_eq!(p.state(), "claimed");
    common::until("the supervisor to end", || {
        !locked_exclusively(&p.dir.join(".osiris/runs/supervisor.lock"))
    });
}

#[test]
fn a_worker_that_dies_on_its_own_shows_what_it_printed_and_names_no_cause() {
    let p = Project::new("dies", "dies");
    let out = ris(&p.dir, "heron", &["done", "I-1"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("worker fault: the stand-in ended its worker"),
        "what the worker printed is shown: {err}"
    );
    assert!(err.contains("ended without an outcome"), "{err}");
    assert!(
        !err.contains("ris down"),
        "no cause it does not know: {err}"
    );
    assert_eq!(p.state(), "claimed");
}
