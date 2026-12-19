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
//! failures an auditor is started for, and why `ris phase close` is
//! refused while one has not passed on the phase's last commit.

use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::{CommitHash, ItemId, PhaseId};
use ris_core::state::PhaseCheck;

use crate::project::Loaded;
use crate::schema;
use crate::schema::OnTip;

/// The command that runs the checks after merges, as the person types it.
pub const COMMAND: &str = "ris after-merge";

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

/// The merges of `phase`'s items that landed after `check`'s last run
/// in the phase that passed (from the phase's start where none did), up
/// to the one that made `commit`; every one since, where none made it.
pub fn since(l: &Loaded, phase: PhaseId, check: &str, commit: &CommitHash) -> Vec<ItemId> {
    let from = runs(l, phase, check)
        .rev()
        .find(|r| r.passed)
        .map_or(0, |r| r.at);
    let merges: Vec<(ItemId, &CommitHash)> = l
        .log
        .iter()
        .filter(|e| e.seq > from)
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { item, commit }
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
    let upto = merges
        .iter()
        .position(|(_, c)| *c == commit)
        .map_or(merges.len(), |at| at + 1);
    merges[..upto].iter().map(|(item, _)| *item).collect()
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
                last_run: runs(l, phase, check).last().map(run_json),
                last_passed: runs(l, phase, check)
                    .rev()
                    .find(|r| r.passed)
                    .map(|r| r.commit.clone()),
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

/// A commit as the lines show it (`crate::install::short`).
fn short(c: &CommitHash) -> &str {
    crate::install::short(&c.0)
}

/// The items of `since`, as a line names them.
fn items_said(since: &[ItemId]) -> String {
    if since.is_empty() {
        "no merge since its last pass".to_owned()
    } else {
        since.iter().join(", ")
    }
}

/// Where the check last passed, in words.
fn last_passed_said(s: &schema::AfterMergeCheck) -> String {
    s.last_passed.as_ref().map_or_else(
        || "it has not passed in this phase".to_owned(),
        |c| format!("it last passed on {}", short(c)),
    )
}

/// The line `ris status`, `ris summary` and `ris phase review` give one
/// check that runs after merges.
pub fn line(s: &schema::AfterMergeCheck) -> String {
    let Some(tip) = &s.tip else {
        return format!(
            "after merges: {}: the head of the phase's work cannot be read",
            s.check
        );
    };
    match (s.on_tip, &s.last_run) {
        (OnTip::Passed, _) => format!(
            "after merges: {} passed on {}, the phase's last commit",
            s.check,
            short(tip)
        ),
        (OnTip::Failed, Some(run)) => format!(
            "after merges: {} FAILED on {} ({}), with {}; the auditor is started for it",
            s.check,
            short(tip),
            run.evidence,
            items_said(&run.since)
        ),
        _ => format!(
            "after merges: {} has not run on {} yet, and {}; the supervisor runs it after each merge",
            s.check,
            short(tip),
            last_passed_said(s)
        ),
    }
}

/// The lines for each of `standing`, one each.
pub fn lines(standing: &[schema::AfterMergeCheck]) -> Vec<String> {
    standing.iter().map(line).collect()
}

/// What `ris audit` tells an auditor of the failed runs `failed`: each,
/// with the merges one of which is at fault, and then what to do.
pub fn failed_lines(failed: &[schema::AfterMergeRun]) -> String {
    let each = failed
        .iter()
        .map(|r| {
            format!(
                "after merges: {} FAILED on {} ({}), with {}",
                r.check,
                short(&r.commit),
                r.evidence,
                items_said(&r.since)
            )
        })
        .join("\n");
    format!(
        "{each}\n  next: read the failure (`ris show E-n`) and find the merge at fault among those named; \
         record a higher risk for its files (`ris audit --file <path> --risk high --why \"...\"`) and send \
         its author the finding (`ris send <author> --kind finding --about I-n \"...\"`); where no one merge \
         is the cause, add an item for it (`ris item add \"...\"`)"
    )
}

/// The checks of `standing` that `ris phase close` waits for: those that
/// have not passed on the head of the phase's work, where it can be read.
pub fn unpassed(standing: &[schema::AfterMergeCheck]) -> Vec<&schema::AfterMergeCheck> {
    standing
        .iter()
        .filter(|s| s.tip.is_some() && s.on_tip != OnTip::Passed)
        .collect()
}

/// Why `phase` may not close: a check that runs after merges has not
/// passed on the head of its work. `None` where each has, or the head
/// cannot be read, as in a project not in git, where the closing merge's
/// checks are all there is.
pub fn refusal(phase: PhaseId, standing: &[schema::AfterMergeCheck]) -> Option<String> {
    let open = unpassed(standing);
    let tip = open.first()?.tip.as_ref()?;
    let each = open
        .iter()
        .map(|s| {
            format!(
                "  {}: {} on {}; {}",
                s.check,
                if s.on_tip == OnTip::Failed {
                    "failed"
                } else {
                    "not run yet"
                },
                short(tip),
                last_passed_said(s)
            )
        })
        .join("\n");
    Some(format!(
        "refused: {phase}'s last commit {} has not passed {}, which run after merges\n{each}\n  \
         next: the supervisor runs them after each merge (`ris up` starts it where none is \
         alive), or `{COMMAND}` runs them now, a failed one again on the same commit; \
         a failure of the code is fixed by an item that merges",
        short(tip),
        open.iter().map(|s| s.check.as_str()).join(", ")
    ))
}

#[cfg(test)]
#[path = "tests/after_merge.rs"]
mod tests;
