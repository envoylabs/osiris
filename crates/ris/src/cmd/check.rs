//! Checks: `ris check`, `ris scan`, `ris done`, the runs a merge is held
//! to, and `ris after-merge`, the checks that run after merges.

use std::path::{Path, PathBuf};

use itertools::Itertools;
use ris::checks;
use ris::config::CheckConfig;
use ris::project::{Appended, CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::ids::{Actor, CheckId, CommitHash, EvidenceId, ItemId, PhaseId};
use ris_core::primitives::{CheckStage, ItemState};

use super::agent_only;

/// `ris check`: run the named checks here, or all of them, recording
/// nothing. Each check's line is written with `styling`.
pub(crate) fn check(p: &Project, names: &[String], styling: Styling) -> Result<Output, CliError> {
    let names: Vec<String> = if names.is_empty() {
        p.checks.checks.keys().cloned().collect()
    } else {
        names.to_vec()
    };
    let ran = names
        .iter()
        .map(|name| {
            let check = named_check(p, name)?;
            let (passed, output) = checks::run_check_quietly(&p.work, &check)?;
            let result = schema::CheckResult {
                check: name.clone(),
                passed,
            };
            Ok((ran_lines(name, passed, &output, styling), result))
        })
        .collect::<Result<Vec<_>, CliError>>()?;
    let (lines, results): (Vec<Vec<String>>, Vec<schema::CheckResult>) = ran.into_iter().unzip();
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    if results.iter().any(|r| !r.passed) {
        return Err(CliError::CheckFailed { lines });
    }
    Ok(Output::of(
        lines.join("\n"),
        &schema::Checks { checks: results },
    ))
}

/// The check `name` as `p`'s checks file declares it, refused where the
/// file has no check of that name.
fn named_check(p: &Project, name: &str) -> Result<CheckConfig, CliError> {
    p.checks.named(name).cloned().map_err(CliError::Config)
}

/// What `ris check` prints of one run of the check `name`: that it
/// passed, or that it failed with the last twenty lines of its `output`,
/// written with `styling`.
fn ran_lines(name: &str, passed: bool, output: &str, styling: Styling) -> Vec<String> {
    if passed {
        return vec![format!("{name}: {}", styling.passed("passed"))];
    }
    let tail: Vec<&str> = output.lines().rev().take(20).collect();
    std::iter::once(format!("{name}: {}", styling.failed("FAILED")))
        .chain(tail.into_iter().rev().map(|l| format!("  | {l}")))
        .collect()
}

/// `ris after-merge`: run each check that runs after merges and has not
/// run on the head of the open phase's work, and with `again` each whose
/// latest run there failed, there, in a worktree of its own, and record
/// each run with the commit. The supervisor starts it after each merge,
/// without `again`; the person runs it with. One goes at a time: one
/// started while another goes runs nothing, and the supervisor starts
/// the next once that one ends, on the newest commit.
pub(crate) fn after_merge(
    p: &Project,
    actor: &Actor,
    again: ris::after_merge::Again,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(format!(
            "refused: the checks that run after merges are run by ris, with no agent\n  \
             next: the supervisor runs them after each merge, and `ris status` says where they stand; \
             the person may run `{}`",
            ris::after_merge::COMMAND
        )));
    }
    std::fs::create_dir_all(p.runs_dir())?;
    let Some(held) = ris::lock::own(&ris::status::after_merge_lock_file(p))? else {
        return Ok(none_ran(None, "another run of them is going"));
    };
    ris::awake::hold_own(&p.config.runner);
    let ran = after_merge_held(p, again);
    ris::lock::let_go(held)?;
    ran
}

/// What `ris after-merge` does while it holds the lock: the runs on the
/// head of the open phase's work that `again` asks for
/// (`ris::after_merge::to_run`), each recorded.
fn after_merge_held(p: &Project, again: ris::after_merge::Again) -> Result<Output, CliError> {
    let checks = p.checks.after_merge();
    let l = p.load()?;
    let Some(phase) = l.state.open_phase().map(|phase| phase.id) else {
        return Ok(none_ran(None, "no phase is open"));
    };
    if checks.is_empty() {
        return Ok(none_ran(
            None,
            "no check in .osiris/checks.toml has `when = \"after-merge\"`",
        ));
    }
    let Some(tip) = ris::review::tip(p, &l) else {
        return Ok(none_ran(
            None,
            "the head of the phase's work cannot be read: the project is not in git",
        ));
    };
    let due = ris::after_merge::to_run(&l, phase, &checks, &tip, again);
    if due.is_empty() {
        return Ok(none_ran(
            Some(tip),
            match again {
                ris::after_merge::Again::Failed => {
                    "each has passed on the head of the phase's work already"
                }
                ris::after_merge::Again::No => {
                    "each has run on the head of the phase's work already"
                }
            },
        ));
    }
    let dir = ris::status::after_merge_dir(&p.root);
    let remade = remove_unmarked(&dir, &ris::status::after_merge_mark(&p.root))?;
    fresh_cargo_home(&p.root)?;
    let checkout = ris::checkout::detached(&p.root, &dir, &tip.0).and_then(|()| {
        std::fs::write(ris::status::after_merge_mark(&p.root), "").map_err(|e| e.to_string())
    });
    let (runs, appended) =
        ris::project::try_each_after(&Appended::none(), &due, |appended, name| {
            let unready = checkout.as_ref().err();
            run_after_merge(p, appended, phase, name, &tip, &dir, unready)
        })?;
    let l = p.load_after(&appended)?;
    let standing = ris::after_merge::standing(&l, phase, &due, Some(&tip));
    Ok(Output::of(
        ris::render::after_merge::ran(remade, &standing),
        &schema::AfterMergeRan {
            commit: Some(tip),
            runs,
            none_because: None,
            remade,
        },
    ))
}

/// Remove `dir`, a directory the checks after merges use, where it is
/// there without `mark`, the file ris writes in it once it has made it,
/// so that it is made again: one made before seats were denied it may
/// hold what a seat planted there (in the worktree, its build cache,
/// which `git clean` keeps as ignored). Whether it was removed.
fn remove_unmarked(dir: &Path, mark: &Path) -> std::io::Result<bool> {
    let unmarked = dir.exists() && !mark.exists();
    if unmarked {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(unmarked)
}

/// Make the cargo home the checks after merges build with, in the project
/// at `root` (`ris::status::after_merge_cargo_home`), where it is not
/// there or was not made by ris, and mark it as made.
fn fresh_cargo_home(root: &Path) -> std::io::Result<()> {
    let home = ris::status::after_merge_cargo_home(root);
    let mark = ris::status::after_merge_cargo_mark(root);
    remove_unmarked(&home, &mark)?;
    std::fs::create_dir_all(&home)?;
    std::fs::write(&mark, "")
}

/// What `ris after-merge` says when it runs nothing, on `commit` where
/// it read one, and `why`.
fn none_ran(commit: Option<CommitHash>, why: &str) -> Output {
    Output::of(
        format!("after merges: nothing run: {why}"),
        &schema::AfterMergeRan {
            commit,
            runs: Vec::new(),
            none_because: Some(why.to_owned()),
            remade: false,
        },
    )
}

/// Run the check `name`, which runs after merges, on `tip` in `phase`,
/// in the worktree at `dir`, and record the run with the merges since
/// its last pass. Where `tip` could not be checked out there
/// (`unready`, what git said), the run fails, and its evidence says why.
/// `appended` is what the process had appended before; what it has
/// appended with the run recorded is given back beside the run.
fn run_after_merge(
    p: &Project,
    appended: &Appended,
    phase: PhaseId,
    name: &str,
    tip: &CommitHash,
    dir: &Path,
    unready: Option<&String>,
) -> Result<(schema::AfterMergeRun, Appended), CliError> {
    let check = named_check(p, name)?;
    let (passed, evidence) = match unready {
        None => {
            let env = ris::after_merge::environment(&p.root);
            let outcome = checks::run_check(dir, name, &check, &env, &p.evidence)?;
            (outcome.passed, outcome.evidence)
        }
        Some(why) => (
            false,
            p.evidence.put(
                format!(
                    "check: {name}\ncommand: {}\n\nnot run: {} could not be checked out to run it in:\n{why}\n",
                    check.command, tip
                )
                .as_bytes(),
            )?,
        ),
    };
    let since = ris::after_merge::since(&p.load_after(appended)?, phase, name, tip);
    let (_, _, appended) = p.run_after(
        appended,
        &Command::PhaseCheckRan {
            check: CheckId(name.to_owned()),
            commit: tip.clone(),
            passed,
            evidence,
            since: since.clone(),
        },
    )?;
    let run = schema::AfterMergeRun {
        check: name.to_owned(),
        commit: tip.clone(),
        passed,
        evidence,
        since,
    };
    Ok((run, appended))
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
/// with their output and the files named as evidence. What it says, each
/// check's line written with `styling`, and what the process has
/// appended with the item recorded done, `appended` being what it had
/// before.
pub(crate) fn done(
    p: &Project,
    appended: &Appended,
    actor: &Actor,
    item: ItemId,
    evidence: &[PathBuf],
    styling: Styling,
) -> Result<(Output, Appended), CliError> {
    let agent = agent_only(actor)?;
    let l = p.load_after(appended)?;
    let named: Vec<String> = l
        .state
        .items
        .get(&item)
        .ok_or(CliError::Refused(ris_core::Refusal::UnknownItem(item)))?
        .checks
        .iter()
        .map(ToString::to_string)
        .collect();
    let (names, after) = p.checks.split(&named);
    let (runs, appended) = run_checks(p, appended, item, &names, CheckStage::Done, styling)?;
    let lines: Vec<String> = runs
        .lines
        .into_iter()
        .chain(left_for_after(&after))
        .collect();
    let files = evidence
        .iter()
        .map(|file| p.evidence.put_file(file))
        .collect::<Result<Vec<_>, _>>()?;
    let ids: Vec<EvidenceId> = runs.evidence.into_iter().chain(files).collect();
    if !runs.failed.is_empty() {
        return Err(CliError::ChecksFailed {
            item,
            stage: CheckStage::Done,
            failed: runs.failed,
            lines,
        });
    }
    let (_, _, appended) = p.run_after(
        &appended,
        &Command::Done {
            item,
            by: agent,
            evidence: ids.clone(),
        },
    )?;
    let said = format!(
        "{item} done with {} piece(s) of evidence; its merge follows",
        ids.len()
    );
    let text = lines.into_iter().chain([said]).join("\n");
    let data = schema::Done {
        item,
        evidence: ids,
    };
    Ok((Output::of(text, &data), appended))
}

/// The line that names the checks left for after the merge, which ris
/// runs on the phase branch once it lands; none where there are none.
fn left_for_after(after: &[String]) -> Option<String> {
    let (them, they) = if after.len() == 1 {
        ("it", "it stands")
    } else {
        ("them", "they stand")
    };
    (!after.is_empty()).then(|| {
        format!(
            "left for after the merge: {}; ris runs {them} on the phase branch once it lands, and `ris status` says where {they}",
            after.join(", "),
        )
    })
}

/// The work of a hand-over (`ris done`), in its worker: the item's checks
/// on the commit handed over, where the item is not done already, and
/// then its merge, in which the checks that passed are not run again on
/// a tree that is the one they passed on. The merge waits while the seat
/// is paused at its commit, until `ris up`.
pub(crate) fn carry(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    evidence: &[PathBuf],
    styling: Styling,
) -> Result<Output, CliError> {
    let seat = agent_only(actor)?;
    let l = p.load()?;
    let tree = super::git::git(&p.work, &["rev-parse", "HEAD^{tree}"]).map_err(CliError::Other)?;
    let done_already = matches!(
        l.state.items.get(&item).map(|i| &i.state),
        Some(ItemState::Done { .. })
    );
    let (passed, appended) = if done_already {
        (Vec::new(), Appended::none())
    } else {
        let (_, appended) = done(p, &Appended::none(), actor, item, evidence, styling)?;
        // Those `ris done` ran: the item's checks but those left for
        // after the merge.
        (p.checks.split(&item_checks(&l, item)).0, appended)
    };
    ris_core::command::merge_may_start(&p.load_after(&appended)?.state, &seat, item)
        .map_err(CliError::Refused)?;
    super::merge::merge(
        p,
        &appended,
        item,
        None,
        Some(&super::merge::Passed {
            tree,
            checks: passed,
        }),
        styling,
    )
}

/// The names of `item`'s checks, as the log holds it in `l`.
fn item_checks(l: &Loaded, item: ItemId) -> Vec<String> {
    l.state
        .items
        .get(&item)
        .map(|i| i.checks.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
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

/// Run the named checks against `item` as the checks of `stage`,
/// recording in the log each check's start as it begins and its run as
/// it ends, and returning the lines to print, the evidence ids, and the
/// names and evidence of any that failed, with what the process has
/// appended once they ran, `appended` being what it had before. The
/// lines are written with `styling`.
fn run_checks(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    names: &[String],
    stage: CheckStage,
    styling: Styling,
) -> Result<(CheckRuns, Appended), CliError> {
    let (ran, appended) = ris::project::try_each_after(appended, names, |appended, name| {
        run_recorded(p, appended, item, name, stage)
    })?;
    let said = |passed| {
        if passed {
            styling.passed("passed")
        } else {
            styling.failed("FAILED")
        }
    };
    let runs = CheckRuns {
        lines: ran
            .iter()
            .map(|o| {
                let (name, evidence) = (&o.name, o.evidence);
                format!("{item}: check {name} {} ({evidence})", said(o.passed))
            })
            .collect(),
        evidence: ran.iter().map(|o| o.evidence).collect(),
        failed: ran
            .iter()
            .filter(|o| !o.passed)
            .map(|o| (o.name.clone(), o.evidence))
            .collect(),
    };
    Ok((runs, appended))
}

/// Run the check `name` against `item` as a check of `stage`, recording
/// its start before it and its run after: the run, and what the process
/// has appended with both recorded.
fn run_recorded(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    name: &str,
    stage: CheckStage,
) -> Result<(checks::CheckOutcome, Appended), CliError> {
    let check = named_check(p, name)?;
    let (_, _, appended) = p.run_after(
        appended,
        &Command::CheckStarted {
            item,
            check: CheckId(name.to_owned()),
            stage,
        },
    )?;
    let outcome = checks::run_check(&p.work, name, &check, &[], &p.evidence)?;
    let (_, _, appended) = p.run_after(
        &appended,
        &Command::CheckRan {
            item,
            check: CheckId(name.to_owned()),
            passed: outcome.passed,
            evidence: outcome.evidence,
        },
    )?;
    Ok((outcome, appended))
}

/// Everything a commit must pass before it merges: its trailers, the
/// exit scan, and every project check, run in the caller's worktree,
/// but those in `passed`, which passed on this commit's tree and are not
/// run again. Returns the per-check lines, written with `styling`, and
/// what the process has appended once the checks ran, `appended` being
/// what it had before.
pub(super) fn vet_and_check(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    author: &str,
    commit: &str,
    passed: &[String],
    styling: Styling,
) -> Result<(Vec<String>, Appended), super::merge::LandingError> {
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
    let every: Vec<String> = p.checks.checks.keys().cloned().collect();
    let (names, after) = p.checks.split(&every);
    let (again, not_again): (Vec<String>, Vec<String>) =
        names.into_iter().partition(|name| !passed.contains(name));
    let (CheckRuns { lines, failed, .. }, appended) =
        run_checks(p, appended, item, &again, CheckStage::Merge, styling)?;
    if !failed.is_empty() {
        return Err(CliError::ChecksFailed {
            item,
            stage: CheckStage::Merge,
            failed,
            lines,
        }
        .into());
    }
    let lines = not_again
        .iter()
        .map(|name| {
            format!("{item}: check {name} passed on this tree at its hand-over; not run again")
        })
        .chain(lines)
        .chain(left_for_after(&after))
        .collect();
    Ok((lines, appended))
}

#[cfg(test)]
#[path = "tests/check.rs"]
mod tests;
