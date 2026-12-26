//! `ris leap`: the person's own spot check. ris draws places in the
//! code as the spot check draws them, records the draw and shows each
//! place with what ris holds about it, in the window on the work or
//! printed; `ris leap --answer` takes what the person finds wrong at one
//! of them as an item.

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
        Form::Window => render::leap::in_window(&data, &in_the_window(p, actor)),
    };
    Ok(Output::of(text, &schema::Leap::Drawn(data)))
}

/// Show the leap just drawn in the window on the work (`ris ui`), on
/// its Leap view: open the window there, unless one is open already,
/// whose Leap view takes the leap in as it follows the log. The line
/// that says which, or why no window opened.
fn in_the_window(p: &Project, actor: &Actor) -> String {
    if ris::ui::held(&ris::ui::lock_file(p)) {
        return "the window on the work is already open: its Leap view shows this leap".to_owned();
    }
    match super::ui::start(p, actor, ris::ui::View::Leap) {
        Ok(()) => "opened the window on the work on its Leap view, which shows this leap; \
                   it stays until you close it"
            .to_owned(),
        Err(why) => format!(
            "the window on the work did not open: {}\n  \
             next: `ris leap --list` draws a leap and prints it",
            why.lines().next().unwrap_or("")
        ),
    }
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
