//! The two commands by which the person answers a seat's request to
//! retire an item, stated once: a refusal's next step and the views that
//! list the open requests both give them from here, so a change to what
//! either command takes is made in one place.

use std::fmt::Display;

/// The command that retires `item`, with a place for the reason it
/// requires. `item` is an item's id, or a place for one.
pub fn retire(item: impl Display) -> String {
    format!("ris item retire {item} --reason \"<why>\"")
}

/// The command that refuses the request to retire `item`, with a place
/// for the reason it requires. `item` is an item's id, or a place for
/// one.
pub fn refuse(item: impl Display) -> String {
    format!("ris item retire-request {item} --refuse --reason \"<why>\"")
}

#[cfg(test)]
#[path = "tests/retire_answers.rs"]
mod tests;
