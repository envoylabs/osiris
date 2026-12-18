//! Messages: `ris inbox` and `ris send`.

use std::collections::BTreeMap;

use ris::project::{CliError, Loaded, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::{ItemState, MessageKind};

use super::action::close_checked;
use super::git::git;

/// `ris inbox`: the person's decision queue, or an agent's items and
/// current messages, with `all` every message. The person's runs the
/// checks of their open actions first.
pub(crate) fn inbox(p: &mut Project, actor: &Actor, all: bool) -> Result<Output, CliError> {
    let closed = close_checked(p, actor)?;
    let l = p.load()?;
    let commits = match actor {
        Actor::Agent(seat) => commits_in_hand(p, &l, seat),
        Actor::Person => BTreeMap::new(),
    };
    Ok(render::inbox(&l, actor, all, closed, &commits))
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
/// one whose `Item:` trailer names it, or, in a project with trailers
/// off, any commit at all, since nothing else in a message names an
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
    p: &mut Project,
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

#[cfg(test)]
#[path = "tests/message.rs"]
mod tests;
