//! What `ris leap` prints: the places a leap drew, each with what ris
//! holds about it, and the person's answer at one of them.

use crate::map::level_word;
use crate::schema::{LastChange, LeapAnswered, LeapDrawn, LeapPlace, SpotReading};
use itertools::Itertools;

/// A leap drawn: a head line, the command that answers it, and each
/// place with its orientation and its code.
pub fn drawn(leap: &LeapDrawn) -> String {
    let head = format!(
        "leap {} of {} at {}: {} place(s)",
        leap.draw,
        leap.phase,
        leap.commit,
        leap.places.len()
    );
    let answer = format!(
        "  say what is wrong at one: ris leap --answer \"what is wrong\" --draw {} --place N [--about I-n]",
        leap.draw
    );
    std::iter::once(head)
        .chain(std::iter::once(answer))
        .chain(leap.places.iter().map(place))
        .join("\n")
}

/// One place: where it is, what ris holds about it, and its lines.
fn place(p: &LeapPlace) -> String {
    let at = &p.at;
    let changed = if at.changed {
        "changed in the phase"
    } else {
        "not changed in the phase"
    };
    let lines = p
        .code
        .lines()
        .zip(at.start..)
        .map(|(line, n)| format!("    {n:>5} | {line}"));
    [
        String::new(),
        format!(
            "{}. {}:{}-{} {} ({changed})",
            p.place, at.path, at.start, at.end, at.function
        ),
        format!("   {}", last_changed(p.last_changed.as_ref())),
        format!("   {}", risk(p)),
        format!("   {}", spot(&p.spot_picks)),
    ]
    .into_iter()
    .chain(lines)
    .join("\n")
}

fn last_changed(change: Option<&LastChange>) -> String {
    match change {
        None => "last changed: git names no commit".into(),
        Some(LastChange {
            commit,
            item: Some(item),
            goal,
            phase,
        }) => format!(
            "last changed by {item}{}, at commit {commit}: {}",
            phase.map(|p| format!(" in {p}")).unwrap_or_default(),
            goal.as_deref().unwrap_or("")
        ),
        Some(LastChange { commit, .. }) => {
            format!("last changed at commit {commit}, which is no item's")
        }
    }
}

fn risk(p: &LeapPlace) -> String {
    let level = match &p.risk {
        None => "risk: none rated, the phase did not change the file".to_owned(),
        Some(r) => {
            let judged = r.judged.as_ref().map_or(String::new(), |j| {
                format!("; judged {} by {}: {}", level_word(j.level), j.seat, j.why)
            });
            format!(
                "risk: {} (computed {}{judged})",
                level_word(r.level),
                level_word(r.computed.level)
            )
        }
    };
    format!("{level}; {} file(s) depend on it", p.dependents)
}

fn spot(picks: &[u64]) -> String {
    if picks.is_empty() {
        "no spot check has drawn it".into()
    } else {
        format!(
            "a spot check has drawn it (pick {}); what it found is shown once you answer",
            picks.iter().join(", ")
        )
    }
}

/// An answer recorded: where its item went, and then what spot checks
/// found at the same place.
pub fn answered(a: &LeapAnswered) -> String {
    let destination = match (a.phase, a.about) {
        (Some(phase), Some(about)) => format!("{phase}, about {about}"),
        _ => "backlog".into(),
    };
    let head = format!("added {} to {destination}", a.item);
    let readings = if a.spot.is_empty() {
        vec!["no spot check has drawn this place".to_owned()]
    } else {
        a.spot.iter().map(reading).collect()
    };
    std::iter::once(head).chain(readings).join("\n")
}

/// What one spot check found at the place. One that has not finished
/// reading is said to have found nothing yet, never nothing.
fn reading(r: &SpotReading) -> String {
    let found = r
        .found
        .iter()
        .map(|f| format!("\n  {} {}", f.item, f.goal))
        .join("");
    let said = match (r.finished, r.found.is_empty()) {
        (true, true) => "found nothing here".to_owned(),
        (true, false) => format!("found:{found}"),
        (false, true) => "has not finished reading, and has found nothing here yet".to_owned(),
        (false, false) => format!("has not finished reading, and has found so far:{found}"),
    };
    format!("spot check {} by {} {said}", r.pick, r.seat)
}

#[cfg(test)]
#[path = "tests/leap.rs"]
mod tests;
