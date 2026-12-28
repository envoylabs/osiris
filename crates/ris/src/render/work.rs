//! The page `ris ui` opens: the progress of the work, the map of the
//! open phase, the person's latest leap in it, the items outside it,
//! the decisions and what the
//! work cost and how it went, as six views of one page, each drawn from
//! its own document.
//!
//! The drawing is not written twice. The page is put together from the
//! parts of the pages that each draw one document (the progress page's,
//! the map page's, the leap page's, the backlog page's, the decisions
//! page's and the metrics page's: style, markup and script)
//! inside a shell that holds a bar to move between the views and the
//! pane an id on any of them opens its record in. So the
//! view of the map here and the page `ris map` writes are drawn by the
//! same script, and a change to one is a change to both. The colour of
//! each state a row is drawn in is no page's own: the shell holds the
//! one statement of them (`super::state_style`).
//!
//! Each of those pages is written so its parts can stand beside the
//! others': its style refers to its own elements by id, and its script
//! reads its first document from an element that only its own page
//! need hold.

use ris_core::ids::Actor;
use serde_json::Value;

use super::{document, in_script};
use crate::schema;
use crate::ui::View;

/// The shell: the bar, the room for each view, and the places the two
/// pages' parts, the scripts and the first documents are written in.
const SHELL: &str = include_str!("../../assets/work.html");

/// One page's parts, as the shell takes them.
struct Parts<'a> {
    /// Its style sheet: the text of its `style` element.
    style: &'a str,
    /// Its markup: what its `body` holds ahead of its first script.
    body: &'a str,
    /// The script that draws its document: its last `script` element.
    script: &'a str,
}

/// The text of `page` between the first `open` and the `close` after it.
fn between<'a>(page: &'a str, open: &str, close: &str) -> &'a str {
    let from = page.find(open).expect("the page has the part") + open.len();
    let len = page[from..].find(close).expect("the part is closed");
    &page[from..from + len]
}

/// The parts of `page`, one of the pages that draw one document.
fn parts(page: &str) -> Parts<'_> {
    let body = between(page, "<body", "<script");
    let script_at = page.rfind("<script>").expect("the page's script") + "<script>".len();
    Parts {
        style: between(page, "<style>", "</style>"),
        // After the end of the `body` tag itself, whatever it carries.
        body: &body[body.find('>').expect("the body tag is closed") + 1..],
        script: between(&page[script_at..], "", "</script>"),
    }
}

/// `template` with each of `places`, a marker and what goes there,
/// filled. Only the template is searched, so no text written in (a
/// document that holds a marker's text, say) is taken for a place.
fn fill(template: &str, places: &[(&str, &str)]) -> String {
    // The first place in `rest`: where its marker starts, the marker, and
    // what goes there.
    let first = |rest: &str| {
        places
            .iter()
            .filter_map(|(marker, text)| rest.find(marker).map(|at| (at, *marker, *text)))
            .min_by_key(|(at, ..)| *at)
    };
    // The template from each place on, the whole of it first.
    let rests = std::iter::successors(Some(template), |rest| {
        let rest: &str = rest;
        first(rest).map(|(at, marker, _)| &rest[at + marker.len()..])
    });
    rests
        .flat_map(|rest| match first(rest) {
            Some((at, _, text)) => [&rest[..at], text],
            None => [rest, ""],
        })
        .collect()
}

/// The backlog page's template, whose parts are the page's Backlog
/// view.
const BACKLOG_PAGE: &str = include_str!("../../assets/backlog.html");

/// The decisions page's template, whose parts are the page's
/// Decisions view.
const DECISIONS_PAGE: &str = include_str!("../../assets/decisions.html");

/// The metrics page's template, whose parts are the page's Metrics
/// view.
const METRICS_PAGE: &str = include_str!("../../assets/metrics.html");

/// The leap page's template, whose parts are the page's Leap view. It
/// draws its code with the map page's rows (`crate::map::CODE_ROW`) and
/// in the map page's style, which the shell holds beside it.
const LEAP_PAGE: &str = include_str!("../../assets/leap.html");

/// What the views' scripts share (`view.js`): the making and placing of
/// an element, the line that says when a document was built, the parts
/// of the page's address a view keeps, and the keys a view takes and
/// steps through its list by. The progress page written on its own
/// carries it too (`super::progress`).
pub(super) const SHARED: &str = include_str!("../../assets/view.js");

/// The first document of each view of the page.
pub struct Firsts<'a> {
    pub progress: &'a schema::Progress,
    pub map: &'a schema::MapLive,
    pub leap: &'a schema::LeapView,
    pub backlog: &'a schema::Backlog,
    pub decisions: &'a schema::Decisions,
    pub metrics: &'a schema::MetricsView,
    /// The records an id on any view opens (`crate::records`).
    pub records: &'a schema::Records,
}

/// What the window that serves the page gives it for one showing.
pub struct Showing<'a> {
    /// The nonce each of the page's script elements carries, which is
    /// what the window's content security policy lets run
    /// (`ris_window::policy`): letters and digits.
    pub nonce: &'a str,
    /// Who the window does what the page asks as (`crate::act`): the
    /// actor of the command that opened it. The page shows it and
    /// sends it nowhere.
    pub acts_as: &'a Actor,
}

/// The page, self-contained, with `firsts` as the first document of
/// each view, opening on `view` where its address gives none, as the
/// window serves it for `showing`. In the window each view then asks for
/// its own later documents (`crate::follow`), at
/// `crate::progress::ASKS`, `crate::map_live::ASKS`,
/// `crate::leap_view::ASKS`, `crate::backlog::ASKS`,
/// `crate::decisions::ASKS` and `crate::metrics_view::ASKS`, the records an id opens at
/// `crate::records::ASKS`, and may ask the window to act
/// (`crate::act`).
pub fn work_page(firsts: &Firsts, view: View, showing: &Showing) -> String {
    compose(
        &Docs {
            progress: document(firsts.progress),
            map: document(firsts.map),
            leap: document(firsts.leap),
            backlog: document(firsts.backlog),
            decisions: document(firsts.decisions),
            metrics: document(firsts.metrics),
            records: document(firsts.records),
        },
        view,
        showing,
    )
}

/// The first document of each view, as JSON.
pub(super) struct Docs {
    pub progress: Value,
    pub map: Value,
    pub leap: Value,
    pub backlog: Value,
    pub decisions: Value,
    pub metrics: Value,
    pub records: Value,
}

/// The page with each document of `Docs` and who the window acts as written
/// in, each in a script element that holds data (`super::in_script`),
/// and the nonce written on each script element that is run. The nonce
/// is written where the shell has its place and nowhere else, so no
/// text of a document carries it.
pub(super) fn compose(docs: &Docs, view: View, showing: &Showing) -> String {
    let progress_page = parts(super::progress::PAGE);
    let map_page = parts(crate::map::PAGE);
    let leap_page = parts(LEAP_PAGE);
    let backlog_page = parts(BACKLOG_PAGE);
    let decisions_page = parts(DECISIONS_PAGE);
    let metrics_page = parts(METRICS_PAGE);
    fill(
        SHELL,
        &[
            ("/*PROGRESS_STYLE*/", progress_page.style),
            ("/*MAP_STYLE*/", map_page.style),
            ("/*LEAP_STYLE*/", leap_page.style),
            ("/*BACKLOG_STYLE*/", backlog_page.style),
            ("/*DECISIONS_STYLE*/", decisions_page.style),
            ("/*METRICS_STYLE*/", metrics_page.style),
            ("/*STATES_STYLE*/", super::state_style::STATES),
            ("/*VIEW*/", view.as_str()),
            ("/*NONCE*/", showing.nonce),
            ("/*ACTS_AS*/", &in_script(&document(showing.acts_as))),
            ("/*ACT*/", crate::act::SCRIPT),
            ("<!--PROGRESS_BODY-->", progress_page.body),
            ("<!--MAP_BODY-->", map_page.body),
            ("<!--LEAP_BODY-->", leap_page.body),
            ("<!--BACKLOG_BODY-->", backlog_page.body),
            ("<!--DECISIONS_BODY-->", decisions_page.body),
            ("<!--METRICS_BODY-->", metrics_page.body),
            ("/*PROGRESS_DATA*/", &in_script(&docs.progress)),
            ("/*MAP_DATA*/", &in_script(&docs.map)),
            ("/*LEAP_DATA*/", &in_script(&docs.leap)),
            ("/*BACKLOG_DATA*/", &in_script(&docs.backlog)),
            ("/*DECISIONS_DATA*/", &in_script(&docs.decisions)),
            ("/*METRICS_DATA*/", &in_script(&docs.metrics)),
            ("/*RECORDS_DATA*/", &in_script(&docs.records)),
            ("/*D3*/", crate::map::D3),
            ("/*FOLLOW*/", crate::follow::SCRIPT),
            ("/*SHARED*/", SHARED),
            ("/*CODE*/", crate::map::CODE_ROW),
            ("/*RECORDS*/", crate::records::SCRIPT),
            ("/*PROGRESS_SCRIPT*/", progress_page.script),
            ("/*MAP_SCRIPT*/", map_page.script),
            ("/*LEAP_SCRIPT*/", leap_page.script),
            ("/*BACKLOG_SCRIPT*/", backlog_page.script),
            ("/*DECISIONS_SCRIPT*/", decisions_page.script),
            ("/*METRICS_SCRIPT*/", metrics_page.script),
        ],
    )
}

#[cfg(test)]
#[path = "tests/work_page.rs"]
mod tests;
