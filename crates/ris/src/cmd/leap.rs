//! `ris leap`: the person's own spot check. ris draws places in the
//! code as the spot check draws them, records the draw and prints each
//! place with what ris holds about it; `ris leap --answer` takes what the
//! person finds wrong at one of them as an item.

use ris::config::{SpotCheckConfig, SpotScope};
use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris::spot::{Place, Survey};
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId};
use ris_core::refusal::Refusal;

use super::git::git;

/// `ris leap`: draw `count` places, or the spot check's count where
/// none is given, from the open phase's tree, record the draw and
/// print each place with its orientation.
pub(crate) fn draw(p: &Project, actor: &Actor, count: Option<usize>) -> Result<Output, CliError> {
    the_persons(actor)?;
    let l = p.load()?;
    let phase = l.state.require_open_phase()?.id;
    let config = drawing(&p.config.spot_check, count)?;
    let survey = ris::spot::survey(p, &l, phase)?;
    let drawn = ris::spot::choose(
        &survey.tree,
        &survey.changed(),
        &Default::default(),
        &config,
        ris::spot::seed()?,
    );
    let changes: Vec<_> = drawn
        .iter()
        .map(|place| last_change(p, &l, &survey, place))
        .collect();
    for place in &drawn {
        p.text("path", &place.path)?;
        p.text("function", &place.function)?;
    }
    let (l, events) = p.run(&Command::LeapDraw {
        by: actor.clone(),
        phase,
        tip: ris_core::ids::CommitHash(survey.tip.clone()),
        places: p.text(
            "places",
            &serde_json::to_string(&drawn).expect("place list serializes"),
        )?,
        count: drawn.len(),
    })?;
    let data = schema::LeapDrawn {
        phase,
        draw: events[0].seq,
        commit: survey.tip.clone(),
        places: ris::leap::places(&l, &survey, &drawn, &changes),
    };
    Ok(Output::of(
        render::leap::drawn(&data),
        &schema::Leap::Drawn(data),
    ))
}

/// Refuse a leap to a seat before anything is read for it; the core
/// refuses it again as it records.
fn the_persons(actor: &Actor) -> Result<(), CliError> {
    match actor {
        Actor::Person => Ok(()),
        Actor::Agent(_) => Err(CliError::Refused(Refusal::LeapIsForThePerson)),
    }
}

/// The spot check's configuration with the count a leap draws: `count`
/// where given, the configured count otherwise. Refused where the spot
/// check is off, since a leap draws only as it does, and for a count of
/// none.
fn drawing(config: &SpotCheckConfig, count: Option<usize>) -> Result<SpotCheckConfig, CliError> {
    if config.scope == SpotScope::Off {
        return Err(CliError::Other(
            "a leap draws as the spot check does, and the spot check is off in configuration\n  \
             next: set [spot_check] scope in .osiris/config.toml"
                .into(),
        ));
    }
    match count.unwrap_or(config.count) {
        0 => Err(CliError::Other(
            "a leap draws at least one place\n  next: give --count 1 or more".into(),
        )),
        count => Ok(SpotCheckConfig {
            count,
            ..config.clone()
        }),
    }
}

/// The commit at the survey's tip that last changed one of the lines
/// of `place`, and the merged item whose work it is; `None` where git
/// blames none.
fn last_change(
    p: &Project,
    l: &ris::project::Loaded,
    survey: &Survey,
    place: &Place,
) -> Option<(String, Option<ItemId>)> {
    let lines = format!("{},{}", place.start, place.end);
    let blame = git(
        &p.work,
        &[
            "blame",
            "--porcelain",
            "-L",
            &lines,
            &survey.tip,
            "--",
            &place.path,
        ],
    )
    .ok()?;
    let commit = ris::leap::latest_blamed(&blame)?;
    let named = super::git::named_item(&p.work, commit);
    let item = super::item::item_of_commit(l, commit, named);
    Some((commit.to_owned(), item))
}

/// `ris leap --answer`: what is wrong at numbered `place` of the leap
/// `draw`, added as an item, placed as a spot check's finding is; then
/// what spot checks found at the same place.
pub(crate) fn answer(
    p: &Project,
    actor: &Actor,
    draw: u64,
    place: usize,
    about: Option<ItemId>,
    goal: &str,
) -> Result<Output, CliError> {
    the_persons(actor)?;
    let l = p.load()?;
    let phase = l.state.require_open_phase()?.id;
    if !l.state.leaps.get(&phase).is_some_and(|v| v.contains(&draw)) {
        return Err(CliError::Refused(Refusal::NotALeap(draw)));
    }
    let places = ris::spot::recorded(&l, draw)?;
    let entry = ris::spot::finding_at(&places, place, about, "the leap")?;
    let (l, events) = p.run(&Command::LeapAnswer {
        by: actor.clone(),
        phase,
        draw,
        place,
        about,
        goal: p.text("goal", goal)?,
        checks: p.checks.for_item(None),
    })?;
    let ris_core::event::Structure::ItemAdded { item, .. } = events[0].structure else {
        unreachable!("an answer's first event adds its item")
    };
    let data = schema::LeapAnswered {
        goal: goal.to_owned(),
        draw,
        place,
        item,
        about,
        phase: about.map(|_| phase),
        spot: ris::leap::spot_reads(&l, entry),
    };
    Ok(Output::of(
        render::leap::answered(&data),
        &schema::Leap::Answered(data),
    ))
}

#[cfg(test)]
#[path = "tests/leap.rs"]
mod tests;
