//! Checks: `ris check`, `ris scan`, `ris done`, and the runs a merge is
//! held to.

use std::path::PathBuf;

use ris::checks;
use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, CheckId, EvidenceId, ItemId};

use super::agent_only;

/// `ris check`: run the named checks here, or all of them, recording
/// nothing.
pub(crate) fn check(p: &Project, names: &[String]) -> Result<Output, CliError> {
    let names: Vec<String> = if names.is_empty() {
        p.checks.checks.keys().cloned().collect()
    } else {
        names.to_vec()
    };
    let mut lines = Vec::new();
    let mut results = Vec::new();
    for name in &names {
        let check = p.checks.checks.get(name).cloned().ok_or_else(|| {
            CliError::Config(format!("check `{name}` is not in .osiris/checks.toml"))
        })?;
        let (passed, output) = checks::run_check_quietly(&p.work, &check)?;
        if passed {
            lines.push(format!("{name}: {}", ris::style::passed("passed")));
        } else {
            lines.push(format!("{name}: {}", ris::style::failed("FAILED")));
            let tail: Vec<&str> = output.lines().rev().take(20).collect();
            for l in tail.into_iter().rev() {
                lines.push(format!("  | {l}"));
            }
        }
        results.push(schema::CheckResult {
            check: name.clone(),
            passed,
        });
    }
    if results.iter().any(|r| !r.passed) {
        return Err(CliError::CheckFailed { lines });
    }
    Ok(Output::of(
        lines.join("\n"),
        &schema::Checks { checks: results },
    ))
}

/// `ris scan`: scan the files git tracks or would pick up, or the paths
/// named, as `ris merge` scans a commit. Scanning no files is an error,
/// not a clean result.
pub(crate) fn scan(p: &Project, paths: &[String]) -> Result<Output, CliError> {
    let files = ris::exits::files_to_scan(&p.work, paths)?;
    if files.is_empty() {
        return Err(CliError::Other(
            "nothing scanned: no files matched, so there is nothing to call clean\n  \
             next: name the files or directories to scan"
                .into(),
        ));
    }
    let hits = ris::exits::scan_files(&p.work, &files, &p.policy)?;
    if !hits.is_empty() {
        return Err(CliError::Leak {
            what: "the working tree".into(),
            hits,
        });
    }
    Ok(Output::of(
        format!("clean: {} file(s) scanned", files.len()),
        &schema::Scanned {
            files: files.len(),
            hits: Vec::new(),
        },
    ))
}

/// `ris done`: run the item's checks and, when all pass, record it done
/// with their output and the files named as evidence.
pub(crate) fn done(
    p: &mut Project,
    actor: &Actor,
    item: ItemId,
    evidence: &[PathBuf],
) -> Result<Output, CliError> {
    let agent = agent_only(actor)?;
    let l = p.load()?;
    let names: Vec<String> = l
        .state
        .items
        .get(&item)
        .ok_or(CliError::Refused(ris_core::Refusal::UnknownItem(item)))?
        .checks
        .iter()
        .map(ToString::to_string)
        .collect();
    let CheckRuns {
        lines,
        evidence: mut ids,
        failed,
    } = run_checks(p, item, &names)?;
    for file in evidence {
        ids.push(p.evidence.put_file(file)?);
    }
    if !failed.is_empty() {
        return Err(CliError::ChecksFailed {
            item,
            stage: "done",
            failed,
            lines,
        });
    }
    let (_, _) = p.run(&Command::Done {
        item,
        by: agent,
        evidence: ids.clone(),
    })?;
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let commit_hint = if p.config.trailers {
        format!(
            "commit with `Item: {item}` and `Agent: {}` as trailers",
            p.actor()?.to_string().trim_start_matches("agent ")
        )
    } else {
        "commit it as one commit".to_owned()
    };
    text.push_str(&format!(
        "{item} done with {} piece(s) of evidence\n  next: {commit_hint}, then `ris merge {item}`",
        ids.len()
    ));
    Ok(Output::of(
        text,
        &schema::Done {
            item,
            evidence: ids,
        },
    ))
}

/// What running an item's checks produced.
struct CheckRuns {
    /// One line per check, for printing.
    lines: Vec<String>,
    /// Every run's evidence, passed or not.
    evidence: Vec<EvidenceId>,
    /// The checks that failed, with their evidence.
    failed: Vec<(String, EvidenceId)>,
}

/// Run the named checks against `item`, recording each run in the log
/// and returning the lines to print, the evidence ids, and the names
/// and evidence of any that failed.
fn run_checks(p: &mut Project, item: ItemId, names: &[String]) -> Result<CheckRuns, CliError> {
    let mut lines = Vec::new();
    let mut ids = Vec::new();
    let mut failed = Vec::new();
    for name in names {
        let Some(check) = p.checks.checks.get(name) else {
            return Err(CliError::Config(format!(
                "check `{name}` is not in .osiris/checks.toml"
            )));
        };
        let check = check.clone();
        let outcome = checks::run_check(&p.work, name, &check, &p.evidence)?;
        p.run(&Command::CheckRan {
            item,
            check: CheckId(name.clone()),
            passed: outcome.passed,
            evidence: outcome.evidence,
        })?;
        lines.push(format!(
            "{item}: check {name} {} ({})",
            if outcome.passed {
                ris::style::passed("passed")
            } else {
                ris::style::failed("FAILED")
            },
            outcome.evidence
        ));
        ids.push(outcome.evidence);
        if !outcome.passed {
            failed.push((outcome.name, outcome.evidence));
        }
    }
    Ok(CheckRuns {
        lines,
        evidence: ids,
        failed,
    })
}

/// Everything a commit must pass before it merges: its trailers, the
/// exit scan, and every project check, run in the caller's worktree.
/// Returns the per-check lines.
pub(super) fn vet_and_check(
    p: &mut Project,
    item: ItemId,
    author: &str,
    commit: &str,
) -> Result<Vec<String>, super::merge::LandingError> {
    let message = checks::commit_message(&p.work, commit)?;
    if p.config.trailers {
        checks::require_trailer(&message, item, commit).map_err(super::merge::form)?;
        checks::require_agent_trailer(&message, author, commit).map_err(super::merge::form)?;
    }
    let hits = ris::exits::scan_commit(&p.work, commit, &message, &p.policy)?;
    if !hits.is_empty() {
        return Err(CliError::Leak {
            what: format!("commit {}", &commit[..commit.len().min(12)]),
            hits,
        }
        .into());
    }
    let names: Vec<String> = p.checks.checks.keys().cloned().collect();
    let CheckRuns { lines, failed, .. } = run_checks(p, item, &names)?;
    if !failed.is_empty() {
        return Err(CliError::ChecksFailed {
            item,
            stage: "merged",
            failed,
            lines,
        }
        .into());
    }
    Ok(lines)
}
