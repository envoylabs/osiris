//! The cold-start drill a seat can run (D-45): a fresh seat is started
//! through the runner in a scratch project with an open phase, and its
//! run log, as the runner keeps it, is checked by `ris::drill`. A fake
//! agent tool plays a transcript, so the test shows the log the runner
//! keeps is the one the drill reads, and that it passes a seat that
//! picks up by the rules; each way one can fail is named by the drill's
//! own tests (`crates/ris/src/tests/drill.rs`). The real thing, on a
//! real model, is the person's to judge.

use std::fs;
use std::path::PathBuf;
use std::process::Output;

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;

struct Scratch {
    base: PathBuf,
    repo: PathBuf,
    bin: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let base = common::fresh(&format!("cold-{name}"));
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        // The fake agent tool plays the transcript it is given, as the
        // agent tool's stream JSON on its output.
        common::stand_in(
            &bin.join(AGENT_PROGRAM),
            "cat \"$RIS_ROOT/.osiris/transcript\"\n",
        );
        let s = Self { base, repo, bin };
        common::built::committed(&s.repo, common::built::README);
        s.ok(&["init", "--local"]);
        common::built::configure(
            &s.repo,
            &format!(
                "[runner]\nprogram = \"{AGENT_PROGRAM}\"\n[agents.rook]\nrole = \"builder\"\n"
            ),
        );
        s.ok(&["phase", "open", "a scratch phase"]);
        s.ok(&["item", "add", "something to do"]);
        s.ok(&["worktree", "rook"]);
        s
    }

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

    fn ok(&self, args: &[&str]) {
        common::passed(args, self.ris(args));
    }

    /// Start the fresh seat on `transcript` and return the drill's
    /// faults from its run log.
    fn drill(&self, transcript: &[String]) -> Vec<String> {
        fs::write(
            self.repo.join(".osiris/transcript"),
            transcript.join("\n") + "\n",
        )
        .unwrap();
        self.ok(&["seat", "start", "rook", "--quiet"]);
        let runs: Vec<PathBuf> = fs::read_dir(self.repo.join(".osiris/runs"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        assert_eq!(runs.len(), 1, "one run, of a fresh seat: {runs:?}");
        let log = fs::read_to_string(&runs[0]).unwrap();
        ris::drill::cold_start(&ris::adapter::claude::tool_uses(&log))
    }
}

impl Drop for Scratch {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn bash(c: &str) -> String {
    serde_json::json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "name": "Bash", "input": {"command": c}}
    ]}})
    .to_string()
}

fn read(path: &str) -> String {
    serde_json::json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "name": "Read", "input": {"file_path": path}}
    ]}})
    .to_string()
}

#[test]
fn a_fresh_seat_that_picks_up_by_the_rules_passes_the_drill() {
    let s = Scratch::new("pass");
    let faults = s.drill(&[
        r#"{"type":"system","subtype":"init"}"#.to_owned(),
        bash("ris inbox"),
        bash("ris ready"),
        bash("ris report"),
        bash("ris claim I-1"),
        read("README.md"),
        r#"{"type":"result","subtype":"success"}"#.to_owned(),
    ]);
    assert_eq!(faults, Vec::<String>::new());
}
