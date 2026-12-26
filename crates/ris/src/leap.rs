//! The person's leap: places in the code drawn at random as the spot
//! check draws them (`crate::spot`), each put before the person with
//! what ris holds about it, so that they read code they did not choose
//! and say what is wrong there. Everything here works out from the log
//! and a survey already read; the git and the log writes are the
//! command's (`ris leap`).

use crate::project::Loaded;
use crate::schema::{LastChange, LeapPlace, LeapTotals, SpotReading};
use crate::spot::{Place, Survey};
use ris_core::event::Structure;
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::ReviewKind;

/// The places of a leap, each with what ris holds about it. `changes`
/// holds, for each place in turn, the commit that last changed one of
/// its lines and the item whose work that commit is, where git names
/// one.
pub fn places(
    l: &Loaded,
    survey: &Survey,
    drawn: &[Place],
    changes: &[Option<(String, Option<ItemId>)>],
) -> Vec<LeapPlace> {
    drawn
        .iter()
        .zip(changes)
        .enumerate()
        .map(|(n, (place, change))| {
            let node = survey.map.nodes.iter().find(|n| n.path == place.path);
            LeapPlace {
                place: n + 1,
                at: place.clone(),
                code: code(&survey.tree, place),
                last_changed: change
                    .as_ref()
                    .map(|(commit, item)| last_change(l, commit, *item)),
                risk: node.and_then(|n| n.risk.clone()),
                dependents: node.map_or(0, |n| n.dependents),
                spot_picks: spot_reads(l, place)
                    .into_iter()
                    .map(|reading| reading.pick)
                    .collect(),
            }
        })
        .collect()
}

/// The lines of `place` as `tree` holds them.
fn code(tree: &crate::map::Tree, place: &Place) -> String {
    let lines = tree.get(&place.path).map_or("", String::as_str);
    lines
        .lines()
        .skip(place.start.saturating_sub(1) as usize)
        .take((place.end + 1).saturating_sub(place.start) as usize)
        .map(|line| format!("{line}\n"))
        .collect()
}

/// The commit that last changed a place, with the goal and the phase of
/// the item whose work it is.
fn last_change(l: &Loaded, commit: &str, item: Option<ItemId>) -> LastChange {
    let item = item.and_then(|id| l.state.items.get(&id));
    LastChange {
        commit: commit.to_owned(),
        item: item.map(|i| i.id),
        goal: item.map(|i| l.text(i.at, "goal").to_owned()),
        phase: item.and_then(|i| i.phase),
    }
}

/// Each spot check, of any phase, that drew the function at `place`,
/// with the items its findings there added and whether it has finished
/// reading: a spot-check review recorded for the pick's phase after the
/// pick (`ris audit --review spot-check`) is what records that. A pick
/// whose places are unreadable (their text removed) is left out.
pub fn spot_reads(l: &Loaded, place: &Place) -> Vec<SpotReading> {
    let same = |p: &Place| p.path == place.path && p.function == place.function;
    l.state
        .spot_picks
        .values()
        .flatten()
        .filter_map(|pick| {
            let at = crate::spot::recorded(l, *pick)
                .ok()?
                .iter()
                .position(same)?
                + 1;
            let Some(Structure::SpotPicked { by, phase, .. }) =
                l.event(*pick).map(|e| &e.structure)
            else {
                return None;
            };
            Some(SpotReading {
                pick: *pick,
                seat: by.clone(),
                finished: l
                    .state
                    .kind_review(*phase, ReviewKind::SpotCheck)
                    .is_some_and(|r| r.at > *pick),
                found: found_at(l, *pick, at),
            })
        })
        .collect()
}

/// The items spot findings added at numbered place `at` of `pick`, with
/// their goals.
fn found_at(l: &Loaded, pick: u64, at: usize) -> Vec<crate::schema::FoundItem> {
    l.log
        .iter()
        .filter_map(|e| match e.structure {
            Structure::SpotFinding {
                pick: p,
                place,
                item,
                ..
            } if p == pick && place == at => Some(crate::schema::FoundItem {
                item,
                goal: l
                    .state
                    .items
                    .get(&item)
                    .map_or("[text removed]", |i| l.text(i.at, "goal"))
                    .to_owned(),
            }),
            _ => None,
        })
        .collect()
}

/// The commit `git blame --porcelain` output names with the latest
/// committer time: the last to change any of the lines blamed. `None`
/// where it names none, or only lines not committed yet, which blame
/// gives as a commit of zeros.
pub fn latest_blamed(blame: &str) -> Option<&str> {
    let lines: Vec<&str> = blame.lines().collect();
    // The time is in the group of the commit's first line blamed, which
    // its header opens.
    lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| {
            let time = line
                .strip_prefix("committer-time ")?
                .trim()
                .parse::<u64>()
                .ok()?;
            let commit = lines[..at].iter().rev().find_map(|l| blame_header(l))?;
            Some((commit, time))
        })
        .filter(|(c, _)| !c.bytes().all(|b| b == b'0'))
        .max_by_key(|(_, time)| *time)
        .map(|(c, _)| c)
}

/// The commit a line of `git blame --porcelain` opens a group with, or
/// `None` for any other line. A line of the file itself follows a tab,
/// and is never a header.
fn blame_header(line: &str) -> Option<&str> {
    (!line.starts_with('\t'))
        .then(|| line.split_whitespace().next())
        .flatten()
        .filter(|w| matches!(w.len(), 40 | 64) && w.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// How many leaps the person drew in `phase`, the places they drew, and
/// the items the person's answers added.
pub fn totals(l: &Loaded, phase: PhaseId) -> LeapTotals {
    let (draws, places, items) = l
        .log
        .iter()
        .fold((0, 0, 0), |(d, p, i), e| match e.structure {
            Structure::LeapDrawn {
                phase: of, count, ..
            } if of == phase => (d + 1, p + count, i),
            Structure::LeapFinding { phase: of, .. } if of == phase => (d, p, i + 1),
            _ => (d, p, i),
        });
    LeapTotals {
        draws,
        places,
        items,
    }
}

#[cfg(test)]
#[path = "tests/leap.rs"]
mod tests;
