//! The person's leap: places in the code drawn at random as the spot
//! check draws them (`crate::spot`), each put before the person with
//! what ris holds about it, so that they read code they did not choose
//! and say what is wrong there. A leap is put together here from the
//! log, a survey of the tree it was drawn at and what git blames for
//! each place, for the command that draws one (`ris leap`) and for the
//! window that shows the latest (`crate::leap_view`) alike; the draw
//! and the log's writes are the command's.

use std::collections::{BTreeMap, BTreeSet};

use crate::colour::{LineColours, Syntaxes};
use crate::project::{CliError, Loaded, Project};
use crate::schema::{FoundItem, LastChange, LeapDrawn, LeapPlace, LeapTotals, SpotReading};
use crate::spot::{Place, Survey};
use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::ReviewKind;
use ris_core::refusal::Refusal;

/// The leap the window shows: the latest drawn in the open phase, with
/// that phase. `None` with no phase open, or no leap drawn in it.
pub fn latest(l: &Loaded) -> Option<(PhaseId, u64)> {
    let phase = l.state.open_phase()?.id;
    Some((phase, *l.state.leaps.get(&phase)?.last()?))
}

/// The leap `draw` of `phase`, read back: the places the log recorded
/// for it, as the tree held them at the commit it was drawn at, each
/// with what ris holds about it now; and the survey they were read
/// from.
pub fn read(
    p: &Project,
    l: &Loaded,
    phase: PhaseId,
    draw: u64,
) -> Result<(LeapDrawn, Survey), CliError> {
    let Some(Structure::LeapDrawn { tip, .. }) = l.event(draw).map(|e| &e.structure) else {
        return Err(CliError::Refused(Refusal::NotALeap(draw)));
    };
    let range = crate::map::range_at(p, l, phase, &tip.0)?;
    let survey = crate::spot::survey_of(p, l, range)?;
    let drawn = crate::spot::recorded(l, draw)?;
    Ok((of_survey(p, l, &survey, phase, draw, &drawn), survey))
}

/// The leap `draw` of `phase`, whose places `drawn` were drawn from
/// `survey`: each with what ris holds about it, and what git blames
/// for it at the survey's commit.
pub fn of_survey(
    p: &Project,
    l: &Loaded,
    survey: &Survey,
    phase: PhaseId,
    draw: u64,
    drawn: &[Place],
) -> LeapDrawn {
    let changes: Vec<_> = drawn
        .iter()
        .map(|place| blamed(p, l, &survey.tip, place))
        .collect();
    LeapDrawn {
        phase,
        draw,
        commit: survey.tip.clone(),
        places: places(l, survey, drawn, &changes),
    }
}

/// The commit at `tip` that last changed one of the lines of `place`,
/// and the merged item whose work it is; `None` where git blames none.
fn blamed(p: &Project, l: &Loaded, tip: &str, place: &Place) -> Option<(String, Option<ItemId>)> {
    let lines = format!("{},{}", place.start, place.end);
    let blame = crate::git::git(
        &p.work,
        &["blame", "--porcelain", "-L", &lines, tip, "--", &place.path],
    )
    .ok()?;
    let commit = latest_blamed(&blame)?;
    let named = crate::checks::commit_message(&p.work, commit)
        .ok()
        .and_then(|message| crate::checks::named_item(&message));
    let item = crate::checks::item_of_commit(l, commit, named);
    Some((commit.to_owned(), item))
}

/// The colours of the code of `places`, by path, as the map's document
/// carries a file's: the lines of each place, in the file as `survey`
/// read it. A file with nothing coloured is left out.
pub fn colours(
    survey: &Survey,
    places: &[LeapPlace],
    syntaxes: &Syntaxes,
) -> BTreeMap<String, LineColours> {
    places
        .iter()
        .map(|p| (p.at.path.as_str(), p.at.start..=p.at.end))
        .into_group_map()
        .into_iter()
        .filter_map(|(path, lines)| {
            let wanted: BTreeSet<u64> = lines.into_iter().flatten().collect();
            let new = syntaxes.kept(path, survey.tree.get(path), &wanted);
            let old = BTreeMap::new();
            (!new.is_empty()).then(|| (path.to_owned(), LineColours { old, new }))
        })
        .collect()
}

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
fn found_at(l: &Loaded, pick: u64, at: usize) -> Vec<FoundItem> {
    l.log
        .iter()
        .filter_map(|e| match e.structure {
            Structure::SpotFinding {
                pick: p,
                place,
                item,
                ..
            } if p == pick && place == at => Some(found(l, item)),
            _ => None,
        })
        .collect()
}

/// The item `item` that a finding at a place added, with its goal.
fn found(l: &Loaded, item: ItemId) -> FoundItem {
    FoundItem {
        item,
        goal: l
            .state
            .items
            .get(&item)
            .map_or("[text removed]", |i| l.text(i.at, "goal"))
            .to_owned(),
    }
}

/// One answer of the person's at a place of a leap.
#[derive(Clone, Debug)]
pub enum Said {
    /// Nothing is wrong there.
    NothingWrong,
    /// What is wrong there, as the item the answer added.
    Wrong(FoundItem),
}

/// What the person has answered at one place of a leap, in the order
/// answered, and what each spot check that drew the place found there.
/// The spot checks' readings are given only once the person has
/// answered, so that theirs is their own: `spot` is empty until then.
#[derive(Clone, Debug)]
pub struct Answered {
    pub said: Vec<Said>,
    pub spot: Vec<SpotReading>,
}

/// What the person has answered at each place of `leap`, in the places'
/// order.
pub fn answered(l: &Loaded, leap: &LeapDrawn) -> Vec<Answered> {
    let said = answers(l)
        .filter(|(of, _, _, _)| *of == leap.draw)
        .map(|(_, _, place, said)| (place, said))
        .into_group_map();
    leap.places
        .iter()
        .map(|place| {
            let said = said.get(&place.place).cloned().unwrap_or_default();
            let spot = if said.is_empty() {
                Vec::new()
            } else {
                spot_reads(l, &place.at)
            };
            Answered { said, spot }
        })
        .collect()
}

/// Each answer of the person's at a place of a leap, in the order the
/// log holds them: the leap's number, its phase, the place's number and
/// what was said.
fn answers(l: &Loaded) -> impl Iterator<Item = (u64, PhaseId, usize, Said)> + '_ {
    l.log.iter().filter_map(|e| match e.structure {
        Structure::LeapFinding {
            phase,
            draw,
            place,
            item,
            ..
        } => Some((draw, phase, place, Said::Wrong(found(l, item)))),
        Structure::LeapNothingWrong { phase, draw, place } => {
            Some((draw, phase, place, Said::NothingWrong))
        }
        _ => None,
    })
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

/// How many leaps the person drew in `phase`, the places they drew, the
/// places of those they answered and the items their answers added.
pub fn totals(l: &Loaded, phase: PhaseId) -> LeapTotals {
    let (draws, places) = l.log.iter().fold((0, 0), |(d, p), e| match e.structure {
        Structure::LeapDrawn {
            phase: of, count, ..
        } if of == phase => (d + 1, p + count),
        _ => (d, p),
    });
    let said: Vec<_> = answers(l).filter(|(_, of, _, _)| *of == phase).collect();
    LeapTotals {
        draws,
        places,
        items: said
            .iter()
            .filter(|(_, _, _, said)| matches!(said, Said::Wrong(_)))
            .count(),
        answered: said
            .iter()
            .map(|(draw, _, place, _)| (draw, place))
            .unique()
            .count(),
    }
}

#[cfg(test)]
#[path = "tests/leap.rs"]
mod tests;
