//! Before any seat starts, `ris up` checks that the writing seats can
//! run the project's checks: the build tool a check runs may write its
//! caches and reach its registry, and its program is on PATH. Phase
//! open says the same, so the configuration is fixed first. What the
//! check finds missing, and its words, are `ris::preflight`'s, tested
//! beside it; a seat's report of a missing permission (`ris seat
//! fault`), which stands until its next run, is `cmd::seat::fault`'s.

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;

use std::fs;
use std::path::PathBuf;
use std::process::Output;

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Self {
        let base = common::fresh(name);
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        // The agent tool and the build tool, as stand-ins on PATH.
        common::stand_in(&bin.join(AGENT_PROGRAM), "exit 0\n");
        common::stand_in(&bin.join("cargo"), "exit 0\n");
        let rig = Self { repo, bin };
        common::built::committed(&rig.repo, common::built::README);
        rig.ok(None, &["init", "--local"]);
        fs::write(
            rig.repo.join(common::built::CHECKS_FILE),
            "[checks.test]\ncommand = \"cargo test --workspace\"\n",
        )
        .unwrap();
        rig.config("");
        rig
    }

    fn config(&self, runner: &str) {
        common::built::configure(
            &self.repo,
            &format!(
                "[runner]\nprogram = \"{AGENT_PROGRAM}\"\n{runner}\n\
                 [agents.rook]\nrole = \"builder\"\n"
            ),
        );
    }

    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        common::ris_command(&self.repo, Some(agent.unwrap_or("person")))
            .args(args)
            .env("PATH", path)
            .run()
    }

    fn ok(&self, agent: Option<&str>, args: &[&str]) -> String {
        common::printed(args, self.ris(agent, args))
    }

    /// The seat's entry in `ris status`.
    fn seat(&self) -> serde_json::Value {
        let v: serde_json::Value =
            serde_json::from_str(&self.ok(None, &["--json", "status"])).unwrap();
        v["data"]["seats"][0].clone()
    }

    /// How many of the log's events are `event`.
    fn logged(&self, event: &str) -> usize {
        self.ok(None, &["log"])
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|e| e["structure"]["event"] == event)
            .count()
    }

    /// Wait until the log holds the stop of the seat's `nth` run.
    ///
    /// `ris up` starts the run in a process of its own and returns once
    /// that process has had a moment, so on a busy machine the run may
    /// not have recorded even its start when `ris up` is back: a seat
    /// that `ris status` shows as not running may be one that has not
    /// started yet. The stop in the log is what says the run is over.
    fn stopped(&self, nth: usize) {
        common::until_within(
            common::DEADLINE,
            || self.logged("run_stopped") >= nth,
            || {
                format!(
                    "run {nth} of the seat had not recorded its stop after {:?}: \
                     the log holds {} run_started and {} run_stopped; status: {}; \
                     {}",
                    common::DEADLINE,
                    self.logged("run_started"),
                    self.logged("run_stopped"),
                    self.seat(),
                    common::run_described(&self.repo, "rook")
                )
            },
        );
        assert_eq!(self.seat()["running"], false);
    }
}

#[test]
fn up_starts_no_seat_until_the_checks_can_run_and_a_fault_shows_in_status() {
    let rig = Rig::new("preflight");

    // Phase open says what is missing, and the lines that allow it.
    let opened = rig.ok(None, &["phase", "open", "preflight"]);
    assert!(
        opened.contains("write = [\"~/.cargo/registry\", \"~/.cargo/git\"]"),
        "{opened}"
    );
    assert!(
        opened.contains("network = [\"index.crates.io\", \"static.crates.io\"]"),
        "{opened}"
    );

    // Up refuses, and nothing starts: no worktree, no run.
    let refused = rig.ris(None, &["up"]);
    assert!(!refused.status.success());
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(err.contains("cargo fetches from index.crates.io"), "{err}");
    assert!(err.contains("preflight = false"), "{err}");
    let seat = rig.seat();
    assert_eq!(seat["running"], false);
    assert!(seat["worktree"].is_null(), "{seat}");

    // Allowed, up goes ahead.
    rig.config("write = [\"~/.cargo\"]\nnetwork = [\"*.crates.io\"]");
    rig.ok(None, &["up"]);
    rig.stopped(1);

    // Turned off, a project whose build needs none of it is not held.
    rig.config("preflight = false");
    rig.ok(None, &["up"]);
}

/// `ris up` starts no seat while the agent tool the seats run on says it
/// is signed out, and says how to sign in; the tool is asked once for
/// the two seats on it. Signed in, up goes ahead. What is listed for
/// which seat, and the words, are `ris::preflight::seats`'s, tested
/// beside it; that the tool is run and its answer read is shown here.
#[test]
fn up_starts_no_seat_while_its_agent_tool_says_it_is_signed_out() {
    let rig = Rig::new("preflight-signed-out");
    // The stand-in for the tool, under the tool's own name: asked for
    // its sign-in it notes what it was asked and ends with `status`,
    // and run as a seat's agent it ends at once.
    let asked = rig.repo.with_file_name("asked");
    let tool = |status: u8| {
        common::stand_in(
            &rig.bin.join("claude"),
            &format!(
                "if [ \"$1\" = auth ]; then echo \"$*\" >> '{}'; exit {status}; fi\nexit 0\n",
                asked.display()
            ),
        );
    };
    common::built::configure(
        &rig.repo,
        "[runner]\nwrite = [\"~/.cargo\"]\nnetwork = [\"*.crates.io\"]\n\
         [agents.rook]\nrole = \"builder\"\n[agents.wren]\nrole = \"auditor\"\n",
    );
    rig.ok(None, &["phase", "open", "signed out"]);

    // Exit code 1 says signed out: up refuses, and nothing starts.
    tool(1);
    let refused = rig.ris(None, &["up"]);
    assert!(!refused.status.success());
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(
        err.contains("seat rook is on claude, which is signed out\n    next: `claude auth login`"),
        "{err}"
    );
    assert!(err.contains("seat wren is on claude"), "{err}");
    assert_eq!(fs::read_to_string(&asked).unwrap(), "auth status\n");
    assert_eq!(rig.logged("run_started"), 0);
    assert!(rig.seat()["worktree"].is_null());

    // Exit code 0 says signed in: up goes ahead, and both seats run.
    tool(0);
    rig.ok(None, &["up"]);
    rig.stopped(2);
    assert_eq!(
        fs::read_to_string(&asked).unwrap(),
        "auth status\nauth status\n"
    );
}
