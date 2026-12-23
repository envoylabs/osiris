//! What is said of the checks that run after merges (`crate::after_merge`),
//! stated once: the line `ris status`, `ris summary` and `ris phase
//! review` give each check, what `ris audit` tells an auditor of the
//! failed runs, and why `ris phase close` is refused.

use itertools::Itertools;
use ris_core::ids::{CommitHash, EvidenceId, ItemId, PhaseId};

use crate::after_merge::COMMAND;
use crate::schema;
use crate::schema::OnTip;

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

/// The line for a run of `check` that failed on `commit`, with its
/// evidence and the merges `since` it is about.
fn failed_said(check: &str, commit: &CommitHash, evidence: EvidenceId, since: &[ItemId]) -> String {
    format!(
        "after merges: {check} FAILED on {} ({evidence}), with {}",
        short(commit),
        items_said(since)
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
            "{}; the auditor is started for it",
            failed_said(&s.check, tip, run.evidence, &run.since)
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

/// What `ris after-merge` prints once it has run the checks: where each
/// stands, after a line saying so where the worktree they ran in was
/// removed and made again (`remade`).
pub fn ran(remade: bool, standing: &[schema::AfterMergeCheck]) -> String {
    let remade_said = remade.then(|| {
        format!(
            "after merges: {} had no mark that ris made it, so it was removed and made again",
            crate::status::after_merge_dir(std::path::Path::new("")).display()
        )
    });
    remade_said.into_iter().chain(lines(standing)).join("\n")
}

/// What `ris audit` tells an auditor of the failed runs `failed`: each,
/// with the merges one of which is at fault, and then what to do.
pub fn failed_lines(failed: &[schema::AfterMergeRun]) -> String {
    let each = failed
        .iter()
        .map(|r| failed_said(&r.check, &r.commit, r.evidence, &r.since))
        .join("\n");
    format!(
        "{each}\n  next: read the failure (`ris show E-n`) and find the merge at fault among those named; \
         record a higher risk for its files (`ris audit --file <path> --risk high --reason \"...\"`) and send \
         its author the finding (`ris send <author> --kind finding --about I-n \"...\"`); where no one merge \
         is the cause, add an item for it (`ris item add \"...\"`)"
    )
}

/// Why `phase` may not close: the checks of `open`, which run after
/// merges, have not passed on the head of its work. `open` is what
/// `crate::after_merge::unpassed` gives, so each check in it carries
/// that head as its tip.
pub fn refusal(phase: PhaseId, open: &[&schema::AfterMergeCheck]) -> String {
    let tip = open.first().and_then(|s| s.tip.as_ref()).map_or("", short);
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
                tip,
                last_passed_said(s)
            )
        })
        .join("\n");
    format!(
        "refused: {phase}'s last commit {} has not passed {}, which run after merges\n{each}\n  \
         next: the supervisor runs them after each merge (`ris up` starts it where none is \
         alive), or `{COMMAND}` runs them now, a failed one again on the same commit; \
         a failure of the code is fixed by an item that merges",
        tip,
        open.iter().map(|s| s.check.as_str()).join(", ")
    )
}
