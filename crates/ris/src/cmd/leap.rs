//! `ris leap`: the person's own spot check. ris draws places in the
//! code as the spot check draws them, records the draw and shows each
//! place with what ris holds about it, in the window on the work or
//! printed; `ris leap --answer` takes what the person finds wrong at one
//! of them as an item, and `ris leap --nothing-wrong` records that they
//! found nothing wrong there.

use ris::config::{SpotCheckConfig, SpotScope};
use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId};
use ris_core::refusal::Refusal;

/// How `ris leap` gives the leap it drew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// In the window on the work (`ris ui`), on its Leap view.
    Window,
    /// Printed: each place with its orientation and its code.
    Printed,
}

/// How `ris leap` gives a leap: in the window where the person runs it
/// at a terminal, in a ris built with one, and asks for neither the
/// list nor JSON, as `ris map` opens its page
/// (`ris::map::opens_page`); printed otherwise.
pub(crate) fn form(actor: &Actor, json: bool, list: bool, terminal: bool, window: bool) -> Form {
    if window && !list && ris::map::opens_page(actor, json, false, terminal) {
        Form::Window
    } else {
        Form::Printed
    }
}

/// `ris leap`: draw `count` places, or the spot check's count where
/// none is given, from the open phase's tree, record the draw, and give
/// it as `form` says: shown in the window, or printed, each place with
/// its orientation. Its data is the same either way.
pub(crate) fn leap(
    p: &Project,
    actor: &Actor,
    count: Option<usize>,
    form: Form,
) -> Result<Output, CliError> {
    let data = drawn(p, actor, count)?;
    let text = match form {
        Form::Printed => render::leap::drawn(&data),
        Form::Window => {
            render::leap::in_window(&data, &super::ui::show_on(p, actor, ris::ui::View::Leap))
        }
    };
    Ok(Output::of(text, &schema::Leap::Drawn(data)))
}

/// Draw `count` places, or the spot check's count where none is given,
/// from the open phase's tree, and record the draw: the leap, each
/// place with what ris holds about it.
fn drawn(p: &Project, actor: &Actor, count: Option<usize>) -> Result<schema::LeapDrawn, CliError> {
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
    Ok(ris::leap::of_survey(
        p,
        &l,
        &survey,
        phase,
        events[0].seq,
        &drawn,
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
    let (phase, places) = places_of(p, actor, draw)?;
    let entry = ris::spot::finding_at(&places, place, about, DRAWN)?;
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

/// `ris leap --nothing-wrong`: that nothing is wrong at numbered
/// `place` of the leap `draw`, recorded for the place with no item
/// added; then what spot checks found at the same place.
pub(crate) fn nothing_wrong(
    p: &Project,
    actor: &Actor,
    draw: u64,
    place: usize,
) -> Result<Output, CliError> {
    let (phase, places) = places_of(p, actor, draw)?;
    let entry = ris::spot::place_at(&places, place, DRAWN)?;
    let (l, _) = p.run(&Command::LeapNothingWrong {
        by: actor.clone(),
        phase,
        draw,
        place,
    })?;
    let data = schema::LeapNothingWrong {
        draw,
        place,
        spot: ris::leap::spot_reads(&l, entry),
    };
    Ok(Output::of(
        render::leap::nothing_wrong(&data),
        &schema::Leap::NothingWrong(data),
    ))
}

/// What a leap is called where a place of one is asked for.
const DRAWN: &str = "the leap";

/// The open phase and the places of its leap `draw`, for the person's
/// answer at one of them. Refused to a seat, and where `draw` is not a
/// leap of the open phase.
fn places_of(
    p: &Project,
    actor: &Actor,
    draw: u64,
) -> Result<(ris_core::ids::PhaseId, Vec<ris::spot::Place>), CliError> {
    the_persons(actor)?;
    let l = p.load()?;
    let phase = l.state.require_open_phase()?.id;
    if !l.state.leaps.get(&phase).is_some_and(|v| v.contains(&draw)) {
        return Err(CliError::Refused(Refusal::NotALeap(draw)));
    }
    Ok((phase, ris::spot::recorded(&l, draw)?))
}

#[cfg(test)]
#[path = "tests/leap.rs"]
mod tests;
