//! What a page of the window on the work may ask the window's process
//! to do (D-219): a fixed set of acts, each one a command of `ris` that
//! the process does with the command's own function, as the actor who
//! opened the window, and answers with what the command says or its
//! refusal.
//!
//! This is the whole of what a page can change. The page sends what it
//! asks as JSON ([`Asked`]), with [`SCRIPT`]'s one function,
//! `act(asked, done)`; the window hands the text to the process
//! (`crates/ris-window`, `Act`), which reads it here ([`asked`]) and
//! refuses anything that is not one of the acts, word for word: an act
//! it does not have, a key it does not know, a value of another type.
//! The answer is [`Answer`], as JSON ([`answer`]).
//!
//! Who acts is not in what is asked and no page says it: it is the
//! actor `ris` read from the environment for the command that opened
//! the window, which a window is refused unless it is the person
//! (`crate::ui::may_start`), and each act passes the check its command
//! makes of the actor.

use ris_core::ids::{DecisionId, ItemId};
use serde::{Deserialize, Serialize};

/// The path the window serves the acts at, without its leading slash:
/// what the page's script asks at.
pub const ASKS: &str = "act";

/// The header the page's script sends what it asks in, which is the one
/// the window reads it from (`ris_window::ASKED`; a test of a `ris`
/// built with a window holds the two to one name).
pub const ASKED_IN: &str = "ris-asked";

/// The script, defining `act(asked, done)`.
pub const SCRIPT: &str = include_str!("../assets/act.js");

/// One thing a page asks for, named by its `act`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case", deny_unknown_fields)]
pub enum Asked {
    /// Take the decision `decision` as its option `option`, as `ris
    /// decide <decision> --choose <option> --reason <reason>` does; with
    /// no `reason`, as the command with none.
    Decide {
        decision: DecisionId,
        option: usize,
        #[serde(default)]
        reason: String,
    },
    /// Take the decision `decision` by an answer outside its options,
    /// `other`, as `ris decide <decision> --other <other> --reason
    /// <reason>` does; with no `reason`, as the command with none.
    DecideOther {
        decision: DecisionId,
        other: String,
        #[serde(default)]
        reason: String,
    },
    /// Say what is wrong, `wrong`, at numbered `place` of the leap
    /// `draw`, as `ris leap --answer <wrong> --draw <draw> --place
    /// <place>` does, with `--about <about>` where `about` is an item
    /// and not null.
    LeapAnswer {
        draw: u64,
        place: usize,
        about: Option<ItemId>,
        wrong: String,
    },
    /// Say that nothing is wrong at numbered `place` of the leap
    /// `draw`, as `ris leap --nothing-wrong --draw <draw> --place
    /// <place>` does.
    LeapNothingWrong { draw: u64, place: usize },
}

/// What `text`, sent by a page, asks for; or the refusal of a text that
/// is not one of the acts.
pub fn asked(text: &str) -> Result<Asked, String> {
    serde_json::from_str(text)
        .map_err(|e| format!("refused: the window takes no such act from a page: {e}"))
}

/// What a page is answered: whether the act was done, and what the
/// command that does the same says of it, or its refusal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub ok: bool,
    pub said: String,
}

/// The answer to a page, as JSON, for an act that said `done` or was
/// refused with it.
pub fn answer(done: Result<String, String>) -> String {
    let (ok, said) = match done {
        Ok(said) => (true, said),
        Err(refusal) => (false, refusal),
    };
    serde_json::to_string(&Answer { ok, said }).expect("an answer serialises")
}

#[cfg(test)]
#[path = "tests/act.rs"]
mod tests;
