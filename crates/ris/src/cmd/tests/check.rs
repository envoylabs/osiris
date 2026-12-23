//! The checks command's own functions, against a project of the test's
//! own (`cmd::own`). The checks that run after merges, on `ris
//! after-merge`'s and the hand-over's functions: run by ris and the
//! person only, and named where a hand-over leaves them for after the
//! merge; running them on the phase branch's head is a process's, in
//! `tests/after_merge.rs`. And what `ris scan` gives back, on a store
//! made a git repository; which files are read, and how a line is
//! scanned, is `ris::exits`'s and is tested there.

use ris::project::{Appended, CliError, Project};
use ris_core::command::{Command, Rework, Tag};
use ris_core::ids::{Actor, AgentName, CheckId, ItemId};

use super::{after_merge, left_for_after, scan};
use crate::cmd::own;

/// `made` opened again with `checks` as its checks file.
fn with_checks(made: &Project, checks: &str) -> Project {
    std::fs::write(made.root.join(".osiris/checks.toml"), checks).unwrap();
    Project::open(&made.root).unwrap()
}

/// `ris done` records each check's start and then its run, and `ris
/// after-merge` each check's run in turn: every write after the first
/// is made by a process that has appended. Where a newer ris writes
/// after the first, each stops naming it, and is not handed over to be
/// run from its start.
#[test]
fn a_hand_over_and_the_checks_after_merges_carry_what_they_appended() {
    let p = with_checks(
        &own::project("done-appended"),
        "[checks.passes]\ncommand = \"true\"\n",
    );
    own::open(&p, "the work");
    let heron = AgentName("heron".to_owned());
    own::run(
        &p,
        &Command::ItemAdd {
            goal: p.text("goal", "a task").unwrap(),
            checks: vec![CheckId("passes".to_owned())],
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: Rework::Unstated,
        },
    );
    let claim = Command::Claim {
        item: ItemId(1),
        agent: heron.clone(),
    };
    own::run(&p, &claim);
    own::newer_writes_after(&p, "check_started");
    let plain = ris::style::Styling::PLAIN;
    let none = Appended::none();
    let handed = super::done(&p, &none, &Actor::Agent(heron), ItemId(1), &[], plain);
    own::stopped_having_appended(handed, &["check_started"]);

    let p = with_checks(
        &own::project("after-merge-appended"),
        "[checks.first]\ncommand = \"true\"\nwhen = \"after-merge\"\n\n\
         [checks.second]\ncommand = \"true\"\nwhen = \"after-merge\"\n",
    );
    own::git_repo(&p);
    std::fs::write(p.root.join("notes.txt"), "a line\n").unwrap();
    own::commit(&p, &["notes.txt"], "a note");
    own::open(&p, "the work");
    own::newer_writes_after(&p, "phase_check_ran");
    let ran = after_merge(&p, &Actor::Person, ris::after_merge::Again::No);
    own::stopped_having_appended(ran, &["phase_check_ran"]);
}

#[test]
fn a_seat_may_not_run_the_checks_after_merges() {
    let p = own::project("after-merge-seat");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let why = match after_merge(&p, &heron, ris::after_merge::Again::Failed) {
        Err(e) => e.to_string(),
        Ok(out) => panic!("a seat ran them: {}", out.text),
    };
    assert!(why.contains("run by ris, with no agent"), "{why}");
    assert!(why.contains(ris::after_merge::COMMAND), "{why}");
}

/// With no check left for after merges, the person's run runs nothing
/// and says why, whatever the phase holds.
#[test]
fn with_no_check_after_merges_nothing_is_run() {
    let p = own::project("after-merge-none");
    own::open(&p, "the work");
    let out = after_merge(&p, &Actor::Person, ris::after_merge::Again::Failed).unwrap();
    assert_eq!(
        out.text,
        "after merges: nothing run: no check in .osiris/checks.toml has `when = \"after-merge\"`"
    );
    assert_eq!(out.json["runs"], serde_json::json!([]));
}

#[test]
fn a_hand_over_names_the_checks_it_leaves_for_after_the_merge() {
    assert_eq!(left_for_after(&[]), None);
    assert_eq!(
        left_for_after(&["e2e".to_owned()]).as_deref(),
        Some(
            "left for after the merge: e2e; ris runs it on the phase branch once it lands, \
             and `ris status` says where it stands"
        )
    );
    assert_eq!(
        left_for_after(&["e2e".to_owned(), "bench".to_owned()]).as_deref(),
        Some(
            "left for after the merge: e2e, bench; ris runs them on the phase branch once it \
             lands, and `ris status` says where they stand"
        )
    );
}

/// A scan that read no file is refused, not called clean; a file with
/// nothing in it is clean, counted; a file holding a home path is a
/// leak.
#[test]
fn a_scan_of_nothing_is_not_clean_and_a_clean_file_is_counted() {
    let p = own::project("check-scan");
    own::git_repo(&p);
    let scanned = |path: &str| scan(&p, &[path.to_owned()]);

    std::fs::create_dir_all(p.root.join("empty")).unwrap();
    match scanned("empty") {
        Err(CliError::Other(why)) => {
            assert!(why.starts_with("nothing scanned"), "{why}");
            assert!(!why.contains("clean:"), "{why}");
        }
        Err(other) => panic!("expected nothing scanned, got {other:?}"),
        Ok(out) => panic!(
            "expected an empty directory to be refused, got {}",
            out.text
        ),
    }

    std::fs::write(p.root.join("fine.md"), "nothing to see\n").unwrap();
    let fine = scanned("fine.md").unwrap();
    assert_eq!(fine.text, "clean: 1 file(s) scanned");

    // A home path, assembled at runtime so the literal is never in the
    // tree: the exit scan has no exceptions.
    let home = ["/Us", "ers/someone/notes.txt"].concat();
    std::fs::write(p.root.join("new.md"), format!("see {home}\n")).unwrap();
    assert!(
        matches!(scanned("new.md"), Err(CliError::Leak { .. })),
        "a file holding a home path is a leak"
    );
}
