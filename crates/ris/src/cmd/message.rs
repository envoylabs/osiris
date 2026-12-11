//! Messages: `ris inbox` and `ris send`.

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::MessageKind;

use super::action::close_checked;

/// `ris inbox`: the person's decision queue, or an agent's items and
/// current messages, with `all` every message. The person's runs the
/// checks of their open actions first.
pub(crate) fn inbox(p: &mut Project, actor: &Actor, all: bool) -> Result<Output, CliError> {
    let closed = close_checked(p, actor)?;
    Ok(render::inbox(&p.load()?, actor, all, closed))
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
