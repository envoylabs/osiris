//! What each `ris` command does, grouped by area. `main.rs` holds the
//! argument types and the dispatch; the arm of a command there calls
//! the function here that is named for it.

pub(crate) mod action;
pub(crate) mod audit;
pub(crate) mod check;
pub(crate) mod checkpoint;
pub(crate) mod decision;
pub(crate) mod git;
pub(crate) mod hook;
pub(crate) mod install;
pub(crate) mod item;
pub(crate) mod leap;
pub(crate) mod log;
pub(crate) mod logs;
pub(crate) mod map;
pub(crate) mod merge;
pub(crate) mod message;
pub(crate) mod phase;
pub(crate) mod role;
pub(crate) mod rules;
pub(crate) mod seat;
pub(crate) mod setup;
pub(crate) mod skill;
pub(crate) mod supervise;
pub(crate) mod tool;
pub(crate) mod ui;
pub(crate) mod up;
pub(crate) mod view;
pub(crate) mod work;

#[cfg(test)]
#[path = "cmd/tests/own.rs"]
pub(crate) mod own;

use ris::project::CliError;
use ris::render::comma_list;
use ris_core::ids::{Actor, AgentName, ItemId};

fn items_made_ready(events: &[ris_core::Event]) -> Vec<ItemId> {
    events
        .iter()
        .filter_map(|event| match event.structure {
            ris_core::Structure::ItemReady { item, .. } => Some(item),
            _ => None,
        })
        .collect()
}

fn ready_again(items: &[ItemId]) -> String {
    if items.is_empty() {
        String::new()
    } else {
        format!("; ready again: {}", comma_list(items))
    }
}

/// The seat running a command that is an agent's only.
fn agent_only(actor: &Actor) -> Result<AgentName, CliError> {
    match actor {
        Actor::Agent(name) => Ok(name.clone()),
        Actor::Person => Err(CliError::Other(
            "this command is an agent's: set RIS_AGENT=<name>".into(),
        )),
    }
}
