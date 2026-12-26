//! `ris ui`: one window on the work, left open. The window shows one
//! page with six views, the progress of the work, the map of the open
//! phase, the person's latest leap in it, the items outside it, the
//! decisions and what the work
//! cost and how it went (`ris::render::work_page`); each view asks the
//! window for its own document on a timer (`ris::follow`), and the
//! window answers with the latest, which a follower keeps current
//! (`ris::progress`, `ris::map_live`, and `ris::log_follower` for
//! `ris::leap_view`, `ris::backlog`, `ris::decisions` and
//! `ris::metrics_view`). A view
//! may also ask the window to do one of a fixed set of acts
//! (`ris::act`), which the window's process does as the actor who
//! opened it ([`act`]).
//!
//! The command starts the window as a process of its own, `ris` run
//! again to hold it (`ris::ui`), waits until it is shown and gives the
//! prompt back. There is one window for a project.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::render::window::Shown;
use ris::ui::View;
use ris_core::ids::Actor;

/// `ris ui`: the person's. Start the window on `view` and leave it
/// open, or say why not: a seat never opens one, a project has one, and
/// a ris built without a window has none. It has no `--json` data.
pub(crate) fn ui(p: &Project, actor: &Actor, view: View) -> Result<Output, CliError> {
    start(p, actor, view).map_err(CliError::Other)?;
    Ok(Output::of(
        format!(
            "the window on the work is open on its {} view; it follows the work until you close it",
            view.title()
        ),
        &serde_json::Value::Null,
    ))
}

/// Start the window's process on `view` and wait until the window is
/// shown, or say why there is none.
pub(crate) fn start(p: &Project, actor: &Actor, view: View) -> Result<(), String> {
    let open = ris::ui::held(&ris::ui::lock_file(p));
    ris::ui::may_start(actor, open, cfg!(feature = "window"))?;
    let exe = std::env::current_exe()
        .map_err(|e| format!("this ris cannot name itself to run again: {e}"))?;
    ris::ui::holder(&exe, view)
        .start(None)
        .map_err(|why| format!("the window did not open: {why}"))
}

/// Show a command's result on `view` of the window on the work: open the
/// window there, unless one is open already, whose view takes the result
/// in as it follows the log. Which of the two it was, or why no window
/// opened; `ris::render::window::line` says it in the view's words.
pub(crate) fn show_on(p: &Project, actor: &Actor, view: View) -> Shown {
    if ris::ui::held(&ris::ui::lock_file(p)) {
        return Shown::AlreadyOpen;
    }
    match start(p, actor, view) {
        Ok(()) => Shown::Opened,
        Err(why) => Shown::NotOpened(why),
    }
}

/// `ris ui --hold`: be the process that holds the window, on `view`,
/// until it is closed. What `ris ui` runs, and never a seat. Its first
/// line of output is what `ris ui` waits for: `ris::map::SHOWN`, or why
/// there is no window.
pub(crate) fn hold(p: &Project, actor: &Actor, view: View) -> Result<Output, CliError> {
    ris::ui::may_start(actor, false, cfg!(feature = "window")).map_err(CliError::Other)?;
    // Why there is no window, where what started this reads it.
    hold_window(p, actor, view).inspect_err(|why| say(why.to_string().lines().next().unwrap_or("")))
}

/// Do what a page of the window asked in `asked`, in the project at
/// `root`, as `actor`: the actor of the command that opened the window,
/// read once then and never taken from a page. The answer is what the
/// command that does the same says, or its refusal, as JSON
/// (`ris::act::answer`). Each act is done by its command's own function,
/// on the project opened for it, so the window does nothing the command
/// line cannot and refuses what the command refuses, the actor included.
/// Only a window calls it, so a ris built without one has it for its
/// tests alone.
#[cfg(any(feature = "window", test))]
pub(crate) fn act(root: &std::path::Path, actor: &Actor, asked: &str) -> String {
    ris::act::answer(
        done(root, actor, asked)
            .map(|said| said.text)
            .map_err(|refusal| refusal.to_string()),
    )
}

/// What the command that `asked` asks for gives, run as `actor` in the
/// project at `root`.
#[cfg(any(feature = "window", test))]
fn done(root: &std::path::Path, actor: &Actor, asked: &str) -> Result<Output, CliError> {
    let asked = ris::act::asked(asked).map_err(CliError::Other)?;
    let p = Project::open(root)?;
    match asked {
        ris::act::Asked::Decide {
            decision,
            option,
            reason,
        } => super::decision::decide(&p, actor, decision, Some(option), None, &reason),
        ris::act::Asked::DecideOther {
            decision,
            other,
            reason,
        } => super::decision::decide(&p, actor, decision, None, Some(&other), &reason),
        ris::act::Asked::LeapAnswer {
            draw,
            place,
            about,
            wrong,
        } => super::leap::answer(&p, actor, draw, place, about, &wrong),
        ris::act::Asked::LeapNothingWrong { draw, place } => {
            super::leap::nothing_wrong(&p, actor, draw, place)
        }
    }
}

/// A nonce for one showing of the window's page: 128 bits from the
/// operating system's random source, which nothing that writes the
/// page's text can know, as letters and digits.
#[cfg(feature = "window")]
fn nonce() -> Result<String, CliError> {
    ris::random::hex128().map_err(|e| {
        CliError::Other(format!(
            "the operating system gave no random number for the page's nonce: {e}"
        ))
    })
}

/// A line of output. A reader that has gone is not this command's
/// failure: what started the command reads the first line and leaves.
pub(super) fn say(line: &str) {
    use std::io::Write;
    // Mutable by interface: `std::io::Write` writes and flushes through
    // `&mut self`.
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Take the project's one window, open it on the work as it stands with
/// a follower keeping each view's document current on a thread of its
/// own, and stay until the window is closed. What a page asks the
/// window to do is done as `actor` ([`act`]).
#[cfg(feature = "window")]
fn hold_window(p: &Project, actor: &Actor, view: View) -> Result<Output, CliError> {
    // Held until this process ends, however it ends.
    let Some(_lock) = ris::ui::take(&ris::ui::lock_file(p))? else {
        return Err(CliError::Other(ris::ui::ALREADY_OPEN.to_owned()));
    };
    let (follower, first) =
        ris::progress::Follower::new(Project::open(&p.root)?).looked(ris::progress::Moment::now());
    let Some(first) = first? else {
        unreachable!("the first look builds the document");
    };
    let latest = follower.latest();
    std::thread::spawn(move || ris::progress::follow(follower, ris::progress::EVERY, || false));
    // The map of the open phase, followed the same way on a thread of
    // its own. A first build that fails is not this command's failure:
    // the map's view says why, and the progress is shown all the same.
    let (map, _) =
        ris::map_live::Follower::new(Project::open(&p.root)?).looked(ris::progress::Moment::now());
    let latest_map = map.latest();
    let Some(first_map) = latest_map.document() else {
        unreachable!("the first look leaves a document, built or not");
    };
    std::thread::spawn(move || ris::progress::follow(map, ris::progress::EVERY, || false));
    // The items outside the open phase, the decisions and the
    // measurements, each built from the log alone and followed the same
    // way.
    let (first_backlog, latest_backlog) =
        follow_log(ris::backlog::follower(Project::open(&p.root)?));
    let (first_decisions, latest_decisions) =
        follow_log(ris::decisions::follower(Project::open(&p.root)?));
    let (first_metrics, latest_metrics) =
        follow_log(ris::metrics_view::follower(Project::open(&p.root)?));
    // The person's latest leap, which the log says when to read back
    // from the repository.
    let (first_leap, latest_leap) = follow_log(ris::leap_view::follower(Project::open(&p.root)?));
    // The records an id on any view opens, as `ris show` gives them to
    // the actor the window is opened as: the page follows when they were
    // read, and looks each up by its id.
    let (first_records, latest_records) = follow_log(ris::records::follower(
        Project::open(&p.root)?,
        actor.clone(),
    ));
    let nonce = nonce()?;
    let page = ris::render::work_page(
        &ris::render::Firsts {
            progress: &first,
            map: &first_map,
            leap: &first_leap,
            backlog: &first_backlog,
            decisions: &first_decisions,
            metrics: &first_metrics,
            records: first_records.document(),
        },
        view,
        &ris::render::Showing {
            nonce: &nonce,
            acts_as: actor,
        },
    );
    let (root, actor) = (p.root.clone(), actor.clone());
    let held_records = latest_records.clone();
    let served = ris_window::Served {
        page,
        nonce,
        live: vec![
            ris_window::Live::new(&format!("/{}", ris::progress::ASKS), move || latest.get()),
            ris_window::Live::new(&format!("/{}", ris::map_live::ASKS), move || {
                latest_map.get()
            }),
            ris_window::Live::new(&format!("/{}", ris::leap_view::ASKS), move || {
                latest_leap.get()
            }),
            ris_window::Live::new(&format!("/{}", ris::backlog::ASKS), move || {
                latest_backlog.get()
            }),
            ris_window::Live::new(&format!("/{}", ris::decisions::ASKS), move || {
                latest_decisions.get()
            }),
            ris_window::Live::new(&format!("/{}", ris::metrics_view::ASKS), move || {
                latest_metrics.get()
            }),
            ris_window::Live::new(&format!("/{}", ris::records::ASKS), move || {
                latest_records.get()
            }),
        ],
        lookups: vec![ris_window::Lookup::new(
            &format!("/{}", ris::records::ONE),
            move |id| ris::records::lookup(&held_records, id),
        )],
        acts: vec![ris_window::Act::new(
            &format!("/{}", ris::act::ASKS),
            move |asked| act(&root, &actor, asked),
        )],
    };
    let Err(why) = ris_window::show_live("ris", served, || say(ris::map::SHOWN));
    Err(CliError::Other(why))
}

/// Look once with `follower`, then leave it following the log on a
/// thread of its own. The document that look left, built or carrying
/// why not, and what the window hands the page from then on. A first
/// look that fails is not this command's failure: the view says why.
#[cfg(feature = "window")]
fn follow_log<D, B>(follower: ris::log_follower::Follower<D, B>) -> (D, ris::progress::Latest<D>)
where
    D: ris::progress::Followed + Clone + Send + 'static,
    B: ris::log_follower::Build<D> + Send + 'static,
{
    let (follower, _) = follower.looked(ris::progress::Moment::now());
    let latest = follower.latest();
    let Some(first) = latest.document() else {
        unreachable!("the first look leaves a document, built or not");
    };
    std::thread::spawn(move || ris::progress::follow(follower, ris::progress::EVERY, || false));
    (first, latest)
}

/// `may_start` has refused a ris built without a window before this.
#[cfg(not(feature = "window"))]
fn hold_window(_: &Project, _: &Actor, _: View) -> Result<Output, CliError> {
    unreachable!("a ris built without a window is refused one before it holds one")
}

#[cfg(test)]
#[path = "tests/ui.rs"]
mod tests;
