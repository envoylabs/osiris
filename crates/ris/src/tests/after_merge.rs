//! The rules of the checks that run after merges, against a real store:
//! a project of the test's own, changed through the core's commands as
//! the shell would change it. No check runs and no git is read: the
//! commits are names the test gives.

use crate::project::writes as own;
use crate::project::writes::run;
use ris_core::command::Command;
use ris_core::ids::{AgentName, CheckId, EvidenceId, Hash, ItemId};

use super::*;
use crate::project::Project;
use crate::render::after_merge::{line, ran as ran_said, refusal};

/// A run whose worktree had no mark that ris made it says that it was
/// removed and made again, before where each check stands; one that
/// found the mark says nothing of it.
#[test]
fn a_run_says_where_its_worktree_had_no_mark_and_was_made_again() {
    assert_eq!(
        ran_said(true, &[]),
        "after merges: .osiris/after-merge had no mark that ris made it, so it was removed and made again"
    );
    assert_eq!(ran_said(false, &[]), "");
}

/// The checks after merges build with a cargo home that every seat is
/// denied, whatever its grants: were it the seats' shared home, the
/// person's run, outside any sandbox, would build dependency sources a
/// seat could have changed there.
#[test]
fn the_checks_after_merges_build_with_a_cargo_home_no_seat_may_write() {
    let root = crate::scratch::dir("after-merge-persons-cargo-home");
    let env = crate::checks::persons_environment(&root).unwrap();
    let home = env
        .iter()
        .find(|(k, _)| *k == "CARGO_HOME")
        .map(|(_, v)| v.clone());
    assert_eq!(
        home.as_deref(),
        Some(root.join(".osiris/after-merge-cargo").as_path())
    );
    let denied = crate::runner::protected(
        &root,
        &root.join(".osiris/OSIRIS.md"),
        &root.with_file_name("after-merge-persons-cargo-home-rook"),
    );
    for (_, path) in &env {
        assert!(denied.contains(path), "{} in {denied:?}", path.display());
    }
}

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open.
fn project(name: &str) -> Project {
    let dir = crate::scratch::dir(&format!("after-merge-{name}"));
    own::in_phase(&dir)
}

fn commit(name: &str) -> CommitHash {
    CommitHash(name.to_owned())
}

fn evidence(n: u8) -> EvidenceId {
    EvidenceId(Hash([n; 32]))
}

/// Add an item and take it through to its merge as `made`, the commit
/// its merge made: its id.
fn merged(p: &Project, made: &str) -> ItemId {
    own::add(p, made);
    let item = *p.load().unwrap().state.items.last().unwrap().0;
    let rook = AgentName("rook".to_owned());
    run(
        p,
        &Command::Claim {
            item,
            agent: rook.clone(),
        },
    );
    run(
        p,
        &Command::Done {
            item,
            by: rook,
            evidence: vec![evidence(0)],
        },
    );
    run(
        p,
        &Command::Merge {
            item,
            commit: commit(made),
            lines: None,
        },
    );
    item
}

/// Record a run of `check` on `on` that `passed` or not, with the merges
/// since its last pass as the shell works them out.
fn ran(p: &Project, check: &str, on: &str, passed: bool) {
    let l = p.load().unwrap();
    let phase = l.state.open_phase().unwrap().id;
    run(
        p,
        &Command::PhaseCheckRan {
            check: CheckId(check.to_owned()),
            commit: commit(on),
            passed,
            evidence: evidence(1),
            since: since(&l, phase, check, &commit(on)),
        },
    );
}

fn phase(p: &Project) -> PhaseId {
    p.load().unwrap().state.open_phase().unwrap().id
}

fn e2e() -> Vec<String> {
    vec!["e2e".to_owned()]
}

#[test]
fn a_check_is_due_on_a_commit_until_it_has_run_there() {
    let p = project("due");
    merged(&p, "c1");
    let ph = phase(&p);
    assert_eq!(due(&p.load().unwrap(), ph, &e2e(), &commit("c1")), e2e());
    ran(&p, "e2e", "c1", false);
    // Run once on a commit, it is not run there again, failed or not.
    assert!(due(&p.load().unwrap(), ph, &e2e(), &commit("c1")).is_empty());
    merged(&p, "c2");
    assert_eq!(due(&p.load().unwrap(), ph, &e2e(), &commit("c2")), e2e());
}

#[test]
fn a_failed_check_is_run_again_on_its_commit_only_when_asked() {
    let p = project("again");
    merged(&p, "c1");
    let ph = phase(&p);
    let checks = vec!["e2e".to_owned(), "other".to_owned()];
    ran(&p, "e2e", "c1", false);
    ran(&p, "other", "c1", true);
    let l = p.load().unwrap();
    // The supervisor's run leaves the failure as it is.
    assert!(to_run(&l, ph, &checks, &commit("c1"), Again::No).is_empty());
    // The person's runs it again, and not the one that passed.
    assert_eq!(to_run(&l, ph, &checks, &commit("c1"), Again::Failed), e2e());
    // Once it passes there, nothing is left to run again.
    ran(&p, "e2e", "c1", true);
    let l = p.load().unwrap();
    assert!(to_run(&l, ph, &checks, &commit("c1"), Again::Failed).is_empty());
    assert_eq!(
        standing(&l, ph, &e2e(), Some(&commit("c1")))[0].on_tip,
        OnTip::Passed
    );
}

#[test]
fn a_failure_names_the_merges_since_the_last_pass_up_to_its_commit() {
    let p = project("since");
    let first = merged(&p, "c1");
    ran(&p, "e2e", "c1", true);
    let a = merged(&p, "c2");
    let b = merged(&p, "c3");
    // A merge that lands while the run goes is not in the tree it ran on.
    let later = merged(&p, "c4");
    let l = p.load().unwrap();
    let ph = phase(&p);
    assert_eq!(since(&l, ph, "e2e", &commit("c3")), vec![a, b]);
    // With no pass, every merge of the phase since its start.
    assert_eq!(since(&l, ph, "other", &commit("c1")), vec![first]);
    // A commit no merge made: every merge since the last pass.
    assert_eq!(
        since(&l, ph, "e2e", &commit("elsewhere")),
        vec![a, b, later]
    );
}

#[test]
fn a_merge_that_lands_while_a_run_passes_is_named_by_the_next_failure() {
    let p = project("since-during");
    merged(&p, "c1");
    // The run takes c1; a merge lands while it goes, and its pass is
    // recorded after that merge.
    let during = merged(&p, "c2");
    ran(&p, "e2e", "c1", true);
    let l = p.load().unwrap();
    let ph = phase(&p);
    assert_eq!(since(&l, ph, "e2e", &commit("c2")), vec![during]);
    // The failure on c2 is recorded with it.
    ran(&p, "e2e", "c2", false);
    let l = p.load().unwrap();
    assert_eq!(
        standing(&l, ph, &e2e(), Some(&commit("c2")))[0]
            .last_run
            .as_ref()
            .unwrap()
            .since,
        vec![during]
    );
}

#[test]
fn a_pass_on_a_commit_no_merge_made_counts_from_the_phase_start() {
    let p = project("since-unmade");
    let first = merged(&p, "c1");
    ran(&p, "e2e", "elsewhere", true);
    let second = merged(&p, "c2");
    let l = p.load().unwrap();
    assert_eq!(
        since(&l, phase(&p), "e2e", &commit("c2")),
        vec![first, second]
    );
}

#[test]
fn standing_reads_the_run_on_the_tip_and_the_last_pass() {
    let p = project("standing");
    merged(&p, "c1");
    ran(&p, "e2e", "c1", true);
    let item = merged(&p, "c2");
    ran(&p, "e2e", "c2", false);
    let l = p.load().unwrap();
    let ph = phase(&p);
    let on_c2 = standing(&l, ph, &e2e(), Some(&commit("c2")));
    assert_eq!(on_c2[0].on_tip, OnTip::Failed);
    assert_eq!(on_c2[0].last_passed, Some(commit("c1")));
    assert_eq!(on_c2[0].last_run.as_ref().unwrap().since, vec![item]);
    assert!(
        line(&on_c2[0]).contains("FAILED on c2"),
        "{}",
        line(&on_c2[0])
    );
    let on_c3 = standing(&l, ph, &e2e(), Some(&commit("c3")));
    assert_eq!(on_c3[0].on_tip, OnTip::Waiting);
    let on_c1 = standing(&l, ph, &e2e(), Some(&commit("c1")));
    assert_eq!(on_c1[0].on_tip, OnTip::Passed);
    // The JSON gives each as the word it is called by.
    assert_eq!(
        [OnTip::Passed, OnTip::Failed, OnTip::Waiting].map(|s| serde_json::to_value(s).unwrap()),
        ["passed", "failed", "waiting"]
    );
}

#[test]
fn the_close_is_refused_until_the_check_passes_on_the_tip() {
    let p = project("refusal");
    merged(&p, "c1");
    ran(&p, "e2e", "c1", true);
    merged(&p, "c2");
    ran(&p, "e2e", "c2", false);
    let ph = phase(&p);
    let l = p.load().unwrap();
    let on_c2 = standing(&l, ph, &e2e(), Some(&commit("c2")));
    let open = unpassed(&on_c2);
    assert_eq!(open.iter().map(|s| s.check.as_str()).collect_vec(), ["e2e"]);
    let why = refusal(ph, &open);
    // The head it cites is the one each unpassed check carries.
    assert!(why.contains("last commit c2 has not passed"), "{why}");
    assert!(why.contains("e2e: failed on c2;"), "{why}");
    assert!(why.contains("has not passed e2e"), "{why}");
    assert!(why.contains("it last passed on c1"), "{why}");
    assert!(why.contains(COMMAND), "{why}");
    assert!(
        why.contains("a failed one again on the same commit"),
        "{why}"
    );
    merged(&p, "c3");
    ran(&p, "e2e", "c3", true);
    let l = p.load().unwrap();
    assert!(unpassed(&standing(&l, ph, &e2e(), Some(&commit("c3")))).is_empty());
    // With no head to read (not in git), the close does not wait on it.
    assert!(unpassed(&standing(&l, ph, &e2e(), None)).is_empty());
}

#[test]
fn an_auditor_is_told_of_a_failure_after_its_run_started_until_a_pass() {
    let p = project("failed");
    merged(&p, "c1");
    ran(&p, "e2e", "c1", false);
    let ph = phase(&p);
    let l = p.load().unwrap();
    let at = l.state.len;
    assert_eq!(failed_after(&l, ph, 0).len(), 1);
    // A failure from before the auditor's run started is one it has seen.
    assert!(failed_after(&l, ph, at).is_empty());
    merged(&p, "c2");
    ran(&p, "e2e", "c2", true);
    assert!(failed_after(&p.load().unwrap(), ph, 0).is_empty());
}
