//! The kinds of id `ris show` takes, stated once, and the three texts
//! that list them: the root help's line, the line that ends the
//! person's inbox, and the refusal of a text that is no id.

use itertools::Itertools;
use ris_core::ids::{ActionId, DecisionId, EvidenceId, ItemId, MessageId, PhaseId};

/// Each kind of id `ris show` takes, as the form it is written in and
/// the word for the kind, in the order every list of them gives. The
/// prefixes are the id types' own.
pub fn kinds() -> [(String, &'static str); 6] {
    let numbered = |prefix: &str| format!("{prefix}-n");
    [
        (numbered(ItemId::PREFIX), "item"),
        (numbered(DecisionId::PREFIX), "decision"),
        (numbered(ActionId::PREFIX), "action"),
        (numbered(PhaseId::PREFIX), "phase"),
        (numbered(MessageId::PREFIX), "message"),
        (format!("{}-<hash>", EvidenceId::PREFIX), "evidence"),
    ]
}

/// Every kind of id as its form and its word, `between` between kinds.
fn each_named(between: &str) -> String {
    kinds()
        .iter()
        .map(|(form, word)| format!("{form} {word}"))
        .join(between)
}

/// The root help's last line: every kind of id, and that `ris show`
/// prints any of them.
pub fn help_line() -> String {
    format!(
        "Ids: {}. `ris show <id>` prints any of them.",
        each_named(", ")
    )
}

/// The line that ends the person's inbox, with no newline: every kind of
/// id, in columns three spaces apart.
pub fn footer_line() -> String {
    format!("ids:     {}", each_named("   "))
}

/// Why `id` is refused as no id: every kind it could have been, the
/// last after "or".
pub fn not_an_id(id: &str) -> String {
    let named: Vec<String> = kinds()
        .iter()
        .map(|(form, word)| format!("{form} ({word})"))
        .collect();
    let (last, rest) = named.split_last().expect("there are kinds of id");
    format!(
        "`{id}` is not an id; use {} or {last}; the hyphen is optional",
        rest.join(", ")
    )
}

#[cfg(test)]
#[path = "tests/ids.rs"]
mod tests;
