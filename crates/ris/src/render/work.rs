//! The page `ris ui` opens: the progress of the work, the map of the
//! open phase, the items outside it, the decisions taken and what the
//! work cost and how it went, as five views of one page, each drawn from
//! its own document.
//!
//! The drawing is not written twice. The page is put together from the
//! parts of the pages that each draw one document (the progress page's,
//! the map page's, the backlog page's, the decisions page's and the
//! metrics page's: style, markup and script)
//! inside a shell that holds a bar to move between the views. So the
//! view of the map here and the page `ris map` writes are drawn by the
//! same script, and a change to one is a change to both. The colour of
//! each state a row is drawn in is no page's own: the shell holds the
//! one statement of them (`super::state_style`).
//!
//! Each of those pages is written so its parts can stand beside the
//! others': its style names its own elements by id, and its script
//! reads its first document from an element that only its own page
//! need hold.

use serde_json::Value;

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

/// The first document of each view of the page.
pub struct Firsts<'a> {
    pub progress: &'a schema::Progress,
    pub map: &'a schema::MapLive,
    pub backlog: &'a schema::Backlog,
    pub decisions: &'a schema::Decisions,
    pub metrics: &'a schema::MetricsView,
}

/// The page, self-contained, with `firsts` as the first document of
/// each view, opening on `view` where its address names none. In the
/// window each view then asks for its own later documents
/// (`crate::follow`), at `crate::progress::ASKS`,
/// `crate::map_live::ASKS`, `crate::backlog::ASKS`,
/// `crate::decisions::ASKS` and `crate::metrics_view::ASKS`.
pub fn work_page(firsts: &Firsts, view: View) -> String {
    compose(
        &Docs {
            progress: value(firsts.progress),
            map: value(firsts.map),
            backlog: value(firsts.backlog),
            decisions: value(firsts.decisions),
            metrics: value(firsts.metrics),
        },
        view,
    )
}

/// A document as JSON.
fn value(doc: &impl serde::Serialize) -> Value {
    serde_json::to_value(doc).expect("the document serialises")
}

/// The first document of each view, as JSON.
pub(super) struct Docs {
    pub progress: Value,
    pub map: Value,
    pub backlog: Value,
    pub decisions: Value,
    pub metrics: Value,
}

/// The page with the five documents written in: each as JSON in a
/// script element the page reads back, with `<` written as its escape
/// so no text in a document can end the element.
pub(super) fn compose(docs: &Docs, view: View) -> String {
    let embedded = |doc: &Value| doc.to_string().replace('<', "\\u003c");
    let progress_page = parts(super::progress::PAGE);
    let map_page = parts(crate::map::PAGE);
    let backlog_page = parts(BACKLOG_PAGE);
    let decisions_page = parts(DECISIONS_PAGE);
    let metrics_page = parts(METRICS_PAGE);
    fill(
        SHELL,
        &[
            ("/*PROGRESS_STYLE*/", progress_page.style),
            ("/*MAP_STYLE*/", map_page.style),
            ("/*BACKLOG_STYLE*/", backlog_page.style),
            ("/*DECISIONS_STYLE*/", decisions_page.style),
            ("/*METRICS_STYLE*/", metrics_page.style),
            ("/*STATES_STYLE*/", super::state_style::STATES),
            ("/*VIEW*/", view.as_str()),
            ("<!--PROGRESS_BODY-->", progress_page.body),
            ("<!--MAP_BODY-->", map_page.body),
            ("<!--BACKLOG_BODY-->", backlog_page.body),
            ("<!--DECISIONS_BODY-->", decisions_page.body),
            ("<!--METRICS_BODY-->", metrics_page.body),
            ("/*PROGRESS_DATA*/", &embedded(&docs.progress)),
            ("/*MAP_DATA*/", &embedded(&docs.map)),
            ("/*BACKLOG_DATA*/", &embedded(&docs.backlog)),
            ("/*DECISIONS_DATA*/", &embedded(&docs.decisions)),
            ("/*METRICS_DATA*/", &embedded(&docs.metrics)),
            ("/*D3*/", crate::map::D3),
            ("/*FOLLOW*/", crate::follow::SCRIPT),
            ("/*PROGRESS_SCRIPT*/", progress_page.script),
            ("/*MAP_SCRIPT*/", map_page.script),
            ("/*BACKLOG_SCRIPT*/", backlog_page.script),
            ("/*DECISIONS_SCRIPT*/", decisions_page.script),
            ("/*METRICS_SCRIPT*/", metrics_page.script),
        ],
    )
}

#[cfg(test)]
#[path = "tests/work_page.rs"]
mod tests;
