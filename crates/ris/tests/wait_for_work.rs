//! A seat that stops because nothing is left for it is started again
//! once there is something: the supervisor `ris up` started stays while
//! the phase is open, `ris status` and `ris summary` say the seat is
//! waiting and for what, a new item starts it again in a fresh session,
//! and `ris down` ends the wait. A seat waiting with an item it
//! finished and has not merged is started at once by `ris up`. A
//! stand-in agent program on PATH finishes each run normally, doing
//! nothing, so the seat holds what the test gave it.

use crate::common;
use common::Run;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

/// Every run finishes normally, doing nothing: one line of the agent
/// tool's stream JSON, its result record, with only the keys read.
const FINISHING_AGENT: &str = "\
    echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"nothing ready\"}'\nexit 0\n";

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("ris-wait-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let base = fs::canonicalize(&base).unwrap();
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        common::stand_in(&bin.join("fake-agent"), FINISHING_AGENT);
        let rig = Self { repo, bin };
        rig.git(&["init", "-q", "-b", "main"]);
        fs::write(rig.repo.join("README"), "base\n").unwrap();
        rig.git(&["add", "-A"]);
        rig.git(&["commit", "-q", "-m", "base"]);
        rig.ok(&["init", "--local"]);
        fs::write(
            rig.repo.join(".osiris/checks.toml"),
            "[checks.ok]\ncommand = \"true\"\n",
        )
        .unwrap();
        // wait_for_work is left unset: on is what a project gets.
        fs::write(
            rig.repo.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\ndocs_item = false\n\
             [runner]\nprogram = \"fake-agent\"\npreflight = false\n\
             [agents.rook]\nrole = \"builder\"\n",
        )
        .unwrap();
        rig.ok(&["phase", "open", "waiting"]);
        rig
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
            .args(args)
            .current_dir(&self.repo)
            .run();
        assert!(out.status.success(), "git {}", args.join(" "));
    }

    fn ris(&self, args: &[&str]) -> Output {
        self.ris_in(&self.repo, "person", args)
    }

    /// `ris <args>` in `dir` as `agent`, with the stand-in agent first
    /// on PATH.
    fn ris_in(&self, dir: &std::path::Path, agent: &str, args: &[&str]) -> Output {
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

    fn ok(&self, args: &[&str]) -> String {
        let out = self.ris(args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// How many runs of a seat the log has recorded as started.
    fn runs(&self) -> usize {
        self.ok(&["log"])
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == "run_started")
            .count()
    }

    /// rook's `stopped` in `command`'s JSON, checked against the schema.
    fn stopped(&self, command: &str) -> Value {
        let out = self.ris(&["--json", command]).stdout;
        let v: Value = serde_json::from_slice(&out).unwrap();
        common::validate_output(&[command], &serde_json::to_string(&v).unwrap());
        v["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == "rook")
            .unwrap()["stopped"]
            .clone()
    }

    fn reason(&self) -> Value {
        self.stopped("status")["reason"].clone()
    }

    /// What rook's latest `ris seat start`, started by the supervisor,
    /// printed.
    fn started_printed(&self) -> String {
        fs::read_to_string(self.repo.join(".osiris/runs/rook.start")).unwrap_or_default()
    }

    /// What the supervisor, started by `ris up`, printed.
    fn supervisor_printed(&self) -> String {
        fs::read_to_string(self.repo.join(".osiris/runs/supervisor.out")).unwrap_or_default()
    }
}

/// A failing test must not leave the supervisor in the background:
/// `ris down` pauses the seat, and with nothing left to do it ends.
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.ris(&["down"]);
    }
}

#[test]
fn a_seat_with_nothing_left_waits_and_starts_again_once_there_is_an_item() {
    let rig = Rig::new("again");
    rig.ok(&["up"]);
    rig.until_waiting();
    assert_eq!(rig.runs(), 1);
    for command in ["status", "summary"] {
        assert_eq!(
            rig.stopped(command),
            serde_json::json!({"reason": "waiting", "resets": null, "ready": [], "waits_on": []}),
            "{command}"
        );
    }
    let status = rig.ok(&["status"]);
    assert!(
        status.lines().any(|l| l.starts_with("rook")
            && l.ends_with("idle  waiting for an item to claim, a decision to follow up or one sent back to write again")),
        "{status}"
    );
    let summary = rig.ok(&["summary"]);
    assert!(
        summary.lines().any(|l| l.trim_start()
            == "rook       waiting for an item to claim, a decision to follow up or one sent back to write again, idle; \
                it starts again by itself, or `ris up rook` starts it now"),
        "{summary}"
    );

    // An item in the phase is something for it: a second run starts.
    rig.ok(&["item", "add", "the work"]);
    common::until("rook started again", || rig.runs() == 2);
    // The second run also finished holding nothing, with the item ready
    // for it; it waits again, since the log must move before another
    // start.
    rig.until_waiting();

    // Down ends the wait: the seat is paused, and the supervisor, with
    // nothing left to do, ends.
    rig.ok(&["down"]);
    common::until("the supervisor ended", || {
        rig.reason() == "paused" && rig.supervisor_printed().contains("supervisor: ended")
    });
    let printed = rig.supervisor_printed();
    assert!(
        printed.contains("rook: started (brought up by the person)"),
        "{printed}"
    );
    assert!(
        printed.contains("rook: started (there is new work for it)"),
        "{printed}"
    );
    assert_eq!(rig.runs(), 2, "{printed}");
}

/// A seat whose run finished holding an item it finished and has not
/// merged waits, and is not started again for that item alone (the
/// unit tests of the wait show that); `ris up` starts it at once, and
/// it is shown on the item throughout. The item is finished and left
/// unmerged by a hand-over while the seat is paused at its commit, so
/// that its merge waits.
#[test]
fn a_seat_waiting_with_a_done_item_is_started_at_once_by_up() {
    let rig = Rig::new("holding");
    rig.ok(&["item", "add", "the work", "--check", "ok"]);
    rig.ok(&["worktree", "rook"]);
    let tree = rig.repo.with_file_name("repo-rook");
    let claimed = rig.ris_in(&tree, "rook", &["claim", "I-1"]);
    assert!(
        claimed.status.success(),
        "{}",
        String::from_utf8_lossy(&claimed.stderr)
    );
    rig.ok(&["down", "--at-commit", "rook"]);
    fs::write(tree.join("work.txt"), "work\n").unwrap();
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
        "feat: work",
        "-m",
        "Item: I-1\nAgent: rook",
    ]);
    let handed = common::worked(&tree, "rook", &["done", "I-1"]);
    assert!(
        String::from_utf8_lossy(&handed.stderr).contains("its merge waits for `ris up rook`"),
        "{}",
        String::from_utf8_lossy(&handed.stderr)
    );
    rig.ok(&["up"]);
    rig.until_waiting();
    assert_eq!(rig.runs(), 1);
    let claim = |r: &Rig| {
        let out = r.ris(&["--json", "status"]).stdout;
        let v: Value = serde_json::from_slice(&out).unwrap();
        let seats = v["data"]["seats"].as_array().unwrap().clone();
        let rook = seats.into_iter().find(|s| s["seat"] == "rook").unwrap();
        (rook["claim"].clone(), rook["claim_state"].clone())
    };
    assert_eq!(claim(&rig), ("I-1".into(), "done".into()));

    // Up starts it now, without waiting for new work.
    rig.ok(&["up"]);
    common::until("rook started again by up", || rig.runs() == 2);
    rig.until_waiting();
    // The first up's wait was still running when the second up started
    // rook; a start by that wait as well would make three runs.
    assert_eq!(rig.runs(), 2);
    assert_eq!(claim(&rig), ("I-1".into(), "done".into()));
}

#[test]
fn a_wait_ends_when_the_phase_closes() {
    let rig = Rig::new("close");
    rig.ok(&["up"]);
    rig.until_waiting();
    rig.ok(&["phase", "close", "--unreviewed", "--skip-reviews"]);
    // With no phase open nothing can wait, and the supervisor ends.
    common::until("the supervisor ended", || {
        rig.supervisor_printed().contains("supervisor: ended")
    });
    assert_ne!(rig.reason(), "waiting");
    assert_eq!(rig.runs(), 1);
}

#[test]
fn with_wait_for_work_off_up_starts_one_run() {
    let rig = Rig::new("off");
    let config = rig.repo.join(".osiris/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        text.replace(
            "preflight = false\n",
            "preflight = false\nwait_for_work = false\n",
        ),
    )
    .unwrap();
    rig.ok(&["up"]);
    // The process up started has ended once it has printed its last line.
    common::until("rook's start ended", || {
        rig.started_printed().contains("rook stopped (exit 0)")
    });
    let printed = rig.started_printed();
    assert!(!printed.contains("waiting"), "{printed}");
    assert_eq!(rig.reason(), "nothing_left");
    assert_eq!(rig.runs(), 1);
}

/// A bare `ris seat start` is one run whatever the configuration says:
/// with wait_for_work on, as here, it returns once its run ends.
#[test]
fn a_bare_start_is_one_run_with_wait_for_work_on() {
    let rig = Rig::new("bare");
    rig.ok(&["worktree", "rook"]);
    // In the foreground: it returns once its one run has ended.
    let out = rig.ok(&["seat", "start", "rook"]);
    assert!(out.contains("rook stopped (exit 0)"), "{out}");
    assert!(!out.contains("waiting"), "{out}");
    assert_eq!(rig.reason(), "nothing_left");
    assert_eq!(rig.runs(), 1);
}

impl Rig {
    /// Wait until rook's last run has ended and its process waits.
    fn until_waiting(&self) {
        common::until("rook waiting", || self.reason() == "waiting");
    }
}
