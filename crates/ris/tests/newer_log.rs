//! A ris that meets an event of a kind it does not know, which a newer
//! ris wrote, hands its command over to the installed program (D-236),
//! and where that program does not know it either says so in plain
//! words, never with the store's own error. A seat's process whose run's
//! stop cannot be recorded hands itself over to carry on from that run,
//! and the program it is handed to records the stop.
//!
//! The newer ris's event is planted in the store as a newer build would
//! write it, since no build of this one writes a kind it does not know.
//! A stand-in for the installed program records the arguments it was
//! handed; a stand-in for the agent tool runs until the test lets it end.

use crate::common;
use common::AGENT_PROGRAM;
use common::Run;
use common::built::git;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// Records the arguments it was run with, one to a line, beside itself:
/// the last run's in `handed`, and every run's in a directory of its own
/// under [`RUNS`], since more than one process can be handed over at once
/// (a seat's, and the supervisor's). Then says it ran.
///
/// A test reads these while a run may still be writing, so each is
/// written under another name and renamed into place: a reader finds all
/// of a run's arguments or none. A run's directory is made by `mktemp -d`
/// and stays, so no later run is given its name.
const INSTALLED: &str = "\
    d=$(dirname \"$0\")\n\
    run=$(mktemp -d \"$d/runs/XXXXXX\")\n\
    printf '%s\\n' \"$@\" > \"$run/.part\"\n\
    cp \"$run/.part\" \"$d/.handed-${run##*/}\"\n\
    mv \"$d/.handed-${run##*/}\" \"$d/handed\"\n\
    mv \"$run/.part\" \"$run/args\"\n\
    echo 'the installed ris ran'\n";

/// The directory beside the stand-in for the installed program that
/// holds a directory for each of its runs ([`INSTALLED`]).
const RUNS: &str = "runs";

/// The arguments of each run under `runs` whose record is whole, in no
/// order: a run whose `args` is not yet in place is left out.
fn whole_runs(runs: &Path) -> Vec<Vec<String>> {
    fs::read_dir(runs)
        .into_iter()
        .flatten()
        .filter_map(|entry| fs::read_to_string(entry.ok()?.path().join("args")).ok())
        .map(|args| args.lines().map(str::to_owned).collect())
        .collect()
}

/// Runs until the test writes its stop file, then finishes normally.
const AGENT: &str = concat!(
    common::until_stopped!(),
    "echo '{\"type\":\"result\",\"is_error\":false,\"result\":\"done\"}'\nexit 0\n"
);

/// The kind of the planted event and the write that plants it after a
/// command's own, from the file the tests of a command's own function
/// use too, so that both are stated once.
#[path = "../src/tests/newer_kind.rs"]
mod newer_kind;
use newer_kind::KIND;

/// The configuration every [`Rig`] starts from: the seat rook, whose
/// agent is the stand-in, and no `[install]`.
fn config() -> String {
    format!(
        "\
    [runner]\nprogram = \"{AGENT_PROGRAM}\"\npreflight = false\nwait_for_work = false\n\
    [agents.rook]\nrole = \"builder\"\n"
    )
}

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "newer-log",
    make: project,
};

/// A repository on `main` with one commit, a project in it with
/// [`config`], a check that leaves a file, so a test can tell whether it
/// ran, and its phase open.
fn project(repo: &Path) {
    common::built::repository(repo, common::built::README, common::built::Init::Local);
    fs::write(
        repo.join(common::built::CHECKS_FILE),
        "[checks.ran]\ncommand = \"touch check-ran\"\n",
    )
    .unwrap();
    common::built::configure(repo, &config());
    common::built::person(repo, &["phase", "open", "newer"]);
}

struct Rig {
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    /// A copy of [`PROJECT`]. With `installed`, `[install]` gives the
    /// stand-in for the installed program; without, there is none.
    fn new(name: &str, installed: bool) -> Self {
        let base = common::scratch(&format!("newer-{name}"));
        let repo = PROJECT.copy_to(&base.join("repo"));
        let bin = base.join("bin");
        fs::create_dir_all(bin.join(RUNS)).unwrap();
        for (file, body) in [(AGENT_PROGRAM, AGENT), ("installed-ris", INSTALLED)] {
            common::stand_in(&bin.join(file), body);
        }
        // The install's own directory is the test's, so nothing of the
        // machine's is read; no item is merged, so nothing is built.
        if installed {
            common::built::configure(
                &repo,
                &format!(
                    "{}[install]\nbuild = \"true\"\nartifact = \"ris\"\nto = \"{}\"\n\
                     dir = \"{}\"\n",
                    config(),
                    bin.join("installed-ris").display(),
                    base.join("install").display()
                ),
            );
        }
        Self { repo, bin }
    }

    fn git(&self, args: &[&str]) {
        git(&self.repo, args);
    }

    /// `ris <args>` in `dir` as `agent`, with the stand-ins first on PATH.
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

    fn ris(&self, args: &[&str]) -> Output {
        self.ris_in(&self.repo, "person", args)
    }

    fn ok(&self, args: &[&str]) -> String {
        common::printed(args, self.ris(args))
    }

    fn store(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.repo.join(".osiris/store.sqlite")).unwrap()
    }

    /// Append an event of [`KIND`] after the last, as a newer build
    /// would store it, and return its number.
    fn plant(&self) -> u64 {
        self.plant_structure(&format!("{{\"event\":\"{KIND}\"}}"))
    }

    /// Append an event whose structure is `structure` after the last, as
    /// a newer build would store it, and return its number.
    fn plant_structure(&self, structure: &str) -> u64 {
        let store = self.store();
        store
            .execute(
                "INSERT INTO events (seq, version, prev, at, structure, text_hash, salt, text, hash)
                 SELECT seq + 1, version, hash, at, ?1, text_hash, NULL, NULL, hash
                 FROM events ORDER BY seq DESC LIMIT 1",
                [structure],
            )
            .unwrap();
        store
            .query_row("SELECT MAX(seq) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap() as u64
    }

    /// [`newer_kind::plant_after_next`] in this rig's store.
    fn plant_after_next(&self, event: &str) {
        newer_kind::plant_after_next(&self.repo.join(".osiris/store.sqlite"), event);
    }

    /// How many stored events are of `event`, read from the store, since
    /// no ris reads a log that holds [`KIND`].
    fn stored(&self, event: &str) -> i64 {
        self.store()
            .query_row(
                "SELECT COUNT(*) FROM events WHERE structure LIKE ?1",
                [format!("%\"event\":\"{event}\"%")],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Take the planted event `seq` out again: the log as a ris that
    /// knows its kind would go on reading it, for the steps after a
    /// hand-over that the newer program takes.
    fn unplant(&self, seq: u64) {
        self.store()
            .execute("DELETE FROM events WHERE seq = ?1", [seq as i64])
            .unwrap();
    }

    /// The arguments the stand-in for the installed program was handed,
    /// once it has been run.
    fn handed(&self) -> Option<Vec<String>> {
        fs::read_to_string(self.bin.join("handed"))
            .ok()
            .map(|t| t.lines().map(str::to_owned).collect())
    }

    /// The arguments of every command handed over so far whose record is
    /// whole ([`whole_runs`]).
    fn handovers(&self) -> Vec<Vec<String>> {
        whole_runs(&self.bin.join(RUNS))
    }

    /// The handed-over command whose arguments begin, after the flag,
    /// with `first`, once there is one.
    fn handed_over(&self, first: &str) -> Vec<String> {
        let of = |r: &Self| {
            r.handovers()
                .into_iter()
                .find(|args| args.get(1).map(String::as_str) == Some(first))
        };
        common::until(&format!("`{first}` handed over"), || of(self).is_some());
        of(self).unwrap()
    }

    /// The log's events of `kind`.
    fn events(&self, kind: &str) -> Vec<serde_json::Value> {
        self.ok(&["log"])
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == kind)
            .collect()
    }
}

/// No agent outlives its test.
impl Drop for Rig {
    // Mutable by interface: `Drop::drop` requires a mutable receiver.
    fn drop(&mut self) {
        let _ = fs::write(common::stop_file(&self.repo, "rook"), "");
    }
}

/// A run still writing its arguments is not read as handed over: only
/// the runs whose record is whole are given, each with all its arguments.
#[test]
fn a_run_part_way_through_its_record_is_not_read_as_handed_over() {
    let runs = common::scratch("newer-whole-runs").join(RUNS);
    let whole = runs.join("whole");
    let part = runs.join("part");
    fs::create_dir_all(&whole).unwrap();
    fs::create_dir_all(&part).unwrap();
    fs::write(whole.join("args"), "--handed-over\nseat\nstart\nrook\n").unwrap();
    fs::write(part.join(".part"), "--handed-over\nseat\nstart\n").unwrap();
    assert_eq!(
        whole_runs(&runs),
        vec![vec!["--handed-over", "seat", "start", "rook"]]
    );
}

/// rook's I-1 committed in its worktree `tree`, with its trailers, with
/// a file of the work and the file the check `ran` leaves, so that the
/// check run on the commit changes nothing in the worktree.
fn commit_work(tree: &Path) -> String {
    fs::write(tree.join("work"), "done\n").unwrap();
    fs::write(tree.join("check-ran"), "").unwrap();
    common::built::commit_item(tree, "feat: the work", "I-1", "rook");
    git(tree, &["rev-parse", "HEAD"])
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_log_with_no_such_event_reads_as_it_did() {
    let rig = Rig::new("none", true);
    rig.ok(&["status"]);
    assert_eq!(rig.handed(), None);
}

#[test]
fn a_command_meeting_an_unknown_kind_is_handed_to_the_installed_program() {
    let rig = Rig::new("handed", true);
    rig.plant();
    let out = rig.ris(&["status"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "the installed ris ran\n"
    );
    assert_eq!(
        rig.handed().unwrap(),
        vec!["--handed-over".to_owned(), "status".to_owned()]
    );
}

/// A newer ris adds a field to a kind this one knows, as it may at any
/// time: the command meeting it is handed over as for a kind.
#[test]
fn a_command_meeting_a_field_it_does_not_know_is_handed_to_the_installed_program() {
    let rig = Rig::new("field", true);
    rig.plant_structure(r#"{"event":"phase_opened","phase":"P-9","a_field_no_build_has":1}"#);
    let out = rig.ris(&["status"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "the installed ris ran\n"
    );
    assert_eq!(
        rig.handed().unwrap(),
        vec!["--handed-over".to_owned(), "status".to_owned()]
    );
}

#[test]
fn a_command_whose_events_were_appended_is_done_and_not_handed_over() {
    // With `[install]`, a hand-over runs the stand-in, which records it.
    let rig = Rig::new("appended", true);
    rig.plant_after_next("message_sent");
    let out = rig.ris(&["send", "rook", "--kind", "question", "is it settled?"]);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(rig.handed(), None, "{}", said(&out));
    assert_eq!(rig.stored("message_sent"), 1);
    assert_eq!(rig.stored(KIND), 1);
    // The words are `newer::appended_unread`'s, tested beside it.
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        text.contains(&format!("(`{KIND}`)"))
            && text.contains("this command's events are in the log"),
        "{text}"
    );
}

#[test]
fn a_command_that_cannot_be_handed_to_a_ris_that_knows_the_kind_says_so_plainly() {
    // No `[install]`: the command is handed to the program at its own
    // path, which is this build and does not know the kind either.
    let rig = Rig::new("plain", false);
    let seq = rig.plant();
    let out = rig.ris(&["status"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    // The words are `newer::after_unknown`'s, tested beside it; the
    // process shows the event's number, the kind, the branch taken, and
    // that the store's own error does not reach the person.
    let text = said(&out);
    assert!(
        text.contains(&format!("event {seq} of the log is of a kind")) && text.contains(KIND),
        "{text}"
    );
    assert!(text.contains("does not know it either"), "{text}");
    assert!(!text.contains("store:"), "{text}");
    assert!(!text.contains("unknown variant"), "{text}");
}

#[test]
fn done_meeting_an_unknown_kind_runs_no_check_and_says_so_plainly() {
    let rig = Rig::new("done", false);
    rig.ok(&["item", "add", "the work", "--check", "ran"]);
    rig.ok(&["worktree", "rook"]);
    let tree = rig.repo.with_file_name("repo-rook");
    let claimed = rig.ris_in(&tree, "rook", &["claim", "I-1"]);
    assert!(claimed.status.success(), "{}", said(&claimed));
    fs::write(tree.join("work"), "done\n").unwrap();
    common::built::commit_item(&tree, "feat: the work", "I-1", "rook");
    rig.plant();
    let out = rig.ris_in(&tree, "rook", &["done", "I-1"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    let text = said(&out);
    assert!(
        text.contains(&format!("is of a kind this ris does not know (`{KIND}`)")),
        "{text}"
    );
    assert!(text.contains("run `ris done I-1` again"), "{text}");
    assert!(!text.contains("store:"), "{text}");
    assert!(!tree.join("check-ran").exists());
}

#[test]
fn done_that_has_recorded_a_check_is_not_handed_over_and_says_what_it_recorded() {
    // With `[install]`, a hand-over runs the stand-in, which records it.
    let rig = Rig::new("recorded", true);
    fs::write(
        rig.repo.join(common::built::CHECKS_FILE),
        "[checks.first]\ncommand = \"touch first-ran\"\n\
         [checks.second]\ncommand = \"touch second-ran\"\n",
    )
    .unwrap();
    rig.ok(&[
        "item", "add", "the work", "--check", "first", "--check", "second",
    ]);
    rig.ok(&["worktree", "rook"]);
    let tree = rig.repo.with_file_name("repo-rook");
    let claimed = rig.ris_in(&tree, "rook", &["claim", "I-1"]);
    assert!(claimed.status.success(), "{}", said(&claimed));
    fs::write(tree.join("work"), "done\n").unwrap();
    fs::write(tree.join("first-ran"), "").unwrap();
    fs::write(tree.join("second-ran"), "").unwrap();
    common::built::commit_item(&tree, "feat: the work", "I-1", "rook");
    // A newer ris writes its event once the first check's run is
    // recorded: the read before the second check's start is recorded
    // meets it, in the work the hand-over started.
    rig.plant_after_next("check_ran");
    let out = common::worked(&tree, "rook", &["done", "I-1"]);
    let text = said(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert_eq!(rig.handed(), None, "{text}");
    assert!(!text.contains("the installed ris ran"), "{text}");
    assert_eq!(rig.stored("check_ran"), 1, "{text}");
    assert_eq!(rig.stored(KIND), 1, "{text}");
    assert_eq!(rig.stored("item_done"), 0, "{text}");
    // What the work had recorded, as `newer::recorded` calls each, and
    // the words around them, `newer::after_unknown`'s.
    assert!(
        text.contains("this command had recorded check_started of first (event ")
            && text.contains(", check_ran of first (event ")
            && text.contains("run `ris done I-1` again"),
        "{text}"
    );
    assert!(!text.contains("store:"), "{text}");
}

#[test]
fn a_seat_whose_stop_cannot_be_recorded_is_carried_on_by_the_installed_program() {
    let rig = Rig::new("seat", true);
    rig.ok(&["up", "rook"]);
    common::until("rook's run started", || {
        !rig.events("run_started").is_empty()
    });
    let started = rig.events("supervisor_started")[0]["seq"].as_u64().unwrap();
    let seq = rig.plant();
    // The supervisor, woken by the planted event, gives way to the
    // installed ris too, with its own arguments: it carries on from the
    // log.
    assert_eq!(
        rig.handed_over("supervise"),
        [
            "--handed-over",
            "supervise",
            &format!("--started={started}")
        ]
    );
    fs::write(common::stop_file(&rig.repo, "rook"), "").unwrap();
    let handed = rig.handed_over("seat");
    assert_eq!(
        handed,
        [
            "--handed-over",
            "seat",
            "start",
            "rook",
            "--after-run",
            "--status=0",
            "--quiet"
        ]
    );

    // The newer program, given those arguments, records the run's stop
    // with the status the older one saw, and starts no run of its own.
    rig.unplant(seq);
    assert!(rig.events("run_stopped").is_empty());
    let args: Vec<&str> = handed.iter().map(String::as_str).collect();
    let out = rig.ris(&args);
    assert!(out.status.success(), "{}", said(&out));
    let stops = rig.events("run_stopped");
    assert_eq!(stops.len(), 1, "{stops:?}");
    assert_eq!(stops[0]["structure"]["seat"], "rook");
    assert_eq!(stops[0]["structure"]["status"], 0);
    assert_eq!(rig.events("run_started").len(), 1);
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .starts_with("rook stopped (exit 0); its output is in .osiris/runs/rook-"),
        "{}",
        said(&out)
    );
}

/// Git's hook for a change of refs (`reference-transaction`, which git
/// has from 2.28), as a script: once the test has
/// armed it, it says that `branch` has moved, by a file in `dir`, and
/// holds git there until the test lets it go. It is how a test puts an
/// event in the log between a merge's move of the phase branch and its
/// record of the merge.
fn holds_git_once_moved(dir: &Path, branch: &str) -> String {
    let dir = dir.display();
    format!(
        "[ \"$1\" = committed ] || exit 0\n\
         [ -f \"{dir}/armed\" ] || exit 0\n\
         grep -q \" {branch}$\" || exit 0\n\
         rm \"{dir}/armed\"\n\
         touch \"{dir}/moved\"\n\
         while [ ! -f \"{dir}/go\" ]; do sleep 0.05; done\n"
    )
}

/// A merge has appended by the time it moves the phase branch, so it is
/// not handed over there either (D-268): it stops, and `ris merge` run
/// again by a ris that knows the kind records it.
#[test]
fn a_merge_stopped_after_the_phase_branch_moved_is_recorded_when_run_again() {
    // With `[install]`, a hand-over runs the stand-in, which records it.
    let rig = Rig::new("merge", true);
    rig.ok(&["item", "add", "the work", "--check", "ran"]);
    rig.ok(&["worktree", "rook"]);
    let tree = rig.repo.with_file_name("repo-rook");
    let rook = |args: &[&str]| common::printed(args, rig.ris_in(&tree, "rook", args));
    rook(&["claim", "I-1"]);
    let commit = commit_work(&tree);
    let phase = git(
        &rig.repo,
        &["for-each-ref", "--format=%(refname)", "refs/heads/phase"],
    );
    common::stand_in(
        &rig.repo.join(".git/hooks/reference-transaction"),
        &holds_git_once_moved(&rig.bin, &phase),
    );

    // The older ris merges the item handed over: once it has moved the
    // phase branch, a newer one writes an event of a kind it does not
    // know, and its record of the merge meets it.
    fs::write(rig.bin.join("armed"), "").unwrap();
    let (out, seq) = std::thread::scope(|s| {
        let merge = s.spawn(|| common::worked(&tree, "rook", &["done", "I-1"]));
        common::until("the merge moved the phase branch", || {
            rig.bin.join("moved").exists() || merge.is_finished()
        });
        let seq = rig.plant();
        fs::write(rig.bin.join("go"), "").unwrap();
        (merge.join().unwrap(), seq)
    });
    let text = said(&out);
    assert!(rig.bin.join("moved").exists(), "{text}");
    // The merge stopped where it was, saying what it had recorded and
    // the command that finishes it, without the worker's own flags.
    assert!(!out.status.success(), "{text}");
    assert_eq!(rig.handed(), None, "{text}");
    assert!(
        text.contains("this command had recorded check_started of ran (event ")
            && text.contains(", check_ran of ran (event ")
            && text.contains("item_done (event ")
            && text.contains("merge_asked (event ")
            && text.contains("merge_checked (event ")
            && text.contains("run `ris done I-1` again"),
        "{text}"
    );
    rig.unplant(seq);
    assert_eq!(git(&rig.repo, &["rev-parse", &phase]), commit);
    assert!(rig.events("item_merged").is_empty());
    let checked = rig.events("merge_checked");
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert_eq!(checked[0]["structure"]["item"], "I-1");
    assert_eq!(checked[0]["structure"]["commit"], commit);
    let checks_run = rig.events("check_ran").len();

    // A ris that knows the kind, given the command again, finds the
    // commit on the phase branch and records its merge, running no
    // check again.
    let out = common::lands(&tree, "rook", &["done", "I-1"]);
    assert!(out.contains(&format!("I-1 merged at {commit}")), "{out}");
    let merged = rig.events("item_merged");
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert_eq!(merged[0]["structure"]["item"], "I-1");
    assert_eq!(merged[0]["structure"]["commit"], commit);
    assert!(rig.events("merge_refused").is_empty());
    assert_eq!(rig.events("check_ran").len(), checks_run);
}

/// The other side of the test above: a commit at the tip of the phase
/// branch that no merge checked is not recorded as merged, though the
/// item is done and a merge's run of every check passed on the commit
/// it replaced.
#[test]
fn a_commit_git_put_on_the_phase_branch_is_not_recorded_as_merged() {
    let rig = Rig::new("unchecked", false);
    // The item's own check writes nothing; the project's check `ran`,
    // which only the merge runs, writes a file.
    fs::write(
        rig.repo.join(common::built::CHECKS_FILE),
        "[checks.ok]\ncommand = \"true\"\n[checks.ran]\ncommand = \"touch check-ran\"\n",
    )
    .unwrap();
    rig.ok(&["item", "add", "the work", "--check", "ok"]);
    rig.ok(&["worktree", "rook"]);
    let tree = rig.repo.with_file_name("repo-rook");
    let rook = |args: &[&str]| rig.ris_in(&tree, "rook", args);
    assert!(rook(&["claim", "I-1"]).status.success());
    fs::write(tree.join("work"), "done\n").unwrap();
    // The commit leaves out the file the merge's check writes, so the
    // merge's run of the check passes and the merge is then refused for
    // the file it left: checks passed, and the phase branch did not move.
    common::built::commit_item(&tree, "feat: the work", "I-1", "rook");
    let out = common::worked(&tree, "rook", &["done", "I-1"]);
    assert!(!out.status.success(), "{}", said(&out));
    assert!(
        said(&out).contains("changed while I-1's checks ran"),
        "{}",
        said(&out)
    );
    assert!(
        rig.events("check_ran")
            .iter()
            .any(|e| e["structure"]["passed"] == true)
    );
    assert!(rig.events("merge_checked").is_empty());

    // The commit is amended, and git, not a merge, puts it on the phase
    // branch.
    fs::write(tree.join("work"), "something else\n").unwrap();
    git(&tree, &["add", "-A"]);
    git(
        &tree,
        &[
            "commit",
            "-q",
            "--amend",
            "-m",
            "feat: the work",
            "-m",
            &common::built::trailers("I-1", "rook"),
        ],
    );
    let amended = git(&tree, &["rev-parse", "HEAD"]);
    let phase = git(
        &rig.repo,
        &["for-each-ref", "--format=%(refname)", "refs/heads/phase"],
    );
    rig.git(&["update-ref", &phase, &amended]);

    let out = common::worked(&tree, "rook", &["merge", "I-1"]);
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("nothing to merge"), "{}", said(&out));
    assert!(rig.events("item_merged").is_empty());
}
