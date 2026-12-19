//! A log a test writes through the core, one command after another,
//! loaded as `ris` loads a project's log. What a command decides, and
//! what it prints of the state it leaves, is a function of that loaded
//! log, so a test of either calls the function on a log made here and
//! starts no process.

use ris_core::command::{Command, Tag, apply, seal};
use ris_core::event::Salt;
use ris_core::ids::AgentName;
use ris_core::state::State;
use ris_core::text::{Policy, Text};

use crate::config::SpotScope;
use crate::project::{Loaded, with_own};

/// `s` as text that passed the scan, under a policy that refuses nothing
/// a test writes.
pub(crate) fn text(s: &str) -> Text {
    Text::new("text", s, &Policy::default()).expect("the text passes the scan")
}

/// The seat named `name`.
pub(crate) fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

/// `ris item add <goal>` with nothing else given, tagged as `tag` says.
pub(crate) fn add(goal: &str, tag: Tag) -> Command {
    Command::ItemAdd {
        tag,
        goal: text(goal),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: ris_core::command::Rework::Unstated,
    }
}

/// `ris phase open <goal>`.
pub(crate) fn open(goal: &str) -> Command {
    Command::PhaseOpen {
        goal: text(goal),
        move_on: false,
        branch: None,
    }
}

/// The log `commands` write to an empty project, loaded. Each command
/// is applied to the state the ones before it left, and its events are
/// sealed at one time, later than the command before. Panics, naming
/// the command, where one is refused.
pub(crate) fn loaded(commands: impl IntoIterator<Item = Command>) -> Loaded {
    after(
        Loaded::new(Vec::new(), State::default(), SpotScope::Off),
        commands,
    )
}

/// The log of `before` with what `commands` write after it, loaded, as
/// [`loaded`] writes them.
pub(crate) fn after(before: Loaded, commands: impl IntoIterator<Item = Command>) -> Loaded {
    commands.into_iter().fold(before, |l, command| {
        let effects = apply(&l.state, &command)
            .unwrap_or_else(|refusal| panic!("{:?} refused: {refusal}", command.kind()));
        let at = l.log.len() as u64 + 1;
        let events = seal(&l.state, effects, at, || Salt([0; 16]));
        with_own(l, &events, SpotScope::Off).expect("the log folds")
    })
}
