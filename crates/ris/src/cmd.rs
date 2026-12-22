//! What each `ris` command does, grouped by area. `main.rs` holds the
//! argument types and the dispatch; the arm of a command there calls
//! the function here that is named for it.

pub(crate) mod action;
pub(crate) mod audit;
pub(crate) mod check;
pub(crate) mod decision;
pub(crate) mod git;
pub(crate) mod hook;
pub(crate) mod install;
pub(crate) mod item;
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
use ris_core::ids::{Actor, AgentName, ItemId};

/// Item ids as a line of text reads them: `I-3, I-7`.
fn id_list(items: &[ItemId]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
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
