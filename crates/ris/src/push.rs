//! When a closed phase's work reached the remote, read from git's own
//! record and never from the network: the reflog of the main line's
//! remote-tracking branch has an entry for each move of it, with its time
//! and what moved it, `update by push` for a push from this checkout and
//! a fetch's or a pull's message for one that brought work pushed from
//! elsewhere. `[push] record = "reflog"` turns it on.

use std::path::Path;

use ris_core::command::Command;
use ris_core::event::Structure;
use ris_core::ids::PhaseId;
use ris_core::primitives::{PhaseState, PushSource};

use crate::config::{Config, PushRecord};
use crate::map::{closing_merge, git_line};
use crate::onmain::is_ancestor;
use crate::project::{Appended, CliError, Loaded, Project, now_millis};
use crate::schema::PushRecorded;

/// One move of a remote-tracking branch, as its reflog has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Where the move left the branch.
    pub commit: String,
    /// When, in seconds since the Unix epoch.
    pub at_secs: u64,
    /// Whether a push from this checkout made it.
    pub by_push: bool,
}

/// The reflog's format: the commit, the selector with its time, and the
/// message, apart by tabs, newest first.
pub const REFLOG_FORMAT: &str = "--format=%H%x09%gd%x09%gs";

/// The entries of `git log -g --date=unix` in [`REFLOG_FORMAT`], newest
/// first. A line it cannot read is left out.
pub fn reflog_entries(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let (commit, rest) = line.split_once('\t')?;
            let (selector, message) = rest.split_once('\t').unwrap_or((rest, ""));
            let commit = commit.to_owned();
            let at_secs = selector
                .rsplit_once("@{")?
                .1
                .strip_suffix('}')?
                .parse()
                .ok()?;
            Some(Entry {
                commit,
                at_secs,
                by_push: message.starts_with("update by push"),
            })
        })
        .collect()
}

/// When the branch came to hold a commit it holds now, from its reflog
/// `entries`, newest first, where `holds` says whether a commit the
/// branch was left at holds it: the oldest entry of the newest run that
/// holds it, in milliseconds, and whether a push or a fetch made it.
/// None where every entry holds it, so the entry that brought it is no
/// longer in the reflog, or there is none.
pub fn arrival(entries: &[Entry], holds: impl Fn(&str) -> bool) -> Option<(u64, PushSource)> {
    let first_without = entries.iter().position(|e| !holds(&e.commit))?;
    let brought = entries.get(first_without.checked_sub(1)?)?;
    let source = if brought.by_push {
        PushSource::Pushed
    } else {
        PushSource::Fetched
    };
    Some((brought.at_secs * 1000, source))
}

/// The ref `[push]` reads: `refs/remotes/<remote>/<branch>` where it names
/// them, or else the main line's upstream as git's configuration gives
/// it; None where the main line has no upstream.
pub fn tracking_ref(dir: &Path, config: &Config) -> Option<String> {
    match (&config.push.remote, &config.push.branch) {
        (Some(remote), Some(branch)) => Some(format!("refs/remotes/{remote}/{branch}")),
        _ => git_line(
            dir,
            &[
                "rev-parse",
                "--symbolic-full-name",
                &format!("{}@{{upstream}}", config.main_line),
            ],
        )
        .ok()
        .filter(|name| !name.is_empty()),
    }
}

/// The closing commit of a closed `phase`: the last of its work on the
/// main line where a merge made elsewhere put it, or else the closing
/// merge made here.
fn closing_commit(dir: &Path, config: &Config, l: &Loaded, phase: PhaseId) -> Option<String> {
    match l.state.on_main.get(&phase) {
        Some(on) => Some(on.last.0.clone()),
        None => closing_merge(dir, &config.main_line, phase),
    }
}

/// When `phase` closed, in milliseconds since the Unix epoch.
pub fn closed_at(l: &Loaded, phase: PhaseId) -> Option<u64> {
    l.log.iter().find_map(|e| match &e.structure {
        Structure::PhaseClosed { phase: p, .. } if *p == phase => Some(e.at),
        _ => None,
    })
}

/// A push as recorded: `branch` is the remote-tracking branch it was
/// read from, None for one recorded by hand.
pub fn recorded(
    l: &Loaded,
    phase: PhaseId,
    branch: Option<String>,
    pushed_at: u64,
    source: PushSource,
) -> PushRecorded {
    PushRecorded {
        phase,
        branch,
        pushed_at_ms: pushed_at,
        source,
        after_close_ms: closed_at(l, phase).and_then(|closed| pushed_at.checked_sub(closed)),
    }
}

/// What a look found: the pushes it recorded, or why it could not look.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub recorded: Vec<PushRecorded>,
    pub not_read: Option<String>,
}

/// With `[push]` on, record the push of each closed phase that has none
/// recorded and whose closing commit is on the remote-tracking branch,
/// once, at the time the branch's reflog shows it arrived. Nothing is
/// recorded for a phase whose closing commit is not there yet, or not
/// found, or whose arrival the reflog no longer shows: a time ris made
/// up for it would be wrong, and could not be put right after. Such a
/// phase is recorded by hand with `ris phase pushed`, or not at all.
///
/// The look is where its command's writes begin, so it starts from a
/// process that has appended nothing, and gives back what the process
/// has appended once each push is recorded.
pub fn look(p: &Project) -> Result<(Look, Appended), CliError> {
    if p.config.push.record == PushRecord::Off {
        return Ok((Look::default(), Appended::none()));
    }
    let dir = p.work.clone();
    let Some(branch) = tracking_ref(&dir, &p.config) else {
        let look = Look {
            recorded: Vec::new(),
            not_read: Some(format!(
                "{} has no upstream, and [push] names no remote and branch",
                p.config.main_line
            )),
        };
        return Ok((look, Appended::none()));
    };
    let l = p.load()?;
    let waiting: Vec<(PhaseId, String)> = l
        .state
        .phases
        .values()
        .filter(|ph| matches!(ph.state, PhaseState::Closed { .. }))
        .filter(|ph| !l.state.pushed.contains_key(&ph.id))
        .filter_map(|ph| Some((ph.id, closing_commit(&dir, &p.config, &l, ph.id)?)))
        .filter(|(_, commit)| is_ancestor(&dir, commit, &branch))
        .collect();
    let reflog = git_line(&dir, &["log", "-g", "--date=unix", REFLOG_FORMAT, &branch])
        .map(|text| reflog_entries(&text))
        .unwrap_or_default();
    let arrived: Vec<(PhaseId, u64, PushSource)> = waiting
        .into_iter()
        .filter_map(|(phase, commit)| {
            arrival(&reflog, |at| at == commit || is_ancestor(&dir, &commit, at))
                .map(|(pushed_at, source)| (phase, pushed_at, source))
        })
        .collect();
    let (recorded, appended) = arrived.into_iter().try_fold(
        (Vec::new(), Appended::none()),
        |(pushes, appended), (phase, pushed_at, source)| {
            let (_, _, appended) = p.run(
                &appended,
                &Command::PhasePushed {
                    phase,
                    pushed_at,
                    source,
                },
            )?;
            let push = recorded(&l, phase, Some(branch.clone()), pushed_at, source);
            Ok::<_, CliError>((pushes.into_iter().chain([push]).collect(), appended))
        },
    )?;
    let look = Look {
        recorded,
        not_read: None,
    };
    Ok((look, appended))
}

/// The time a push recorded by hand is given, `at` as [`parse_time`]
/// reads it, or now.
pub fn hand_time(at: Option<&str>) -> Result<u64, String> {
    at.map_or_else(|| Ok(now_millis()), parse_time)
}

/// A time as RFC 3339 gives it, with its offset (`2026-12-17T10:00:00Z`,
/// `2026-12-17T11:00:00+01:00`), in milliseconds since the Unix epoch.
pub fn parse_time(text: &str) -> Result<u64, String> {
    let wrong = || format!("{text} is not a time such as 2026-12-17T10:00:00Z");
    let dt: toml::value::Datetime = text.parse().map_err(|_| wrong())?;
    let (Some(date), Some(time), Some(offset)) = (dt.date, dt.time, dt.offset) else {
        return Err(wrong());
    };
    let offset_minutes: i64 = match offset {
        toml::value::Offset::Z => 0,
        toml::value::Offset::Custom { minutes } => i64::from(minutes),
    };
    let days = days_from_civil(
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
    );
    let seconds = days * 86_400
        + i64::from(time.hour) * 3600
        + i64::from(time.minute) * 60
        + i64::from(time.second)
        - offset_minutes * 60;
    let millis = seconds * 1000 + i64::from(time.nanosecond / 1_000_000);
    u64::try_from(millis).map_err(|_| format!("{text} is before 1970"))
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar,
/// by Howard Hinnant's `days_from_civil`.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
#[path = "tests/push.rs"]
mod tests;
