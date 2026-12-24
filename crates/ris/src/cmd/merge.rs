//! `ris merge`: a done item's one commit, vetted, checked and put on
//! the phase's branch.

use std::path::Path;

use itertools::Itertools;
use ris::checks;
use ris::git::RebaseState;
use ris::project::{Appended, CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::event::Structure;
use ris_core::ids::{CommitHash, ItemId};
use ris_core::primitives::MergeReason;

use super::check::vet_and_check;
use super::git::{git, require_git_identity, rules_changed, same_dir};
use super::setup::shown_beside;

/// `ris merge`: from the main checkout (width one) the commit is
/// already on the phase's branch; from a seat's worktree it is rebased
/// onto it first. Either way it is vetted and every check run before
/// the merge is recorded, but those `passed` names as passed on the tree
/// that lands. A refusal is recorded, but one by the core of a merge
/// that may not start: the supervisor reads a recorded one, and starts
/// the seat for it. `appended` is what the process has appended before
/// the merge, as the hand-over that ran the item's checks has. Each
/// check's line is written with `styling`.
pub(crate) fn merge(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    commit: Option<&str>,
    passed: Option<&Passed>,
    styling: Styling,
) -> Result<Output, CliError> {
    match land(p, appended, item, commit, passed, styling) {
        Ok(output) => Ok(output),
        Err(LandingError(reason, error)) => {
            // Recording how the merge ended must preserve the original
            // refusal. Either record takes the merge out of the line.
            // What the merge appended before it was refused is not at
            // hand here, and is not needed: a failure of either write is
            // dropped, and the refusal is what the command fails with.
            if reason != MergeReason::State {
                let _ = p.run_after(appended, &Command::MergeRefused { item, reason });
            } else if in_line(p, appended, item) {
                let _ = p.run_after(appended, &Command::MergeLeft { item });
            }
            Err(with_next(item, error))
        }
    }
}

/// How a line that says what to do next begins, in what `ris` prints.
const NEXT: &str = "\n  next: ";

/// `error`, the refusal of `item`'s merge, ending with a line that says
/// what to do next. A refusal that names its own next step keeps it;
/// one of any kind that only says what went wrong (what git said, a
/// file that could not be read, a failure of the store) is given the
/// step that is left: deal with it and ask again. A log with an event
/// this build does not know is left as it is, since the command is
/// handed over or says itself what finishes it (`ris::newer`).
fn with_next(item: ItemId, error: CliError) -> CliError {
    if error.newer_log().is_some() || error.to_string().contains(NEXT) {
        return error;
    }
    CliError::Next {
        error: Box::new(error),
        next: format!("deal with what is said above, and run `ris done {item}` again"),
    }
}

/// Whether the merge of `item` is in the line of merges; not, where the
/// log cannot be read.
fn in_line(p: &Project, appended: &Appended, item: ItemId) -> bool {
    p.load_after(appended)
        .is_ok_and(|l| ris::merge_line::place(&ris::merge_line::line(&l.log), item).is_some())
}

/// How long a merge that waits its turn goes before it looks again
/// whether a merge ahead of it is gone, whose process's end writes
/// nothing to the log: as long as the supervisor goes for a run.
const LINE_LOOK: std::time::Duration = ris::supervise::RUN_LOOK;

/// Wait until the turn of `item`'s merge, held by `seat`, has come: the
/// merge is asked for where it is not in the line, and waits there for
/// as long as the merges asked for before it take. It says which merge
/// it waits for, each time that changes. What the process has appended
/// once the turn has come is given back, `appended` being what it had
/// before.
fn wait_for_turn(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    seat: &str,
) -> Result<Appended, CliError> {
    use std::ops::ControlFlow::{Break, Continue};
    ris::repeat::try_until_break((None, appended.clone()), |(said, appended)| {
        line_step(p, &appended, item, seat, said).map(|(said, appended)| match said {
            Some(said) => Continue((said, appended)),
            None => Break(appended),
        })
    })
}

/// One look at the line for `item`'s merge, and what the line's rules
/// say to do ([`ris::merge_line::step`]): `None` when its turn has come,
/// or the item it last said it waits for (`said`, or the one it has just
/// named) to look again with; and beside it what the process has
/// appended after the look, `appended` being what it had before.
fn line_step(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    seat: &str,
    said: Option<ItemId>,
) -> Result<(Option<Option<ItemId>>, Appended), CliError> {
    use ris::merge_line::Step;
    let l = p.load_after(appended)?;
    let root = p.root.clone();
    let alive = |other: ItemId| ris::work::merging(&root, other);
    let line = ris::merge_line::line(&l.log);
    match ris::merge_line::step(&line, item, &alive) {
        Step::Go => Ok((None, appended.clone())),
        Step::Ask => {
            let (_, _, appended) = p.run_after(
                appended,
                &Command::MergeAsked {
                    item,
                    seat: ris_core::ids::AgentName(seat.to_owned()),
                },
            )?;
            Ok((Some(said), appended))
        }
        Step::Clear(gone) => {
            let appended = gone.iter().try_fold(appended.clone(), |appended, asked| {
                eprintln!("{}", ris::render::merge_line::gone(asked.item, &asked.seat));
                p.run_after(&appended, &Command::MergeLeft { item: asked.item })
                    .map(|(_, _, appended)| appended)
            })?;
            Ok((Some(said), appended))
        }
        Step::Wait { merging } => {
            let waits = ris::status::waits_in(&line, item, ris::project::now_millis())
                .filter(|_| said != Some(merging));
            if let Some(waits) = waits {
                eprintln!("{}", ris::render::merge_line::merge_waits(item, &waits));
            }
            let deadline = std::time::Instant::now() + LINE_LOOK;
            ris::log_wait::past(p, l.state.len, Some(deadline))?;
            Ok((Some(Some(merging)), appended.clone()))
        }
    }
}

/// The checks that passed on a tree, which a merge landing that same
/// tree does not run again: a hand-over's item checks (`ris done`).
pub(crate) struct Passed {
    /// The tree they passed on, as git names it.
    pub tree: String,
    /// The checks, by name.
    pub checks: Vec<String>,
}

/// Those of `passed` that need not run again on the tree of `commit` in
/// `dir`: all of them where it is the tree they passed on, else none.
fn not_again(dir: &Path, commit: &str, passed: Option<&Passed>) -> Vec<String> {
    passed
        .filter(|ps| {
            git(dir, &["rev-parse", &format!("{commit}^{{tree}}")]).ok() == Some(ps.tree.clone())
        })
        .map(|ps| ps.checks.clone())
        .unwrap_or_default()
}

pub(super) struct LandingError(MergeReason, CliError);

impl From<CliError> for LandingError {
    fn from(error: CliError) -> Self {
        let reason = match &error {
            CliError::ChecksFailed { .. } => MergeReason::Check,
            CliError::Leak { .. } => MergeReason::Scan,
            CliError::Refused(_) => MergeReason::State,
            _ => MergeReason::Setup,
        };
        Self(reason, error)
    }
}

pub(super) fn form(error: CliError) -> LandingError {
    LandingError(MergeReason::CommitForm, error)
}

fn land(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    commit: Option<&str>,
    passed: Option<&Passed>,
    styling: Styling,
) -> Result<Output, LandingError> {
    // The item must be done before anything runs or resolves;
    // the core produces the refusal.
    let l = p.load_after(appended)?;
    if !matches!(
        l.state.items.get(&item).map(|i| &i.state),
        Some(ris_core::primitives::ItemState::Done { .. })
    ) {
        p.run_after(
            appended,
            &Command::Merge {
                item,
                commit: CommitHash(commit.unwrap_or_default().to_owned()),
            },
        )?;
        unreachable!("the core refuses a merge of an item that is not done");
    }
    let author = last_claimant(&l, item)
        .ok_or_else(|| CliError::Other(format!("{item} has no claim in the log")))?;
    let (commit, lines, appended) = if same_dir(&p.work, &p.root) {
        // Width one: the commit is vetted and checked where it stands.
        let commit = commit_in_main_checkout(p, &l, item, commit)?;
        let skip = not_again(&p.work, &commit, passed);
        let (lines, appended) = vet_and_check(p, appended, item, &author, &commit, &skip, styling)?;
        (commit, lines, appended)
    } else {
        if commit.is_some() {
            return Err(CliError::refused(format!(
                "--commit is for the main checkout; from a seat's worktree, the merge \
                 is of the commit the worktree is at\n  \
                 next: run `ris merge {item}` with no --commit"
            ))
            .into());
        }
        merge_from_worktree(p, appended, item, &author, passed, styling)?
    };
    p.run_after(
        &appended,
        &Command::Merge {
            item,
            commit: CommitHash(commit.clone()),
        },
    )?;
    ris::checkpoint::remove(&p.root, item);
    let text = lines
        .into_iter()
        .chain([ris::render::item_calls::merged(item, &commit)])
        .join("\n");
    Ok(Output::of(text, &schema::Merged { item, commit }))
}

/// The agent that last claimed `item`, from the log: the item's author.
fn last_claimant(l: &Loaded, item: ItemId) -> Option<String> {
    l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemClaimed { item: i, agent } if *i == item => Some(agent.to_string()),
        _ => None,
    })
}

/// Width one: the commit is already on the phase branch, in the main
/// checkout. It is `commit`, or HEAD there, and it must be the item's
/// one commit. Returns its full hash.
fn commit_in_main_checkout(
    p: &Project,
    l: &Loaded,
    item: ItemId,
    commit: Option<&str>,
) -> Result<String, LandingError> {
    if let Some(phase) = ris::status::phase_branch(p, l) {
        let here = super::git::current_branch(&p.root).unwrap_or_default();
        if here != phase {
            return Err(CliError::refused(format!(
                "the main checkout is not on {phase}, so a commit here is not on the phase\n  \
                 next: work in a seat's worktree (`ris up` makes one for each writing seat) and merge from there"
            )).into());
        }
    }
    let commit = match commit {
        Some(c) => full_hash(p, c)?,
        None => checks::git_head(&p.work)?,
    };
    require_one_commit(p, l, item, &commit).map_err(form)?;
    Ok(commit)
}

/// The full hash of the commit `name` gives, as git names it, so that
/// the log records a merged commit as git blame and every lookup give
/// it, whether `--commit` was given a short hash, a full one or a ref.
fn full_hash(p: &Project, name: &str) -> Result<String, CliError> {
    ris::git::commit(&p.work, name).map_err(|_| {
        CliError::refused(format!(
            "{name} names no commit here\n  \
             next: give --commit a commit's hash (`git log --oneline` lists them), or leave it out to merge HEAD"
        ))
    })
}

/// Width one: the item must be exactly one commit on top of where the
/// phase branch stood after its last recorded merge (or where the phase
/// branch left the main line, before the phase's first merge), as a
/// merge from a worktree requires. Skipped only when there is no base
/// to count from: work committed straight onto the main line with no
/// merge yet recorded in the phase, or no main line to fork from.
fn require_one_commit(p: &Project, l: &Loaded, item: ItemId, commit: &str) -> Result<(), CliError> {
    let Some(phase) = l.state.open_phase() else {
        return Ok(());
    };
    let count = |base: &str| -> Option<u32> {
        git(
            &p.work,
            &["rev-list", "--count", &format!("{base}..{commit}")],
        )
        .ok()?
        .parse()
        .ok()
    };
    let is_ancestor = |base: &str| super::git::is_ancestor(&p.work, base, commit);
    // The nearest merge that the commit builds on.
    let merged = merged_since(&l.log, phase.at)
        .into_iter()
        .filter(|c| c != commit && is_ancestor(c))
        .filter_map(|c| count(&c).map(|count| (count, c)))
        .min();
    let from = match merged {
        Some((count, commit)) => CountedFrom::LastMerge { commit, count },
        None => {
            // On the main line itself there is no fork point to count from.
            let branch = super::git::current_branch(&p.work).unwrap_or_default();
            if branch == p.config.main_line {
                return Ok(());
            }
            let Ok(fork) = git(&p.work, &["merge-base", &p.config.main_line, commit]) else {
                return Ok(());
            };
            let Some(count) = count(&fork) else {
                return Ok(());
            };
            CountedFrom::PhaseStart {
                main_line: p.config.main_line.clone(),
                count,
            }
        }
    };
    one_commit_from(item, &from)
}

/// The commits the log records as merged since the phase opened at
/// `opened`, whichever phase the merged item was added in: items carry
/// over from phase to phase, and a carried-over item's merge counts as
/// this phase's.
fn merged_since(log: &[ris_core::event::Event], opened: u64) -> Vec<String> {
    log.iter()
        .filter(|e| e.seq > opened)
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { commit, .. } => Some(commit.0.clone()),
            _ => None,
        })
        .collect()
}

/// Where an item's one commit is counted from at width one, with how
/// many commits the item's commit is beyond it.
enum CountedFrom {
    /// The nearest merge recorded in the phase that the commit builds on.
    LastMerge { commit: String, count: u32 },
    /// Where the phase branch left the main line, before the phase's
    /// first merge.
    PhaseStart { main_line: String, count: u32 },
}

/// An item merges as one commit beyond where `from` counts: exactly one
/// goes ahead, none is nothing to merge, more are refused, each naming
/// where they were counted from.
fn one_commit_from(item: ItemId, from: &CountedFrom) -> Result<(), CliError> {
    let (count, base) = match from {
        CountedFrom::LastMerge { commit, count } => (
            *count,
            format!("the last merge ({})", ris::git::short(commit)),
        ),
        CountedFrom::PhaseStart { main_line, count } => {
            (*count, format!("where the phase left {main_line}"))
        }
    };
    match count {
        1 => Ok(()),
        0 => Err(CliError::Other(format!(
            "nothing to merge: no commit for {item} beyond {base}\n  next: commit the item first"
        ))),
        n => Err(CliError::refused(format!(
            "{n} commits since {base}; {item} merges as one commit\n  \
             next: squash them (`git reset --soft` to that commit, then commit once with the trailers)"
        ))),
    }
}

/// What rebasing a branch onto another would meet.
pub(crate) enum RebaseOutlook {
    /// No conflict. `rules` are the rules files
    /// (`ris::adapter::rules_files`, from the top of the tree) the
    /// rebase would rewrite in the worktree.
    Clean { rules: Vec<String> },
    /// The files that conflict.
    Conflict(Vec<String>),
    /// Git could not say (one older than 2.38 has no `merge-tree
    /// --write-tree`): the rebase itself is the test.
    Unknown,
}

/// What rebasing `HEAD` in `dir` onto `onto` would meet, worked out in
/// the object store alone, so neither the worktree nor the index is
/// touched. The two are merged as trees, which for a branch of one
/// commit is the merge its rebase performs.
pub(crate) fn rebase_outlook(dir: &Path, onto: &str) -> RebaseOutlook {
    // Git is run here and not through `crate::git::git_bytes`: an exit of
    // one is an answer (the trees conflict), with the conflicting files on
    // stdout, where `git_bytes` gives back only stderr for any failure.
    let Ok(out) = std::process::Command::new("git")
        .args(["merge-tree", "--write-tree", "--name-only", "--no-messages"])
        .args([onto, "HEAD"])
        .current_dir(dir)
        .output()
    else {
        return RebaseOutlook::Unknown;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    let Some((tree, conflicts)) = lines.split_first() else {
        return RebaseOutlook::Unknown;
    };
    match out.status.code() {
        Some(0) => match rules_changed(dir, "HEAD", tree) {
            Ok(names) => RebaseOutlook::Clean {
                rules: names.lines().map(str::to_owned).collect(),
            },
            Err(_) => RebaseOutlook::Unknown,
        },
        Some(1) => RebaseOutlook::Conflict(
            conflicts
                .iter()
                .take_while(|l| !l.is_empty())
                .map(|l| (*l).to_owned())
                .collect(),
        ),
        _ => RebaseOutlook::Unknown,
    }
}

/// Whether this process may write `path`, found without changing it: a
/// file that exists is opened for appending and nothing is written; one
/// that does not is created and removed. A seat's sandbox refuses both
/// for a rules file.
fn can_write(path: &Path) -> bool {
    use std::fs::OpenOptions;
    if path.exists() {
        return OpenOptions::new().append(true).open(path).is_ok();
    }
    // Without its directory there is nothing to try; the rebase decides.
    if !path.parent().is_some_and(|d| d.is_dir()) {
        return true;
    }
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => {
            let _ = std::fs::remove_file(path);
            true
        }
        Err(_) => false,
    }
}

/// The commit at the tip of `branch`, the branch `item` lands on, in the
/// repository at `dir`; refused in words naming the branch where it is
/// not there (deleted since it was found, or a branch with no commit
/// yet). Git says nothing itself, since the tip is asked for quietly.
fn landing_tip(dir: &Path, item: ItemId, branch: &str) -> Result<String, CliError> {
    super::git::branch_tip(dir, branch).map_err(|_| {
        CliError::refused(format!(
            "the branch {branch} that {item} lands on is not in this repository, so \
             nothing moved\n  \
             next: the person puts {branch} back or checks out the branch merges land on, and \
             `ris done {item}` is run again"
        ))
    })
}

/// Refuse the rebase of `item`'s branch onto `phase` before it starts,
/// where it would meet a conflict or rewrite a rules file the seat
/// cannot write, so a merge that cannot go through leaves the worktree
/// as it was.
fn rebase_may_start(
    p: &Project,
    item: ItemId,
    author: &str,
    phase: &str,
) -> Result<(), LandingError> {
    require_git_identity(&p.work, &format!("the rebase onto {phase}"))?;
    // The top of the worktree, asked for only if a rules file is tried.
    let top = std::cell::OnceCell::new();
    let writable = |file: &str| {
        let top = top.get_or_init(|| {
            git(&p.work, &["rev-parse", "--show-toplevel"])
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| p.work.clone())
        });
        can_write(&top.join(file))
    };
    let outlook = rebase_outlook(&p.work, phase);
    let reason = if matches!(outlook, RebaseOutlook::Conflict(_)) {
        MergeReason::Conflict
    } else {
        MergeReason::Setup
    };
    refuse_rebase(item, author, phase, outlook, &writable)
        .map_err(|error| LandingError(reason, error))
}

/// Whether the log (`log`, oldest first) says that `rebasing` is the
/// rebase a merge of `item` started and did not finish: the last record
/// of how the item's merges went is that a merge was about to rebase
/// that commit onto that one. A merge that finished its rebase records
/// the commit it checked, or is refused or recorded as made; a rebase
/// the seat started after a refusal follows the refusal, and one it
/// started of a commit no merge was rebasing names another commit.
pub(super) fn cut_by_a_merge(log: &[&Structure], item: ItemId, rebasing: &RebaseState) -> bool {
    let last = log.iter().rev().find(|s| match s {
        Structure::MergeRebasing { item: i, .. }
        | Structure::MergeChecked { item: i, .. }
        | Structure::MergeRefused { item: i, .. }
        | Structure::ItemMerged { item: i, .. } => *i == item,
        _ => false,
    });
    matches!(
        last,
        Some(Structure::MergeRebasing { commit, onto, .. })
            if commit.0 == rebasing.orig_head && onto.0 == rebasing.onto
    )
}

/// Before `item` is handed over or its merge asked for again: abort the
/// rebase a merge of it left unfinished in the seat's worktree when its
/// worker was cut, so the worktree is back at the seat's commit on its
/// branch. Left alone is a rebase the log does not record as a merge's
/// ([`cut_by_a_merge`]), and one whose merge still runs.
pub(super) fn abort_cut_rebase(p: &Project, item: ItemId) -> Result<(), CliError> {
    let Some(rebasing) = ris::git::unfinished_rebase(&p.work) else {
        return Ok(());
    };
    let l = p.load()?;
    let log: Vec<&Structure> = l.log.iter().map(|e| &e.structure).collect();
    if !cut_by_a_merge(&log, item, &rebasing) || ris::work::merging(&p.root, item) {
        return Ok(());
    }
    git(&p.work, &["rebase", "--abort"])
        .map(|_| ())
        .map_err(CliError::Other)
}

/// Width above one. Under the merge lock: rebase the builder's branch
/// onto the phase branch, require exactly one commit on top, vet it and
/// run every check on the combined tree, then fast-forward the phase
/// branch. Nothing moves unless every step passes. Returns the commit,
/// the per-check lines and what the process has appended by then,
/// `appended` being what it had before.
fn merge_from_worktree(
    p: &Project,
    appended: &Appended,
    item: ItemId,
    author: &str,
    passed: Option<&Passed>,
    styling: Styling,
) -> Result<(String, Vec<String>, Appended), LandingError> {
    // Before the wait for the lock, so a merge that cannot go through
    // is refused at once.
    holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::BeforeChecks)?;
    // Merges are made in the order they were asked for. The seat may
    // change its commit while this one waits its turn, and the commit
    // found when the turn comes is the one that merges, so the worktree
    // is looked at again then. The lock stays as the guard against two
    // merges at once, and against a phase's closing merge.
    let appended = wait_for_turn(p, appended, item, author)?;
    holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::BeforeChecks)?;
    let _lock = merge_lock(p, &item.to_string(), author)?;
    let l = p.load_after(&appended)?;
    let phase = ris::status::landing_branch(p, &l)?;
    let old = landing_tip(&p.root, item, &phase)?;
    // A branch already on top of the phase branch has nothing to rebase.
    let appended = if super::git::is_ancestor(&p.work, &phase, "HEAD") {
        appended
    } else {
        rebase_may_start(p, item, author, &phase)?;
        // Recorded before the rebase starts: `abort_cut_rebase` reads it.
        let (_, _, appended) = p.run_after(
            &appended,
            &Command::MergeRebasing {
                item,
                commit: CommitHash(checks::git_head(&p.work)?),
                onto: CommitHash(old.clone()),
            },
        )?;
        appended
    };
    if let Err(e) = git(&p.work, &["rebase", "--quiet", &phase]) {
        let _ = git(&p.work, &["rebase", "--abort"]);
        return Err(LandingError(
            MergeReason::Conflict,
            CliError::refused(format!(
                "{item} conflicts with work merged to {phase} before it ({})\n  \
             next: `git rebase {phase}` in your worktree, resolve, keep one commit, and run `ris done {item}` again",
                e.lines().next().unwrap_or("rebase failed")
            )),
        ));
    }
    let count = git(&p.work, &["rev-list", "--count", &format!("{phase}..HEAD")])
        .map_err(CliError::Other)?;
    let commit = checks::git_head(&p.work)?;
    let structures: Vec<&Structure> = l.log.iter().map(|e| &e.structure).collect();
    if count == "0" && merge_left_unrecorded(&structures, item, &commit) {
        let line = format!(
            "{item}: {phase} already holds its commit, with every check passed; recording the merge"
        );
        return Ok((commit, vec![line], appended));
    }
    one_commit_beyond(&count, &phase).map_err(form)?;
    let skip = not_again(&p.work, &commit, passed);
    let (lines, appended) = vet_and_check(p, &appended, item, author, &commit, &skip, styling)?;
    // The checks ran in this worktree: a change still here when they
    // end means they did not run on the commit alone. This is a second
    // look and not a watch: a change made and undone while they ran is
    // not seen.
    holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::AfterChecks)?;
    still_at(item, &commit, &checks::git_head(&p.work)?)?;
    // Recorded before the branch moves: `merge_left_unrecorded` reads it.
    let (_, _, appended) = p.run_after(
        &appended,
        &Command::MergeChecked {
            item,
            commit: CommitHash(commit.clone()),
        },
    )?;
    move_phase_branch(p, item, &phase, &commit, &old)?;
    Ok((commit, lines, appended))
}

/// Whether the log (`log`, oldest first) says that a merge of `item`
/// put `commit` on the phase branch and did not record itself. A merge
/// records the commit it vetted and checked, moves the phase branch to
/// it, and then records the merge; one that meets an event of a kind
/// its build does not know at that last step stops (`ris::newer`) with
/// the branch moved and the merge not recorded, and `ris merge` run
/// again, like every run after it, finds no commit beyond the phase
/// branch. Asked of the commit at the tip of the phase branch,
/// it is that state when a merge of `item` recorded `commit` as vetted
/// and checked and no merge of any item is recorded at it: the scan and
/// the checks that passed were of this commit, so none is run again,
/// and a commit that reached the branch any other way is not taken.
fn merge_left_unrecorded(log: &[&Structure], item: ItemId, commit: &str) -> bool {
    let checked = log.iter().any(|s| {
        matches!(s, Structure::MergeChecked { item: i, commit: c } if *i == item && c.0 == commit)
    });
    let recorded = log
        .iter()
        .any(|s| matches!(s, Structure::ItemMerged { commit: c, .. } if c.0 == commit));
    checked && !recorded
}

/// What git reports of the worktree of `dir` that its HEAD does not
/// hold: `git status --porcelain`, a line for each tracked file changed,
/// staged or not, and each untracked file git does not ignore.
pub(super) fn worktree_status(dir: &Path) -> Result<String, CliError> {
    git(dir, &["status", "--porcelain", "--untracked-files=all"]).map_err(CliError::Other)
}

/// When a worktree was looked at for files its commit does not hold.
#[derive(Clone, Copy)]
pub(super) enum Seen {
    /// Before the merge starts.
    BeforeChecks,
    /// After the checks passed, before the phase branch moves.
    AfterChecks,
}

/// The most files a refusal names; the rest are counted.
const NAMED: usize = 10;

/// A merge's checks run in the seat's worktree, so they check the
/// item's commit only while the worktree holds nothing else. `status`
/// is `worktree_status` there: any line of it refuses the merge, naming
/// the files, since a check that passes with an uncommitted edit in the
/// tree says nothing of the commit that merges.
pub(super) fn holds_only_the_commit(
    item: ItemId,
    status: &str,
    seen: Seen,
) -> Result<(), CliError> {
    // A line is two status letters, a space and the path; the first
    // line's leading space, where it has one, is trimmed with the output.
    let files: Vec<&str> = status
        .lines()
        .filter_map(|line| line.trim_start().split_once(' '))
        .map(|(_, path)| path.trim_start())
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    let named = files
        .iter()
        .take(NAMED)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    let more = match files.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Err(CliError::refused(match seen {
        Seen::BeforeChecks => format!(
            "your worktree holds changes that are not in {item}'s commit ({named}{more}), \
             and the checks would run on them and not on the commit alone\n  \
             next: put what belongs to {item} into its one commit (`git commit --amend`), \
             clear the rest, and run `ris done {item}` again"
        ),
        Seen::AfterChecks => format!(
            "your worktree changed while {item}'s checks ran ({named}{more}), \
             so they did not run on the commit alone\n  \
             next: clear the changes and run `ris done {item}` again, leaving the worktree \
             as it is until the merge ends; a file a check writes is named in .gitignore"
        ),
    }))
}

/// From its turn until it ends, a merge is of one commit: the checks
/// ran on `commit`, so the merge is refused where the worktree's head is
/// at another (`head`) when they end. A commit may be changed while its
/// merge waits its turn, and not after.
fn still_at(item: ItemId, commit: &str, head: &str) -> Result<(), CliError> {
    if head == commit {
        return Ok(());
    }
    Err(CliError::refused(format!(
        "your branch moved while {item}'s checks ran, from {} to {}, so they were not \
         of the commit that is there now\n  \
         next: run `ris done {item}` again, and leave the branch as it is from when the checks \
         start until the merge ends",
        ris::git::short(commit),
        ris::git::short(head)
    )))
}

/// The lock every merge onto a branch the seats share is made under,
/// an item's or a phase's closing one, so one moves it at a time, taken
/// for what `of` names (an item or a phase) and `seat`. Held until
/// dropped; waited for as long as another merge holds it, since a queue
/// of merges, each running every check, takes as long as it takes. A
/// merge that waits says first which merge it waits for.
pub(crate) fn merge_lock(
    p: &Project,
    of: &str,
    seat: &str,
) -> Result<ris::merge_lock::Held, CliError> {
    let me = ris::merge_lock::Holder {
        of: of.to_owned(),
        seat: seat.to_owned(),
    };
    ris::merge_lock::take(&p.root, &me, |line| eprintln!("{line}"))
}

/// Whether a rebase of `item`'s branch onto `phase` is started, worked
/// out from what it would meet (`outlook`): refused on a conflict, and
/// refused when it would rewrite a rules file that `writable` says this
/// seat cannot write, as a seat's sandbox does not let it (`author`'s
/// `ris up` is then what brings the branch up). Where git could not
/// say, the rebase itself is the test.
fn refuse_rebase(
    item: ItemId,
    author: &str,
    phase: &str,
    outlook: RebaseOutlook,
    writable: &dyn Fn(&str) -> bool,
) -> Result<(), CliError> {
    match outlook {
        RebaseOutlook::Conflict(files) => Err(CliError::refused(format!(
            "{item} conflicts with work merged to {phase} before it (in {})\n  \
             next: `git rebase {phase}` in your worktree, resolve, keep one commit, and run `ris done {item}` again",
            files.join(", ")
        ))),
        RebaseOutlook::Clean { rules } => {
            let locked: Vec<String> = rules.into_iter().filter(|f| !writable(f)).collect();
            if locked.is_empty() {
                return Ok(());
            }
            Err(CliError::refused(format!(
                "{phase} changed {} since your branch left it, and this seat \
                 cannot write a rules file, so it cannot rebase onto {phase}\n  \
                 next: stop and say so; the person's `ris up {author}` brings your branch \
                 up to {phase}, and then `ris done {item}` goes through",
                locked.join(", ")
            )))
        }
        RebaseOutlook::Unknown => Ok(()),
    }
}

/// An item merges as one commit: `count` is how many the branch holds
/// beyond `phase`, as git prints it.
fn one_commit_beyond(count: &str, phase: &str) -> Result<(), CliError> {
    match count {
        "1" => Ok(()),
        "0" => Err(CliError::Other(format!(
            "nothing to merge: your branch has no commit beyond {phase}\n  next: commit the item first"
        ))),
        n => Err(CliError::Other(format!(
            "your branch has {n} commits beyond {phase}; an item merges as one\n  \
             next: squash them (`git reset --soft {phase}` then commit with the trailers)"
        ))),
    }
}

/// Move the phase's branch from `old` to the item's `commit`.
fn move_phase_branch(
    p: &Project,
    item: ItemId,
    phase: &str,
    commit: &str,
    old: &str,
) -> Result<(), CliError> {
    match ris::status::checked_out(&p.root, phase) {
        // Checked out somewhere (the layout before D-43): move it there,
        // files and all.
        Some(dir) => {
            git(&dir, &["merge", "--quiet", "--ff-only", commit]).map_err(|e| {
                CliError::Other(format!(
                    "could not move {phase} to {commit}: {e}\n  \
                     next: {phase} is checked out in {}; switch that checkout to {}, \
                     or clear the changes in the way",
                    shown_beside(p, &dir),
                    p.config.main_line
                ))
            })?;
        }
        // Checked out nowhere: a ref update, which writes only the git
        // directory, and refuses if the branch moved since `old`.
        None => {
            git(
                &p.root,
                &[
                    "update-ref",
                    "-m",
                    &format!("ris merge {item}"),
                    &format!("refs/heads/{phase}"),
                    commit,
                    old,
                ],
            )
            .map_err(|e| {
                CliError::Other(format!(
                    "could not move {phase} to {commit}: {e}\n  next: run `ris done {item}` again"
                ))
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/merge.rs"]
mod tests;
