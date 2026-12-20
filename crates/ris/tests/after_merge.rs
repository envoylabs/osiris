//! The checks that run after merges (`when = "after-merge"` in
//! `.osiris/checks.toml`): `ris done` and `ris merge` leave them out and
//! say so; once a merge lands, the supervisor runs them on the head of
//! the phase's work, one run at a time and on the newest commit, and
//! records each run with its commit; a failure is recorded with the
//! merges since the last pass and starts the auditor; `ris phase close`
//! waits for them to pass on the phase's last commit. A checks file with
//! no such line runs every check at `ris done` and `ris merge`, as
//! before. The checks are stand-ins the tests write, each leaving a line
//! in a file of the test's own when it runs.

use crate::common;
use common::Run;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

/// The project every [`Rig`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "after-merge",
    make: project,
};

/// A repository on `main` with a project in it at width one, a lead and
/// an auditor whose runner is the stand-in agent, and its phase open with
/// its branch checked out in the main checkout, where merges land. Its
/// checks file is the one `ris init` writes: each test writes its own,
/// which nothing before it reads.
fn project(repo: &Path) {
    common::built::repository(repo);
    fs::write(
        repo.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [runner]\nprogram = \"fake-agent\"\nwait_for_work = false\n\
         [agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    common::built::person(repo, &["phase", "open", "the work"]);
    common::built::git(repo, &["switch", "-q", "phase/P-1"]);
}

/// A copy of [`PROJECT`] whose checks file is `checks`; an auditor,
/// wren, runs a stand-in agent that leaves a file saying it ran.
struct Rig {
    base: PathBuf,
    repo: PathBuf,
    bin: PathBuf,
}

impl Rig {
    fn new(name: &str, checks: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("ris-after-merge-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let bin = base.join("bin");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&bin).unwrap();
        // Named in its canonical form, as the checks' commands name it.
        let base = fs::canonicalize(&base).unwrap();
        let repo = base.join("repo");
        let bin = base.join("bin");
        common::stand_in(
            &bin.join("fake-agent"),
            ": > \"$RIS_ROOT/.osiris/ran-$RIS_AGENT\"\nexit 0\n",
        );
        PROJECT.copy_to(&repo);
        fs::write(repo.join(".osiris/checks.toml"), checks).unwrap();
        Self { base, repo, bin }
    }

    /// A file of the test's own, outside the repository, as a check's
    /// command names it.
    fn file(&self, name: &str) -> String {
        self.base.join(name).display().to_string()
    }

    /// The lines of the file `name` ([`Rig::file`]): one for each run of
    /// the check that writes it.
    fn runs_of(&self, name: &str) -> usize {
        fs::read_to_string(self.file(name)).map_or(0, |s| s.lines().count())
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
            .args(args)
            .current_dir(&self.repo)
            .run();
        assert!(
            out.status.success(),
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    /// The PATH `ris` runs with: the stand-in agent's directory first.
    fn path(&self) -> String {
        format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        )
    }

    /// `ris` as `agent`, with the stand-in agent on its PATH and a home
    /// of the test's own.
    fn ris(&self, agent: &str, args: &[&str]) -> Output {
        common::ris_command(&self.repo, Some(agent))
            .args(args)
            .env("PATH", self.path())
            .env("HOME", self.base.join("home"))
            .run()
    }

    fn ok(&self, agent: &str, args: &[&str]) -> String {
        let out = self.ris(agent, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn refused(&self, args: &[&str]) -> String {
        let out = self.ris("person", args);
        assert!(!out.status.success(), "ris {} passed", args.join(" "));
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn events(&self, name: &str) -> Vec<Value> {
        self.ok("person", &["log"])
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == name)
            .map(|e| e["structure"].clone())
            .collect()
    }

    /// `ris` as `agent`, and then the work it started apart from itself
    /// waited for to its end ([`common::work_after`]).
    fn worked(&self, agent: &str, args: &[&str]) -> Output {
        common::work_after(&self.repo, args, self.ris(agent, args))
    }

    /// Add an item, commit `file` as its work (holding `body`) and hand
    /// it over with `ris done`, which lands it: what its checks and its
    /// merge printed, and the commit at the head of the phase's work
    /// after it.
    fn merge(&self, file: &str, body: &str) -> (String, String) {
        self.ok("person", &["item", "add", file, "--check", "ok"]);
        let item = format!("I-{}", self.events("item_added").len());
        self.ok("heron", &["claim", &item]);
        if body.is_empty() {
            fs::remove_file(self.repo.join(file)).unwrap();
        } else {
            fs::write(self.repo.join(file), body).unwrap();
        }
        self.git(&["add", "-A"]);
        self.git(&[
            "commit",
            "-q",
            "-m",
            &format!("feat: {file}"),
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ]);
        let out = self.worked("heron", &["done", &item]);
        let merged = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "ris done {item}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        (merged, self.git(&["rev-parse", "phase/P-1"]))
    }

    /// Run the supervisor until it ends, there being nothing left for
    /// it: what it printed.
    fn supervise_until_it_ends(&self) -> String {
        let child = common::ris_command(&self.repo, Some("person"))
            .args(["supervise"])
            .env("PATH", self.path())
            .env("HOME", self.base.join("home"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = common::finish(child, "the supervisor");
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    /// The commits the runs of `check` were recorded on, in order.
    fn ran_on(&self, check: &str) -> Vec<String> {
        self.events("phase_check_ran")
            .iter()
            .filter(|e| e["check"] == check)
            .map(|e| e["commit"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// A failing test must not leave a check waiting on its gate in the
/// background: the gate is opened, so it ends.
impl Drop for Rig {
    // Mutable by interface: `std::ops::Drop` hands its implementer
    // `&mut self`; nothing of the rig is changed.
    fn drop(&mut self) {
        let _ = fs::write(self.base.join("gate"), "");
    }
}

/// The checks file: `ok`, which runs at `ris done` and `ris merge`, and
/// `e2e`, the command given, which runs after merges.
fn checks(e2e: &str) -> String {
    format!(
        "[checks.ok]\ncommand = \"true\"\n\n[checks.e2e]\ncommand = '{e2e}'\nwhen = \"after-merge\"\n"
    )
}

#[test]
fn ris_runs_the_slow_check_after_merges_once_on_the_newest_head() {
    // e2e notes each run, then waits until the test opens its gate.
    let rig = Rig::new("newest", "");
    let (log, gate) = (rig.file("e2e-runs"), rig.file("gate"));
    fs::write(
        rig.repo.join(".osiris/checks.toml"),
        checks(&format!(
            "echo run >> {log}; while [ ! -e {gate} ]; do sleep 0.05; done"
        )),
    )
    .unwrap();

    // The merge runs ok alone, and says what it leaves for after.
    let (merged, first) = rig.merge("one.rs", "pub fn one() {}\n");
    assert!(merged.contains("left for after the merge: e2e"), "{merged}");
    assert_eq!(rig.runs_of("e2e-runs"), 0, "e2e ran inside the merge");

    // The supervisor runs it on the head; two merges land while it runs.
    let supervisor = std::thread::scope(|s| {
        let supervisor = s.spawn(|| rig.supervise_until_it_ends());
        common::until("e2e's first run to start", || rig.runs_of("e2e-runs") == 1);
        rig.merge("two.rs", "pub fn two() {}\n");
        let (_, newest) = rig.merge("three.rs", "pub fn three() {}\n");
        fs::write(&gate, "").unwrap();
        (supervisor.join().unwrap(), newest)
    });
    let (said, newest) = supervisor;
    // One run on the first head, and one on the newest: the two merges
    // during the first share the second.
    assert_eq!(rig.ran_on("e2e"), [first.clone(), newest.clone()], "{said}");
    assert_eq!(rig.runs_of("e2e-runs"), 2, "{said}");
    let status = rig.ok("person", &["status"]);
    assert!(
        status.contains(&format!("after merges: e2e passed on {}", &newest[..12])),
        "{status}"
    );
}

#[test]
fn a_failure_names_its_merges_starts_the_auditor_and_holds_the_close() {
    // e2e fails while the phase's work holds a file named broken.
    let rig = Rig::new("failure", &checks("test ! -e broken"));
    let (_, first) = rig.merge("one.rs", "pub fn one() {}\n");
    rig.ok("person", &["after-merge"]);
    assert_eq!(rig.ran_on("e2e"), std::slice::from_ref(&first));

    rig.merge("broken", "x\n");
    let (_, bad) = rig.merge("three.rs", "pub fn three() {}\n");
    let ran = rig.ok("person", &["after-merge"]);
    assert!(ran.contains("e2e FAILED on"), "{ran}");
    let failed = rig.events("phase_check_ran").last().unwrap().clone();
    assert_eq!(failed["commit"], bad.as_str());
    assert_eq!(failed["passed"], false);
    assert_eq!(failed["since"], serde_json::json!(["I-2", "I-3"]));

    // The close waits for it, saying where it last passed and what to run.
    let why = rig.refused(&["phase", "close", "--unreviewed", "--skip-reviews"]);
    assert!(why.contains("has not passed e2e"), "{why}");
    assert!(
        why.contains(&format!("it last passed on {}", &first[..12])),
        "{why}"
    );
    assert!(why.contains("`ris after-merge`"), "{why}");

    // The auditor is started for it, once, and told of it in its queue.
    let audit = rig.ok("wren", &["audit"]);
    assert!(audit.contains("after merges: e2e FAILED on"), "{audit}");
    assert!(audit.contains("with I-2, I-3"), "{audit}");
    let said = rig.supervise_until_it_ends();
    assert!(
        rig.repo.join(".osiris/ran-wren").exists(),
        "wren was not started: {said}"
    );
    assert_eq!(rig.events("run_started").len(), 1, "{said}");

    // A fix that merges passes it, and the phase closes.
    let (_, fixed) = rig.merge("broken", "");
    rig.ok("person", &["after-merge"]);
    assert_eq!(rig.ran_on("e2e").last(), Some(&fixed));
    rig.git(&["switch", "-q", "main"]);
    let closed = rig.ok(
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        closed.contains("closing merge: phase/P-1 into main"),
        "{closed}"
    );
}

#[test]
fn a_checkout_without_the_mark_ris_writes_is_made_again_and_one_with_it_kept() {
    // e2e fails while the build cache of the checkout it runs in holds a
    // file named planted, as a seat could have left it there.
    let rig = Rig::new("unmarked", &checks("test ! -e target/planted"));
    let checkout = rig.repo.join(".osiris/after-merge");
    let plant = || {
        fs::create_dir_all(checkout.join("target")).unwrap();
        fs::write(checkout.join("target/planted"), "x\n").unwrap();
    };
    let mark = checkout.join(".ris-made-fresh");
    rig.merge(".gitignore", "target/\n");
    let first = rig.ok("person", &["after-merge"]);
    assert!(first.contains("e2e passed on"), "{first}");
    assert!(!first.contains("made again"), "{first}");
    assert!(mark.exists(), "{first}");

    // A checkout with no mark, as one made before seats were denied it.
    fs::remove_file(&mark).unwrap();
    plant();
    rig.merge("one.rs", "pub fn one() {}\n");
    let remade = rig.ok("person", &["after-merge"]);
    assert!(
        remade.contains(
            "after merges: .osiris/after-merge had no mark that ris made it, \
             so it was removed and made again"
        ),
        "{remade}"
    );
    assert!(remade.contains("e2e passed on"), "{remade}");
    assert!(!checkout.join("target/planted").exists(), "{remade}");

    // A checkout with the mark is kept, its build cache with it.
    plant();
    rig.merge("two.rs", "pub fn two() {}\n");
    let kept = rig.ok("person", &["after-merge"]);
    assert!(!kept.contains("made again"), "{kept}");
    assert!(kept.contains("e2e FAILED on"), "{kept}");
}

#[test]
fn a_failure_not_of_the_code_is_cleared_by_running_it_again_on_the_same_commit() {
    // e2e fails the first time it runs, and passes after: a failure that
    // is not the code's, as a test that timed out under load.
    let rig = Rig::new("again", "");
    let once = rig.file("failed-once");
    fs::write(
        rig.repo.join(".osiris/checks.toml"),
        checks(&format!("test -e {once} || {{ : > {once}; exit 1; }}")),
    )
    .unwrap();
    let (_, head) = rig.merge("one.rs", "pub fn one() {}\n");
    let failed = rig.ok("person", &["after-merge"]);
    assert!(failed.contains("e2e FAILED on"), "{failed}");
    rig.git(&["switch", "-q", "main"]);
    let why = rig.refused(&["phase", "close", "--unreviewed", "--skip-reviews"]);
    assert!(
        why.contains("a failed one again on the same commit"),
        "{why}"
    );

    // The supervisor does not run the failure again with nothing changed.
    let said = rig.supervise_until_it_ends();
    assert_eq!(rig.ran_on("e2e"), std::slice::from_ref(&head), "{said}");

    // The person's run takes it again on the same commit; it passes, and
    // the phase closes.
    let passed = rig.ok("person", &["after-merge"]);
    assert!(passed.contains("e2e passed on"), "{passed}");
    assert_eq!(rig.ran_on("e2e"), [head.clone(), head]);
    rig.ok(
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
}

#[test]
fn the_supervisors_run_takes_a_check_with_no_run_and_leaves_one_that_failed() {
    // e2e fails the first time it runs and would pass run again; late is
    // declared after e2e's run, so it has none on the head.
    let rig = Rig::new("unrun", "");
    let once = rig.file("failed-once");
    let e2e = checks(&format!("test -e {once} || {{ : > {once}; exit 1; }}"));
    let file = rig.repo.join(".osiris/checks.toml");
    fs::write(&file, &e2e).unwrap();
    let (_, head) = rig.merge("one.rs", "pub fn one() {}\n");
    let failed = rig.ok("person", &["after-merge"]);
    assert!(failed.contains("e2e FAILED on"), "{failed}");
    fs::write(
        &file,
        format!("{e2e}\n[checks.late]\ncommand = \"true\"\nwhen = \"after-merge\"\n"),
    )
    .unwrap();

    // The supervisor starts a run for late. e2e comes before it in a
    // run, so once late's run is recorded, a second run of e2e would be.
    let said = rig.supervise_until_it_ends();
    common::until("the supervisor's run of late to be recorded", || {
        !rig.ran_on("late").is_empty()
    });
    assert_eq!(rig.ran_on("late"), std::slice::from_ref(&head), "{said}");
    assert_eq!(rig.ran_on("e2e"), std::slice::from_ref(&head), "{said}");

    // The person's run takes the failed one again.
    let passed = rig.ok("person", &["after-merge"]);
    assert!(passed.contains("e2e passed on"), "{passed}");
    assert_eq!(rig.ran_on("e2e"), [head.clone(), head]);
}

#[test]
fn a_checks_file_with_no_when_line_runs_every_check_at_the_merge() {
    let rig = Rig::new("unchanged", "");
    let log = rig.file("slow-runs");
    fs::write(
        rig.repo.join(".osiris/checks.toml"),
        format!(
            "[checks.ok]\ncommand = \"true\"\n\n[checks.slow]\ncommand = 'echo run >> {log}'\n"
        ),
    )
    .unwrap();
    let (merged, _) = rig.merge("one.rs", "pub fn one() {}\n");
    assert!(!merged.contains("left for after"), "{merged}");
    assert_eq!(rig.runs_of("slow-runs"), 1, "slow did not run at the merge");
    let ran = rig.ok("person", &["after-merge"]);
    assert!(ran.contains("nothing run"), "{ran}");
    assert!(rig.events("phase_check_ran").is_empty());
    // And nothing is waited for at the close.
    rig.git(&["switch", "-q", "main"]);
    rig.ok(
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
}

#[test]
fn a_checkout_whose_git_names_another_directory_is_refused_before_git_runs_there() {
    let rig = Rig::new("relinked", &checks("true"));
    rig.merge("one.rs", "pub fn one() {}\n");
    rig.ok("person", &["after-merge"]);
    let checkout = rig.repo.join(".osiris/after-merge");
    let own = fs::read_to_string(checkout.join(".git")).unwrap();
    rig.merge("two.rs", "pub fn two() {}\n");

    // A git directory of another's that holds the phase's commits, with a
    // hook that leaves a file when git checks a commit out with it, and
    // the checkout's .git pointed at it.
    let other = rig.base.join("other");
    let cloned = Command::new("git")
        .args(["clone", "-q"])
        .arg(&rig.repo)
        .arg(&other)
        .run();
    assert!(cloned.status.success(), "{cloned:?}");
    let hook_ran = rig.file("hook-ran");
    common::stand_in(
        &other.join(".git/hooks/post-checkout"),
        &format!(": > {hook_ran}\n"),
    );
    fs::write(
        checkout.join(".git"),
        format!("gitdir: {}\n", other.join(".git").display()),
    )
    .unwrap();

    // The run fails, saying why, and git never ran with the other's.
    let ran = rig.ok("person", &["after-merge"]);
    assert!(ran.contains("e2e FAILED on"), "{ran}");
    let failed = rig.events("phase_check_ran").last().unwrap().clone();
    let evidence = rig.ok("person", &["show", failed["evidence"].as_str().unwrap()]);
    assert!(evidence.contains("refused to run git in"), "{evidence}");
    assert!(
        evidence.contains("not an entry in the repository's worktrees"),
        "{evidence}"
    );
    assert!(!PathBuf::from(&hook_ran).exists(), "the other's hook ran");

    // Pointed at another worktree's entry, whose gitdir names that
    // worktree, it is refused as well.
    fs::write(checkout.join(".git"), &own).unwrap();
    let entry = gitdir_entry(&own);
    let back = fs::read_to_string(entry.join("gitdir")).unwrap();
    fs::write(
        entry.join("gitdir"),
        rig.base.join("elsewhere/.git").display().to_string(),
    )
    .unwrap();
    let ran = rig.ok("person", &["after-merge"]);
    assert!(ran.contains("e2e FAILED on"), "{ran}");
    let failed = rig.events("phase_check_ran").last().unwrap().clone();
    let evidence = rig.ok("person", &["show", failed["evidence"].as_str().unwrap()]);
    assert!(evidence.contains("names another worktree"), "{evidence}");

    // Its own link back, the run passes.
    fs::write(entry.join("gitdir"), back).unwrap();
    let ran = rig.ok("person", &["after-merge"]);
    assert!(ran.contains("e2e passed on"), "{ran}");
}

/// The worktree entry a `.git` file's text names.
fn gitdir_entry(dot_git: &str) -> PathBuf {
    PathBuf::from(dot_git.trim().strip_prefix("gitdir:").unwrap().trim())
}

#[test]
fn a_seat_may_not_run_the_checks_after_merges() {
    let rig = Rig::new("seat", &checks("true"));
    let out = rig.ris("heron", &["after-merge"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("run by ris, with no agent"),
        "{out:?}"
    );
    assert!(rig.events("phase_check_ran").is_empty());
}
