//! The checks that run after merges (D-249): a check declared with
//! `when = "after-merge"` in `.osiris/checks.toml` is left out of `ris
//! done` and `ris merge`, and run by ris on the head of the open phase's
//! work once a merge lands (`ris after-merge`, which the supervisor
//! starts), one run at a time and on the newest commit, so that merges
//! that land during a run share the next one. Each run is recorded with
//! the commit it ran on (`phase_check_ran`).
//!
//! What is worked out here has no effect: which checks a run on a
//! commit is for, the merges a run's failure is about, where each check
//! stands for `ris status`, `ris summary` and `ris phase review`, the
//! failures an auditor is started for, and which checks `ris phase
//! close` waits for while one has not passed on the phase's last commit.
//! What those commands print of them is built in
//! `crate::render::after_merge`.

use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::{CommitHash, ItemId, PhaseId};
use ris_core::state::PhaseCheck;

use crate::project::Loaded;
use crate::schema;
use crate::schema::OnTip;

/// The command that runs the checks after merges, as the person types it.
pub const COMMAND: &str = "ris after-merge";

/// The variables set for the checks the person's process runs in the
/// project at `root`, the checks after merges and the closing checks of
/// `ris phase close` (`crate::checks::persons_environment`, which makes
/// the home fresh first), beside those of the process that runs them:
/// `CARGO_HOME`, the cargo home of their own
/// (`crate::status::after_merge_cargo_home`), so that a run of the
/// person's, outside any sandbox, builds no dependency
/// source a seat could have changed in the cargo home the seats share
/// (see `crate::runner::cargo_protected`). The Cargo Book's "Cargo Home"
/// page, read 2026-12-27: "You can alter the location of the Cargo home
/// by setting the `CARGO_HOME` environmental variable".
pub fn environment(root: &std::path::Path) -> Vec<(&'static str, std::path::PathBuf)> {
    vec![("CARGO_HOME", crate::status::after_merge_cargo_home(root))]
}

/// The runs of `check` in `phase`, oldest first.
fn runs<'a>(
    l: &'a Loaded,
    phase: PhaseId,
    check: &'a str,
) -> impl DoubleEndedIterator<Item = &'a PhaseCheck> + 'a {
    l.state
        .phase_checks
        .get(&phase)
        .into_iter()
        .flatten()
        .filter(move |r| r.check.0 == check)
}

/// The latest run of `check` in `phase` on the commit `tip`, if it has
/// one there.
fn latest_on<'a>(
    l: &'a Loaded,
    phase: PhaseId,
    check: &'a str,
    tip: &CommitHash,
) -> Option<&'a PhaseCheck> {
    runs(l, phase, check).rev().find(|r| &r.commit == tip)
}

/// The latest run of `check` in `phase` that passed, if one did.
fn latest_passed<'a>(l: &'a Loaded, phase: PhaseId, check: &'a str) -> Option<&'a PhaseCheck> {
    runs(l, phase, check).rev().find(|r| r.passed)
}

/// The latest run of `check` in `phase`, if it has run: the one run of
/// the check a view lists ([`standing`]), and so the one whose evidence
/// the window holds (`crate::records`).
pub fn last_run<'a>(l: &'a Loaded, phase: PhaseId, check: &'a str) -> Option<&'a PhaseCheck> {
    runs(l, phase, check).last()
}

/// A run as the JSON gives it.
pub fn run_json(r: &PhaseCheck) -> schema::AfterMergeRun {
    schema::AfterMergeRun {
        check: r.check.0.clone(),
        commit: r.commit.clone(),
        passed: r.passed,
        evidence: r.evidence,
        since: r.since.clone(),
    }
}

/// The checks of `checks` with no run on `tip` recorded in `phase`: what
/// the supervisor starts a run on `tip` for, in the order given. A check
/// that failed there is not among them, so a failure is not run again
/// and again with nothing changed.
pub fn due(l: &Loaded, phase: PhaseId, checks: &[String], tip: &CommitHash) -> Vec<String> {
    to_run(l, phase, checks, tip, Again::No)
}

/// Whether a run takes again the checks whose latest run on the commit
/// failed: the person's `ris after-merge` does, so that a failure that
/// was not the code's (a test that timed out under load, a checkout that
/// failed) can be cleared on the same commit; the supervisor's does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Failed,
    No,
}

/// The checks of `checks` a run on `tip` in `phase` is for, in the order
/// given: those with no run there, and with [`Again::Failed`] those
/// whose latest run there failed.
pub fn to_run(
    l: &Loaded,
    phase: PhaseId,
    checks: &[String],
    tip: &CommitHash,
    again: Again,
) -> Vec<String> {
    checks
        .iter()
        .filter(|check| match latest_on(l, phase, check, tip) {
            None => true,
            Some(r) => !r.passed && again == Again::Failed,
        })
        .cloned()
        .collect()
}

/// The merges of `phase`'s items that landed after the one that made
/// the commit `check`'s last run in the phase that passed ran on (from
/// the phase's start where none passed, or no merge made that commit),
/// up to the one that made `commit`; every one since, where none made
/// it. The count is from the commit the pass ran on and not from when
/// the pass was recorded: a run takes the head when it starts and
/// records its result when it ends, and a merge that lands in between
/// is not in the tree that passed.
pub fn since(l: &Loaded, phase: PhaseId, check: &str, commit: &CommitHash) -> Vec<ItemId> {
    let merges: Vec<(ItemId, &CommitHash)> = l
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { item, commit, .. }
                if l.state
                    .items
                    .get(item)
                    .is_some_and(|i| i.phase == Some(phase)) =>
            {
                Some((*item, commit))
            }
            _ => None,
        })
        .collect();
    // How many of the merges, oldest first, are in the tree of `c`.
    let made = |c: &CommitHash| merges.iter().position(|(_, by)| *by == c).map(|at| at + 1);
    let from = latest_passed(l, phase, check)
        .and_then(|r| made(&r.commit))
        .unwrap_or(0);
    let upto = made(commit).unwrap_or(merges.len());
    merges
        .get(from..upto)
        .unwrap_or_default()
        .iter()
        .map(|(item, _)| *item)
        .collect()
}

/// Where each of `checks` stands in `phase` on `tip`, the head of its
/// work (`None` where it cannot be read), in the order given.
pub fn standing(
    l: &Loaded,
    phase: PhaseId,
    checks: &[String],
    tip: Option<&CommitHash>,
) -> Vec<schema::AfterMergeCheck> {
    checks
        .iter()
        .map(|check| {
            let on_tip = tip.and_then(|t| latest_on(l, phase, check, t));
            schema::AfterMergeCheck {
                check: check.clone(),
                on_tip: match on_tip {
                    Some(r) if r.passed => OnTip::Passed,
                    Some(_) => OnTip::Failed,
                    None => OnTip::Waiting,
                },
                tip: tip.cloned(),
                last_run: last_run(l, phase, check).map(run_json),
                last_passed: latest_passed(l, phase, check).map(|r| r.commit.clone()),
            }
        })
        .collect()
}

/// The latest run of each check in `phase`, where it failed and was
/// recorded after event `after`: the failures an auditor whose latest
/// run started at `after` has not seen, in the order recorded.
pub fn failed_after(l: &Loaded, phase: PhaseId, after: u64) -> Vec<&PhaseCheck> {
    l.state
        .phase_checks
        .get(&phase)
        .into_iter()
        .flatten()
        .rev()
        .unique_by(|r| &r.check)
        .filter(|r| !r.passed && r.at > after)
        .sorted_by_key(|r| r.at)
        .collect()
}

/// The checks of `standing` that `ris phase close` waits for: those that
/// have not passed on the head of the phase's work, where it can be read.
pub fn unpassed(standing: &[schema::AfterMergeCheck]) -> Vec<&schema::AfterMergeCheck> {
    standing
        .iter()
        .filter(|s| s.tip.is_some() && s.on_tip != OnTip::Passed)
        .collect()
}

#[cfg(test)]
#[path = "tests/after_merge.rs"]
mod tests;
