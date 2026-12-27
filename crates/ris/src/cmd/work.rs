//! `ris done` and `ris merge` as a seat or the person runs them: the
//! command hands the item over, starts its work apart from itself
//! (`ris::work`, D-229) and returns at once, without waiting for it
//! (D-247, D-242). The work runs with no agent running: for `ris done`
//! the item's checks on the commit handed over and then the merge, for
//! `ris merge` the merge. A failed check and a refused merge are
//! recorded in the log, where the supervisor finds them and starts the
//! seat again (`ris::hand`).

use ris::checks;
use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::work::{self, Kind, Stands};
use ris_core::command::Command;
use ris_core::ids::{Actor, CommitHash, ItemId};
use ris_core::primitives::{ItemState, StopAt};

use super::merge::{Seen, abort_cut_rebase, holds_only_the_commit, worktree_status};

/// `ris done`: hand `item` over at the commit at the head of the seat's
/// worktree, start its work, and say where it stands. A rebase a merge of
/// the item left unfinished there is aborted first
/// (`super::merge::abort_cut_rebase`). Refused where that
/// commit does not carry the item's `Item:` trailer (with trailers on),
/// or where the worktree holds more than the commit, since the checks
/// would run on that too.
pub(crate) fn hand_over(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let seat = super::agent_only(actor)?;
    abort_cut_rebase(p, item)?;
    let commit = handed_commit(p, item)?;
    p.run(&Command::HandOver {
        item,
        by: seat.clone(),
        commit: CommitHash(commit.clone()),
    })?;
    let l = p.load()?;
    let started = start(p, &seat.0, item, Kind::Done)?;
    Ok(handed_said(
        item,
        &commit,
        started,
        l.state.stop_at(&seat) == Some(StopAt::Commit),
    ))
}

/// The commit `item` is handed over at: the head of the worktree, which
/// carries the item's `Item:` trailer where the project has trailers on
/// (`checks::require_trailer`). In a seat's own worktree, nothing is to
/// be beside it, as its merge requires; the main checkout at width one
/// is the person's, and its merge is not held to that.
fn handed_commit(p: &Project, item: ItemId) -> Result<String, CliError> {
    let head = checks::git_head(&p.work)?;
    if p.config.trailers {
        checks::require_trailer(&checks::commit_message(&p.work, &head)?, item, &head)?;
    }
    if !super::git::same_dir(&p.work, &p.root) {
        holds_only_the_commit(item, &worktree_status(&p.work)?, Seen::BeforeChecks)?;
    }
    Ok(head)
}

/// What `ris done` says of `item`, handed over at `commit`: that its work
/// `started`, or was running already; and where its seat is paused at
/// its commit (`at_commit`), that the merge waits for `ris up`.
fn handed_said(item: ItemId, commit: &str, started: bool, at_commit: bool) -> Output {
    let short = ris::git::short(commit);
    let runs = if started {
        "ris runs its checks on it, then its merge when its turn comes"
    } else {
        "its work is running already, and goes on"
    };
    let waits = if at_commit {
        "; you are paused at your commit, so its merge waits for `ris up`"
    } else {
        ""
    };
    Output::of(
        format!(
            "{item} handed over at {short}: {runs}{waits}\n  next: end your session; ris starts \
             you again if a check fails or the merge is refused"
        ),
        &schema::HandedOver {
            item,
            commit: commit.to_owned(),
            started,
        },
    )
}

/// `ris merge`: start the merge of a done `item` apart from the command,
/// or join it where it runs, and say where it stands; a merge that has
/// landed gives the merge the log records. A rebase a merge of the item
/// left unfinished is aborted first, as for `ris done`. A seat's request is recorded
/// as a hand-over, as `ris done`'s is, and is refused while the seat is
/// paused at its commit.
pub(crate) fn request_merge(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let dir = work::dir(&p.root, item, Kind::Merge);
    let running = work::stands(&dir) == Stands::Running;
    let l = p.load()?;
    if !running {
        if let Some(out) = landed(&l, item) {
            return Ok(out);
        }
        refuse_merge(&l, actor, item)?;
    }
    abort_cut_rebase(p, item)?;
    if let Actor::Agent(seat) = actor {
        p.run(&Command::HandOver {
            item,
            by: seat.clone(),
            commit: CommitHash(checks::git_head(&p.work)?),
        })?;
    }
    let started = start(p, work::seat_name(actor), item, Kind::Merge)?;
    Ok(merge_said(item, started, actor))
}

/// Refuse a merge of `item` that is not to start, with the log as `l`
/// holds it: one of an item that is not done, which the core refuses,
/// and one by a seat paused at its commit. The core is asked on the
/// state `l` holds, which writes nothing: a merge recorded to ask it
/// would land where the item was made done since `l` was loaded.
fn refuse_merge(l: &Loaded, actor: &Actor, item: ItemId) -> Result<(), CliError> {
    ris_core::command::apply(
        &l.state,
        &Command::Merge {
            item,
            commit: CommitHash(String::new()),
            lines: None,
        },
    )?;
    if let Actor::Agent(seat) = actor {
        ris_core::command::merge_may_start(&l.state, seat, item).map_err(CliError::Refused)?;
    }
    Ok(())
}

/// What `ris merge` says of `item`'s merge, `started` or joined, as
/// `actor` asked for it.
fn merge_said(item: ItemId, started: bool, actor: &Actor) -> Output {
    let stands = if started {
        "its merge is in the line: it waits for its turn, then runs every check"
    } else {
        "its merge is running already, and goes on"
    };
    let next = match actor {
        Actor::Agent(_) => "end your session; ris starts you again if the merge is refused",
        Actor::Person => "`ris status` shows where it stands",
    };
    Output::of(
        format!("{item}: {stands}\n  next: {next}"),
        &schema::MergeAsked::Requested(schema::MergeRequested { item, started }),
    )
}

/// Start the work of `kind` on `item` for `seat`, with this command's
/// own arguments, in the directory the command runs in: whether one was
/// started, `false` where one runs already.
fn start(p: &Project, seat: &str, item: ItemId, kind: Kind) -> Result<bool, CliError> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    work::start(
        &work::dir(&p.root, item, kind),
        &std::env::current_dir()?,
        seat,
        &args,
    )
}

/// For the worker, before it does the work of `kind` on `item` for
/// `actor`: name its own process in the log, and, for a seat's work,
/// end itself with the checks it runs once the log has the seat brought
/// down at once (`ris::process`). The person is never brought down, so
/// their work runs to its end. The machine is kept awake while the
/// worker lives (`ris::awake`).
pub(crate) fn begun(p: &Project, actor: &Actor, item: ItemId, kind: Kind) -> Result<(), CliError> {
    ris::awake::hold_own(&p.config.runner);
    p.run(&Command::WorkBegin {
        item,
        kind,
        by: actor.clone(),
        process: ris::process::own(),
    })?;
    if let Actor::Agent(seat) = actor {
        ris::process::end_on_stop(&p.root, seat, ris::process::Ends::Work);
    }
    Ok(())
}

/// The merge of `item` the log records, as `ris merge` prints one, when
/// the item is merged.
fn landed(l: &Loaded, item: ItemId) -> Option<Output> {
    let Some(ItemState::Merged { commit, .. }) = l.state.items.get(&item).map(|i| &i.state) else {
        return None;
    };
    let commit = commit.0.clone();
    Some(Output::of(
        ris::render::item_calls::merged(item, &commit),
        &schema::MergeAsked::Landed(schema::Merged { item, commit }),
    ))
}

#[cfg(test)]
#[path = "tests/work.rs"]
mod tests;
