//! `ris merge`: a done item's one commit, vetted, checked and put on
//! the phase's branch.

use std::path::Path;

use ris::checks;
use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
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
/// the merge is recorded.
pub(crate) fn merge(
    p: &mut Project,
    item: ItemId,
    commit: Option<&str>,
) -> Result<Output, CliError> {
    match land(p, item, commit) {
        Ok(output) => Ok(output),
        Err(LandingError(reason, error)) => {
            if !matches!(reason, MergeReason::State | MergeReason::Setup) {
                // Recording the measurement must preserve the original refusal.
                let _ = p.run(&Command::MergeRefused { item, reason });
            }
            Err(error)
        }
    }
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

fn land(p: &mut Project, item: ItemId, commit: Option<&str>) -> Result<Output, LandingError> {
    // The item must be done before anything runs or resolves;
    // the core produces the refusal.
    let l = p.load()?;
    if !matches!(
        l.state.items.get(&item).map(|i| &i.state),
        Some(ris_core::primitives::ItemState::Done { .. })
    ) {
        p.run(&Command::Merge {
            item,
            commit: CommitHash(commit.unwrap_or_default().to_owned()),
        })?;
        unreachable!("the core refuses a merge of an item that is not done");
    }
    let author = last_claimant(&l, item)
        .ok_or_else(|| CliError::Other(format!("{item} has no claim in the log")))?;
    let (commit, lines) = if same_dir(&p.work, &p.root) {
        merge_in_main_checkout(p, &l, item, &author, commit)?
    } else {
        if commit.is_some() {
            return Err(CliError::Other(
                "--commit is for width one; from a worktree, merge commits HEAD".into(),
            )
            .into());
        }
        merge_from_worktree(p, item, &author)?
    };
    let (_, _) = p.run(&Command::Merge {
        item,
        commit: CommitHash(commit.clone()),
    })?;
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&format!("{item} merged at {commit}"));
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
/// checkout. It is `commit`, or HEAD there; it must be the item's one
/// commit, and it is vetted and checked where it stands. Returns the
/// commit and the per-check lines.
fn merge_in_main_checkout(
    p: &mut Project,
    l: &Loaded,
    item: ItemId,
    author: &str,
    commit: Option<&str>,
) -> Result<(String, Vec<String>), LandingError> {
    if let Some(phase) = ris::status::phase_branch(p, l) {
        let here = git(&p.root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
        if here != phase {
            return Err(CliError::Other(format!(
                "refused: the main checkout is not on {phase}, so a commit here is not on the phase\n  \
                 next: work in a seat's worktree (`ris up` makes one for each writing seat) and merge from there"
            )).into());
        }
    }
    let commit = match commit {
        Some(c) => full_hash(p, c)?,
        None => checks::git_head(&p.work)?,
    };
    require_one_commit(p, l, item, &commit).map_err(form)?;
    let lines = vet_and_check(p, item, author, &commit)?;
    Ok((commit, lines))
}

/// The full hash of the commit `name` gives, as git names it, so that
/// the log records a merged commit as git blame and every lookup give
/// it, whether `--commit` was given a short hash, a full one or a ref.
fn full_hash(p: &Project, name: &str) -> Result<String, CliError> {
    git(
        &p.work,
        &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")],
    )
    .map_err(|_| {
        CliError::Other(format!(
            "refused: {name} names no commit here\n  \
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
    let is_ancestor =
        |base: &str| git(&p.work, &["merge-base", "--is-ancestor", base, commit]).is_ok();
    // The nearest merge recorded since the phase opened that the commit
    // builds on, whichever phase the merged item was added in: items
    // carry over from phase to phase.
    let merged = l
        .log
        .iter()
        .filter(|e| e.seq > phase.at)
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { commit: c, .. } => Some(c.0.clone()),
            _ => None,
        })
        .filter(|c| c != commit && is_ancestor(c))
        .filter_map(|c| count(&c).map(|n| (n, c)))
        .min();
    let (n, base) = match merged {
        Some((n, c)) => (n, format!("the last merge ({})", &c[..c.len().min(8)])),
        None => {
            // On the main line itself there is no fork point to count from.
            let branch = git(&p.work, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
            if branch == p.config.main_line {
                return Ok(());
            }
            let Ok(fork) = git(&p.work, &["merge-base", &p.config.main_line, commit]) else {
                return Ok(());
            };
            match count(&fork) {
                Some(n) => (n, format!("where the phase left {}", p.config.main_line)),
                None => return Ok(()),
            }
        }
    };
    match n {
        1 => Ok(()),
        0 => Err(CliError::Other(format!(
            "nothing to merge: no commit for {item} beyond {base}\n  next: commit the item first"
        ))),
        n => Err(CliError::Other(format!(
            "refused: {n} commits since {base}; {item} merges as one commit\n  \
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
    let Ok(out) = std::process::Command::new("git")
        .args(["merge-tree", "--write-tree", "--name-only", "--no-messages"])
        .args([onto, "HEAD"])
        .current_dir(dir)
        .output()
    else {
        return RebaseOutlook::Unknown;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let Some(tree) = lines.next() else {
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
            lines
                .take_while(|l| !l.is_empty())
                .map(str::to_owned)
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

/// Width above one. Under the merge lock: rebase the builder's branch
/// onto the phase branch, require exactly one commit on top, vet it and
/// run every check on the combined tree, then fast-forward the phase
/// branch. Nothing moves unless every step passes.
fn merge_from_worktree(
    p: &mut Project,
    item: ItemId,
    author: &str,
) -> Result<(String, Vec<String>), LandingError> {
    // Before the wait for the lock, so a merge that cannot go through
    // is refused at once.
    holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::BeforeChecks)?;
    let _lock = merge_lock(p, &item.to_string(), author)?;
    let l = p.load()?;
    let phase = landing_branch(p, &l)?;
    let old =
        git(&p.root, &["rev-parse", &format!("refs/heads/{phase}")]).map_err(CliError::Other)?;
    // What the rebase would meet is found before it starts, so a merge
    // that cannot go through leaves the worktree as it was. A branch
    // already on top of the phase branch has nothing to rebase.
    if git(&p.work, &["merge-base", "--is-ancestor", &phase, "HEAD"]).is_err() {
        require_git_identity(&p.work, &format!("the rebase onto {phase}"))?;
        // The top of the worktree, asked for only if a rules file is
        // tried.
        let top = std::cell::OnceCell::new();
        let writable = |file: &str| {
            let top = top.get_or_init(|| {
                git(&p.work, &["rev-parse", "--show-toplevel"])
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|_| p.work.clone())
            });
            can_write(&top.join(file))
        };
        let outlook = rebase_outlook(&p.work, &phase);
        let reason = if matches!(outlook, RebaseOutlook::Conflict(_)) {
            MergeReason::Conflict
        } else {
            MergeReason::Setup
        };
        refuse_rebase(item, author, &phase, outlook, &writable)
            .map_err(|error| LandingError(reason, error))?;
    }
    if let Err(e) = git(&p.work, &["rebase", "--quiet", &phase]) {
        let _ = git(&p.work, &["rebase", "--abort"]);
        return Err(LandingError(
            MergeReason::Conflict,
            CliError::Other(format!(
                "refused: {item} conflicts with work merged to {phase} before it ({})\n  \
             next: `git rebase {phase}` in your worktree, resolve, keep one commit, and run `ris merge {item}` again",
                e.lines().next().unwrap_or("rebase failed")
            )),
        ));
    }
    let count = git(&p.work, &["rev-list", "--count", &format!("{phase}..HEAD")])
        .map_err(CliError::Other)?;
    let commit = checks::git_head(&p.work)?;
    if count == "0" && landed_unrecorded(p, &l, item, author, &commit)? {
        let line = format!(
            "{item}: {phase} already holds its commit, with every check passed; recording the merge"
        );
        return Ok((commit, vec![line]));
    }
    one_commit_beyond(&count, &phase).map_err(form)?;
    let lines = vet_and_check(p, item, author, &commit)?;
    // The checks ran in this worktree: a change still here when they
    // end means they did not run on the commit alone. This is a second
    // look and not a watch: a change made and undone while they ran is
    // not seen.
    holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::AfterChecks)?;
    move_phase_branch(p, item, &phase, &commit, &old)?;
    Ok((commit, lines))
}

/// Whether `commit`, the tip of the phase branch and of this worktree,
/// is `item`'s own, put there by a merge that passed and did not record
/// itself. A merge moves the phase branch and then records the merge;
/// one that meets an event of a kind its build does not know at that
/// last step is handed over (`ris::newer`) with the branch moved and
/// nothing recorded, and the run it is handed to, like every run after
/// it, finds no commit beyond the phase branch. It is that state when
/// the log says so ([`merge_left_unrecorded`]), the commit is beyond the
/// main line, so that a merge put it on the phase branch, and it carries
/// the item's trailers where the project has them. A project whose
/// merges land on the main line itself has no such state to find.
fn landed_unrecorded(
    p: &Project,
    l: &Loaded,
    item: ItemId,
    author: &str,
    commit: &str,
) -> Result<bool, CliError> {
    let structures: Vec<&Structure> = l.log.iter().map(|e| &e.structure).collect();
    let checks: Vec<&str> = p.checks.checks.keys().map(String::as_str).collect();
    if !merge_left_unrecorded(&structures, item, commit, &checks) {
        return Ok(false);
    }
    let on_main_line = git(
        &p.work,
        &["merge-base", "--is-ancestor", commit, &p.config.main_line],
    )
    .is_ok();
    if on_main_line || !p.config.trailers {
        return Ok(!on_main_line);
    }
    let message = checks::commit_message(&p.work, commit)?;
    Ok(checks::require_trailer(&message, item, commit).is_ok()
        && checks::require_agent_trailer(&message, author, commit).is_ok())
}

/// What the log (`log`, oldest first) says of a merge of `item` at
/// `commit` that moved the phase branch and recorded nothing: no merge
/// of any item is recorded at `commit`, and since `item` was last done,
/// the latest run of every one of the project's `checks` for it passed,
/// which only a merge's run of them records.
fn merge_left_unrecorded(log: &[&Structure], item: ItemId, commit: &str, checks: &[&str]) -> bool {
    let recorded = log
        .iter()
        .any(|s| matches!(s, Structure::ItemMerged { commit: c, .. } if c.0 == commit));
    let Some(done) = log
        .iter()
        .rposition(|s| matches!(s, Structure::ItemDone { item: i, .. } if *i == item))
    else {
        return false;
    };
    let last_run = |name: &str| {
        log[done..].iter().rev().find_map(|s| match s {
            Structure::CheckRan {
                item: i,
                check,
                passed,
                ..
            } if *i == item && check.0 == name => Some(*passed),
            _ => None,
        })
    };
    !recorded && checks.iter().all(|name| last_run(name) == Some(true))
}

/// What git reports of the worktree of `dir` that its HEAD does not
/// hold: `git status --porcelain`, a line for each tracked file changed,
/// staged or not, and each untracked file git does not ignore.
fn worktree_status(dir: &Path) -> Result<String, CliError> {
    git(dir, &["status", "--porcelain", "--untracked-files=all"]).map_err(CliError::Other)
}

/// When a worktree was looked at for files its commit does not hold.
#[derive(Clone, Copy)]
enum Seen {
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
fn holds_only_the_commit(item: ItemId, status: &str, seen: Seen) -> Result<(), CliError> {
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
    Err(CliError::Other(match seen {
        Seen::BeforeChecks => format!(
            "refused: your worktree holds changes that are not in {item}'s commit ({named}{more}), \
             and the checks would run on them and not on the commit alone\n  \
             next: put what belongs to {item} into its one commit (`git commit --amend`), \
             clear the rest, and run `ris merge {item}` again"
        ),
        Seen::AfterChecks => format!(
            "refused: your worktree changed while {item}'s checks ran ({named}{more}), \
             so they did not run on the commit alone\n  \
             next: clear the changes and run `ris merge {item}` again, leaving the worktree \
             as it is until the merge ends; a file a check writes is named in .gitignore"
        ),
    }))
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

/// The branch a merge from a worktree lands on: the phase's branch,
/// or with none whatever the main checkout is on, which must then be a
/// branch.
fn landing_branch(p: &Project, l: &Loaded) -> Result<String, CliError> {
    if let Some(phase) = ris::status::phase_branch(p, l) {
        return Ok(phase);
    }
    let here = git(&p.root, &["rev-parse", "--abbrev-ref", "HEAD"]).map_err(CliError::Other)?;
    if here == "HEAD" {
        return Err(CliError::Other(
            "the main worktree is detached; check out the branch merges land on there".into(),
        ));
    }
    Ok(here)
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
        RebaseOutlook::Conflict(files) => Err(CliError::Other(format!(
            "refused: {item} conflicts with work merged to {phase} before it (in {})\n  \
             next: `git rebase {phase}` in your worktree, resolve, keep one commit, and run `ris merge {item}` again",
            files.join(", ")
        ))),
        RebaseOutlook::Clean { rules } => {
            let locked: Vec<String> = rules.into_iter().filter(|f| !writable(f)).collect();
            if locked.is_empty() {
                return Ok(());
            }
            Err(CliError::Other(format!(
                "refused: {phase} changed {} since your branch left it, and this seat \
                 cannot write a rules file, so it cannot rebase onto {phase}\n  \
                 next: stop and say so; the person's `ris up {author}` brings your branch \
                 up to {phase}, and then `ris merge {item}` goes through",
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
                    "could not move {phase} to {commit}: {e}\n  next: run `ris merge {item}` again"
                ))
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/merge.rs"]
mod tests;
