//! What is said of the open requests to retire an item, stated once:
//! the list `ris status`, `ris summary` and the Decisions view give the
//! person, apart from the decisions and counted apart, each with its
//! item, the seat that asked and its reason.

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
