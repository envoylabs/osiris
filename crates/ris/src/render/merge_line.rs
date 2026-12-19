//! What is said of a merge that waits its turn in the line of merges
//! (`crate::merge_line`), stated once: `ris merge` prints it while it
//! waits, and `ris status` and `ris summary` say it of a seat. And what
//! is said of a merge that left the line, which the merge or supervisor
//! that takes it out prints, and the seat's inbox shows.

use ris_core::ids::{AgentName, ItemId};

use crate::schema::SeatMergeLine;
use crate::status::ago;

/// What a waiting merge waits for: which item is being merged, by which
/// seat and for how long, and how many merges are ahead of it.
pub fn waits(waits: &SeatMergeLine) -> String {
    format!(
        "{} ({}) is being merged, for {}, and {} ahead of it",
        waits.merging,
        waits.merging_seat,
        ago(waits.merging_seconds),
        match waits.ahead {
            1 => "1 merge is".to_owned(),
            n => format!("{n} merges are"),
        }
    )
}

/// What a seat's line says of its merge that waits its turn.
pub fn seat_waits(line: &SeatMergeLine) -> String {
    format!("it waits its turn to merge: {}", waits(line))
}

/// What `ris merge` of `item` says while it waits its turn: what it
/// waits for, that it waits for as long as that takes, and that its
/// commit may be changed until its turn comes.
pub fn merge_waits(item: ItemId, line: &SeatMergeLine) -> String {
    format!(
        "{item} waits its turn to merge: {}; it is made when they have ended, however long \
         that takes. Until its turn its commit may still be changed, and the merge takes the \
         commit it finds then",
        waits(line)
    )
}

/// What is said when the merge of `item`, which `seat` holds, is taken
/// out of the line because its process is gone.
pub fn gone(item: ItemId, seat: &AgentName) -> String {
    format!(
        "{item}'s merge ({seat}) left the line of merges: its process is gone, and `ris done \
         {item}` asks for it again"
    )
}

#[cfg(test)]
#[path = "tests/merge_line.rs"]
mod tests;
