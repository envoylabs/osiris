//! `ris audit`: the review queue, a review recorded, and an auditor's
//! judgement of how closely a changed file should be read.

use ris::project::{Appended, CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::{ReviewKind, RiskLevel};

use super::agent_only;

pub(crate) fn pick(p: &Project, actor: &Actor) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    let l = p.load()?;
    let phase = l
        .state
        .open_phase()
        .ok_or(ris_core::refusal::Refusal::NoOpenPhase)?
        .id;
    if p.config.spot_check.scope == ris::config::SpotScope::Off {
        return Ok(Output::of(
            "spot check is off in configuration",
            &schema::Audit::Pick(schema::SpotPick {
                phase,
                pick: None,
                commit: None,
                places: Vec::new(),
                off: true,
            }),
        ));
    }
    let (commit, places) = ris::spot::draw(p, &l, phase)?;
    for place in &places {
        p.text("path", &place.path)?;
        p.text("function", &place.function)?;
    }
    let (_, events, _) = p.run(
        &Appended::none(),
        &Command::SpotPick {
            by,
            phase,
            previous: l
                .state
                .spot_picks
                .get(&phase)
                .and_then(|v| v.last().copied()),
            tip: ris_core::ids::CommitHash(commit.clone()),
            places: p.text(
                "places",
                &serde_json::to_string(&places).expect("place list serializes"),
            )?,
            count: places.len(),
        },
    )?;
    let pick = events[0].seq;
    let data = schema::SpotPick {
        phase,
        pick: Some(pick),
        commit: Some(commit),
        places,
        off: false,
    };
    Ok(Output::of(
        render::spot_pick(&data),
        &schema::Audit::Pick(data),
    ))
}

pub(crate) fn finding(
    p: &Project,
    actor: &Actor,
    pick: u64,
    place: usize,
    about: Option<ItemId>,
    goal: &str,
) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    let l = p.load()?;
    let phase = l
        .state
        .open_phase()
        .ok_or(ris_core::refusal::Refusal::NoOpenPhase)?
        .id;
    let places = ris::spot::recorded(&l, pick)?;
    let entry = place
        .checked_sub(1)
        .and_then(|i| places.get(i))
        .ok_or_else(|| CliError::Other("choose a numbered place in the pick".into()))?;
    if entry.changed && about.is_none() {
        return Err(CliError::Other(
            "a finding in the change set needs --about I-n naming the phase item it bears on"
                .into(),
        ));
    }
    let (_, events, _) = p.run(
        &Appended::none(),
        &Command::SpotFinding {
            by,
            phase,
            pick,
            place,
            about,
            goal: p.text("goal", goal)?,
            checks: p.checks.for_item(None),
        },
    )?;
    let ris_core::event::Structure::ItemAdded { item, .. } = events[0].structure else {
        unreachable!()
    };
    let destination = about.map_or_else(|| "backlog".into(), |id| format!("{phase}, about {id}"));
    Ok(Output::of(
        format!("added {item} to {destination}"),
        &schema::Audit::Finding(schema::SpotFinding {
            goal: goal.to_owned(),
            pick,
            place,
            item,
            about,
            phase: about.map(|_| phase),
        }),
    ))
}

/// `ris audit`: the review queue, the open phase's items or with `all`
/// every phase's, written with `styling`.
pub(crate) fn queue(
    p: &Project,
    actor: &Actor,
    all: bool,
    styling: ris::style::Styling,
) -> Result<Output, CliError> {
    let l = p.load()?;
    let scope = render::Scope::of(&l, all);
    let due = l.spot_check_due.filter(|_| {
        !all
            && matches!(actor, Actor::Agent(name) if p.config.agents.get(&name.0).is_some_and(|a| a.role == ris::config::Role::Auditor))
    });
    Ok(render::audit_queue(&l, actor, scope, due, styling))
}

/// `ris audit <item>`: record that the seat reviewed it.
pub(crate) fn record(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    p.run(
        &Appended::none(),
        &Command::Audit {
            item,
            by: by.clone(),
        },
    )?;
    Ok(Output::of(
        format!("{item} reviewed by {by}"),
        &schema::Audit::Recorded(schema::Audited { item, by }),
    ))
}

/// `ris audit --review <kind>`: record that the seat did the review of
/// that kind over the open phase's whole change set, at the tip of its
/// work now, with the items it `raised` for what it found.
pub(crate) fn review(
    p: &Project,
    actor: &Actor,
    kind: ReviewKind,
    raised: &[ItemId],
) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    let l = p.load()?;
    let tip = ris::review::tip(p, &l);
    let raised = if kind == ReviewKind::SpotCheck {
        if !raised.is_empty() {
            return Err(CliError::Other(
                "spot-check findings are recorded with the pick; omit --raised".into(),
            ));
        }
        let phase = l
            .state
            .open_phase()
            .ok_or(ris_core::Refusal::NoOpenPhase)?
            .id;
        l.log
            .iter()
            .filter_map(|event| match event.structure {
                ris_core::event::Structure::SpotFinding { phase: p, item, .. } if p == phase => {
                    Some(item)
                }
                _ => None,
            })
            .collect()
    } else {
        raised.to_vec()
    };
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::RecordReview {
            by: by.clone(),
            kind,
            tip: tip.clone(),
            raised: raised.clone(),
        },
    )?;
    let phase = l
        .state
        .open_phase()
        .ok_or(ris_core::refusal::Refusal::NoOpenPhase)?
        .id;
    let left = ris::reviews::due_lines(&l.state.reviews_missing(phase));
    let next = if left.is_empty() {
        "each of the three reviews is recorded".to_owned()
    } else {
        format!("still to do:\n  {}", left.join("\n  "))
    };
    Ok(Output::of(
        format!(
            "{} of {phase} recorded by {by}\n{next}",
            ris::reviews::said(kind)
        ),
        &schema::Audit::Review(schema::ReviewRecorded {
            phase,
            kind,
            seat: by.0,
            tip: tip.map(|c| c.0),
            raised,
        }),
    ))
}

/// A judgement is of a change, so its file must be one the open phase
/// `open` changed and its `map` shows; the refusal says so without
/// repeating the path that was typed.
fn changed_on_map(map: &schema::Map, open: PhaseId, path: &str) -> Result<(), CliError> {
    if map
        .nodes
        .iter()
        .any(|n| n.path == *path && n.status != "unchanged")
    {
        return Ok(());
    }
    Err(CliError::Other(format!(
        "{open} has no changed file on the map at that path\n  \
         next: `ris map` lists the changed files; give the path as it is written there"
    )))
}

/// `ris audit --file <path> --risk <level> --reason <why>`: record the
/// seat's judgement of a file the open phase changed, for the map.
pub(crate) fn risk(
    p: &Project,
    actor: &Actor,
    path: &str,
    level: Option<RiskLevel>,
    why: Option<&str>,
) -> Result<Output, CliError> {
    let (Some(level), Some(why)) = (level, why) else {
        return Err(CliError::Other(
            "a risk judgement needs a level and a reason\n  \
             next: `ris audit --file <path> --risk <low|medium|high> --reason \"<one line>\"`"
                .into(),
        ));
    };
    let by = agent_only(actor)?;
    let l = p.load()?;
    let open = l
        .state
        .open_phase()
        .ok_or(ris_core::refusal::Refusal::NoOpenPhase)?
        .id;
    let range = ris::map::range(p, &l, Some(open))?;
    changed_on_map(&ris::map::survey(p, &l, &range)?, open, path)?;
    p.run(
        &Appended::none(),
        &Command::JudgeRisk {
            by: by.clone(),
            level,
            path: p.text("path", path)?,
            why: p.text("why", why)?,
        },
    )?;
    let word = ris::map::level_word(level);
    Ok(Output::of(
        format!("{path} judged {word} by {by}; `ris map` shows it to the person"),
        &schema::Audit::Risk(schema::RiskRecorded {
            phase: open,
            path: path.to_owned(),
            level,
            seat: by.0,
        }),
    ))
}

#[cfg(test)]
#[path = "tests/audit.rs"]
mod tests;
