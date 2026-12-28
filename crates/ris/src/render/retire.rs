//! What is said of the open requests to retire an item, stated once:
//! the list `ris status`, `ris summary` and the Decisions view give the
//! person, apart from the decisions and counted apart, each with its
//! item, the seat that asked and its reason; and what `ris item retire`
//! and `ris item retire-request` print of what they did.

use ris_core::ids::{AgentName, ItemId};

use crate::project::Loaded;
use crate::schema::OpenRetireRequest;

/// The open requests to retire an item, in item id order.
pub fn open(l: &Loaded) -> Vec<OpenRetireRequest> {
    l.state
        .retire_requests()
        .map(|(item, request)| {
            let reason = l.text(request.at, "reason");
            OpenRetireRequest {
                item: item.id,
                seat: request.by.clone(),
                reason: reason.to_owned(),
                said: format!("{} asks to retire {}: {reason}", request.by, item.id),
            }
        })
        .collect()
}

/// How many requests wait on the person, in words; none where none is
/// open.
pub fn waiting(requests: &[OpenRetireRequest]) -> Option<String> {
    (!requests.is_empty()).then(|| {
        format!(
            "{} retire request(s) wait on you, apart from the decisions",
            requests.len()
        )
    })
}

/// The lines the person reads `requests` in: how many wait, each on a
/// line of its own, and the commands that answer one. Nothing where none
/// is open.
pub fn lines(requests: &[OpenRetireRequest]) -> String {
    waiting(requests).map_or_else(String::new, |head| {
        let each: String = requests.iter().map(|r| format!("  {}\n", r.said)).collect();
        format!("{head}\n{each}  next: {ANSWERS}\n")
    })
}

/// The commands that answer a request to retire `<item>`.
pub const ANSWERS: &str = "`ris item retire <item> --reason \"...\"` retires it; \
     `ris item retire-request <item> --refuse --reason \"...\"` returns it to ready \
     and tells the seat";

/// The commands that answer a request to retire `item`: `ANSWERS` with
/// the item put in.
fn answers_for(item: ItemId) -> String {
    ANSWERS.replace("<item>", &item.to_string())
}

/// What `ris item retire-request` prints once a seat has asked: that
/// `item` waits on the person, and the commands that answer.
pub fn asked(item: ItemId) -> String {
    format!(
        "asked the person to retire {item}; it is set aside until they answer ({})",
        answers_for(item)
    )
}

/// What `ris item retire-request --refuse` prints: whose request was
/// refused, and the `state` the item is in after it.
pub fn refused(seat: &AgentName, item: ItemId, state: &str) -> String {
    format!("refused {seat}'s request to retire {item}, and sent it the reason; {item} is {state}")
}

/// What `ris item retire` prints of `seat`, whose claim of `item` the
/// retire ended: that the handoff saying so was `sent`, or why it was
/// not, with the command that sends one.
pub fn claim_ended(seat: &AgentName, item: ItemId, sent: Result<(), String>) -> String {
    match sent {
        Ok(()) => format!("  {seat} held {item}: told by a handoff that its claim ended"),
        Err(why) => format!(
            "  {seat} held {item}, and the handoff telling it so was not sent ({why})\n  next: \
             `ris send {seat} --kind handoff --about {item} \"...\"`"
        ),
    }
}

#[cfg(test)]
#[path = "tests/retire.rs"]
mod tests;
