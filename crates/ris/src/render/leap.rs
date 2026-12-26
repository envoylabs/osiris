//! What `ris leap` prints: the places a leap drew, each with what ris
//! holds about it, and the person's answer at one of them; and the
//! document the window's Leap view draws, which carries the same words.

use std::collections::BTreeMap;

use crate::colour::LineColours;
use crate::map::level_word;
use crate::progress::STALE_AFTER;
use crate::schema::{
    LastChange, LeapAnswered, LeapDrawn, LeapPlace, LeapShown, LeapView, SpotReading,
};
use itertools::Itertools;
use ris_core::ids::PhaseId;

/// A leap's head line: its number, its phase, the commit it was drawn
/// at and how many places it drew.
fn head(leap: &LeapDrawn) -> String {
    format!(
        "leap {} of {} at {}: {} place(s)",
        leap.draw,
        leap.phase,
        leap.commit,
        leap.places.len()
    )
}

/// The command that records what is wrong at `place` of the leap
/// `draw`: `place` is the place's number, or what stands for one.
fn answer_command(draw: u64, place: &str) -> String {
    format!("ris leap --answer \"what is wrong\" --draw {draw} --place {place} [--about I-n]")
}

/// The line under a leap's head that says how one of its places is
/// answered.
fn answer_line(leap: &LeapDrawn) -> String {
    format!(
        "  say what is wrong at one: {}",
        answer_command(leap.draw, "N")
    )
}

/// A leap drawn: a head line, the command that answers it, and each
/// place with its orientation and its code.
pub fn drawn(leap: &LeapDrawn) -> String {
    [head(leap), answer_line(leap)]
        .into_iter()
        .chain(leap.places.iter().map(place))
        .join("\n")
}

/// How showing a leap in the window on the work went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Window {
    /// A window was open already; its Leap view takes the leap in.
    AlreadyOpen,
    /// The window was opened on its Leap view.
    Opened,
    /// No window opened, and why.
    NotOpened(String),
}

/// A leap drawn for the window. Where the window shows it: its head
/// line, the command that answers it, and the line that says which
/// window shows it. Where no window opened: the line saying why, and
/// under it the leap as [`drawn`] prints it, since the draw is recorded
/// and no command prints an earlier leap again.
pub fn in_window(leap: &LeapDrawn, window: &Window) -> String {
    let shown = |line: &str| [head(leap), answer_line(leap), line.to_owned()].join("\n");
    match window {
        Window::AlreadyOpen => {
            shown("the window on the work is already open: its Leap view shows this leap")
        }
        Window::Opened => shown(
            "opened the window on the work on its Leap view, which shows this leap; \
             it stays until you close it",
        ),
        Window::NotOpened(why) => format!(
            "the window on the work did not open: {}\n{}",
            why.lines().next().unwrap_or(""),
            drawn(leap)
        ),
    }
}

/// Where a place is: its number in the leap, its file, lines and
/// function, and whether the phase changed it.
fn heading(p: &LeapPlace) -> String {
    let at = &p.at;
    let changed = if at.changed {
        "changed in the phase"
    } else {
        "not changed in the phase"
    };
    format!(
        "{}. {}:{}-{} {} ({changed})",
        p.place, at.path, at.start, at.end, at.function
    )
}

/// What ris holds about a place, a line each: what last changed it, its
/// file's risk and dependents, and whether a spot check drew it.
fn orientation(p: &LeapPlace) -> Vec<String> {
    vec![
        last_changed(p.last_changed.as_ref()),
        risk(p),
        spot(&p.spot_picks),
    ]
}

/// One place: where it is, what ris holds about it, and its lines.
fn place(p: &LeapPlace) -> String {
    let lines = p
        .code
        .lines()
        .zip(p.at.start..)
        .map(|(line, n)| format!("    {n:>5} | {line}"));
    [String::new(), heading(p)]
        .into_iter()
        .chain(orientation(p).iter().map(|line| format!("   {line}")))
        .chain(lines)
        .join("\n")
}

/// The Leap view's document, built at `built_at`: `read` is the latest
/// leap of the open phase `open` with the colours of its code, or none
/// where no leap was drawn in it. Each place carries the words
/// [`drawn`] prints for it, so the view writes none of its own.
pub fn view(
    open: Option<PhaseId>,
    read: Option<(LeapDrawn, BTreeMap<String, LineColours>)>,
    built_at: u64,
) -> LeapView {
    let line = match (&read, open) {
        (Some((leap, _)), _) => head(leap),
        (None, Some(phase)) => {
            format!("no leap has been drawn in {phase}: `ris leap` draws one and shows it here")
        }
        (None, None) => "no phase is open, and a leap is drawn in the open phase".to_owned(),
    };
    let shown = read.iter().flat_map(|(leap, _)| {
        leap.places.iter().map(|p| LeapShown {
            heading: heading(p),
            orientation: orientation(p),
            answer: answer_command(leap.draw, &p.place.to_string()),
        })
    });
    LeapView {
        line,
        shown: shown.collect(),
        colours: read
            .as_ref()
            .map_or_else(BTreeMap::new, |(_, colours)| colours.clone()),
        leap: read.map(|(leap, _)| leap),
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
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
