//! Messages: `ris inbox` and `ris send`.

use std::collections::BTreeMap;

use ris::project::{Appended, CliError, Loaded, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::{ItemState, MessageKind};

use super::action::{close_checked, lines};
use super::git::git;

/// `ris inbox`: the person's decision queue, or an agent's items and
/// current messages, with `all` every message. The person's runs the
/// checks of their open actions first. Written with `styling`.
pub(crate) fn inbox(
    p: &Project,
    actor: &Actor,
    all: bool,
    styling: ris::style::Styling,
) -> Result<Output, CliError> {
    let (runs, appended) = close_checked(p, &Appended::none(), actor)?;
    let closed = lines(runs);
    let l = p.load_after(&appended)?;
    let held = match actor {
        Actor::Agent(seat) => held(p, &l, seat),
        Actor::Person => render::Held::default(),
    };
    Ok(render::inbox(&l, actor, all, closed, &held, styling))
}

/// What the inbox of `seat` shows of the items it has in hand, read from
/// git and from their work under `.osiris/work/` ([`render::Held`]).
fn held(p: &Project, l: &Loaded, seat: &AgentName) -> render::Held {
    let in_hand: Vec<ItemId> = l.state.held_by(seat);
    let working: std::collections::BTreeSet<ItemId> = ris::work::running(&p.root)
        .into_iter()
        .filter(|w| w.seat == seat.0 && in_hand.contains(&w.item))
        .map(|w| w.item)
        .collect();
    let failed = in_hand
        .iter()
        .filter(|i| !working.contains(i) && l.state.handed_over.contains_key(i))
        .filter_map(|i| {
            let printed = hand_over_failure(p, *i);
            ris::hand::not_landed(&l.log, &l.state, *i, seat, printed, &p.policy)
                .map(|why| (*i, why))
        })
        .collect();
    render::Held {
        commits: commits_in_hand(p, l, seat),
        working,
        failed,
    }
}

/// What the latest work of a hand-over of `item` printed, as it stands
/// in its directory, where it ended without success: that of `ris done`
/// or of `ris merge`, whichever wrote last. Unchecked: what of it the
/// inbox shows is [`ris::hand::not_landed`]'s to say.
fn hand_over_failure(p: &Project, item: ItemId) -> Option<String> {
    [ris::work::Kind::Done, ris::work::Kind::Merge]
        .into_iter()
        .filter_map(|kind| ris::work::failed(&ris::work::dir(&p.root, item, kind)))
        .max_by_key(|(at, _)| *at)
        .map(|(_, printed)| printed)
}

/// For each done item `seat` has in hand, whether its branch carries
/// the item's commit: read from the commits in the caller's worktree
/// since the phase branch, or the main line where there is none. An
/// item is left out when git cannot say.
fn commits_in_hand(p: &Project, l: &Loaded, seat: &AgentName) -> BTreeMap<ItemId, bool> {
    let done: Vec<ItemId> = l
        .state
        .in_hand(seat)
        .filter(|i| matches!(i.state, ItemState::Done { .. }))
        .map(|i| i.id)
        .collect();
    if done.is_empty() {
        return BTreeMap::new();
    }
    let base = ris::status::phase_branch(p, l).unwrap_or_else(|| p.config.main_line.clone());
    let Ok(log) = git(
        &p.work,
        &["log", "-z", "--format=%B", &format!("{base}..HEAD")],
    ) else {
        return BTreeMap::new();
    };
    let messages: Vec<&str> = log.split('\0').filter(|m| !m.trim().is_empty()).collect();
    committed(&done, &messages, p.config.trailers)
}

/// For each of the `done` items, whether one of the commit `messages`
/// (those on a seat's branch and not yet on the phase's) is its commit:
/// one whose `Item:` trailer cites it, or, in a project with trailers
/// off, any commit at all, since nothing else in a message cites an
/// item and the branch carries one item's commit at a time.
pub(crate) fn committed(
    done: &[ItemId],
    messages: &[&str],
    trailers: bool,
) -> BTreeMap<ItemId, bool> {
    let named: Vec<ItemId> = messages
        .iter()
        .flat_map(|m| ris::checks::item_trailers(m))
        .filter_map(Result::ok)
        .collect();
    done.iter()
        .map(|i| {
            let carried = if trailers {
                named.contains(i)
            } else {
                !messages.is_empty()
            };
            (*i, carried)
        })
        .collect()
}

/// `ris send`: a typed message to one seat.
pub(crate) fn send(
    p: &Project,
    actor: &Actor,
    to: &str,
    kind: MessageKind,
    about: Option<ItemId>,
    body: &str,
) -> Result<Output, CliError> {
    if !p.config.agents.contains_key(to) {
        return Err(CliError::UnknownAgent(to.to_owned()));
    }
    let body = p.text("body", body)?;
    let (l, _) = p.run(&Command::MessageSend {
        from: actor.clone(),
        to: AgentName(to.to_owned()),
        kind,
        about,
        body,
    })?;
    let id = l.state.messages.last().expect("just sent").id;
    Ok(Output::of(
        format!("sent {id} to {to}"),
        &schema::Sent { message: id },
    ))
}

/// Send `seat`, from the person, a handoff about `about` that says
/// `body`, in a process that has appended `appended`
/// (`Project::run_after`'s result). The message ris itself writes
/// to a seat on the person's behalf: a claim a retire ended, work passed
/// on at a usage limit, a worktree `ris up` could not rebase.
pub(crate) fn hand_off(
    p: &Project,
    appended: &Appended,
    seat: &AgentName,
    about: Option<ItemId>,
    body: &str,
) -> Result<(Loaded, Vec<ris_core::Event>, Appended), CliError> {
    let handoff = Command::MessageSend {
        from: Actor::Person,
        to: seat.clone(),
        kind: MessageKind::Handoff,
        about,
        body: p.text("body", body)?,
    };
    p.run_after(appended, &handoff)
}

#[cfg(test)]
#[path = "tests/message.rs"]
mod tests;
