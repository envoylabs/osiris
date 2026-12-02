//! `ris map`: a change set as a map of the source code, and the window
//! that shows its page.

use std::path::Path;

use ris::map::{Form, Show};
use ris::project::{CliError, Project};
use ris::render::Output;
use ris_core::ids::Actor;

use super::setup::shown_beside;
use crate::MapTarget;

/// `ris map A..B` outside a project. A range is any repository's
/// history: it is read with the default configuration, and printed or
/// written, never opened, since there is no project to keep the page
/// in.
pub(crate) fn range_anywhere(
    cwd: &Path,
    spec: &str,
    html: Option<&Path>,
    list: bool,
    steps: bool,
) -> Result<Output, CliError> {
    let range = ris::map::git_range(cwd, spec)?;
    let map = ris::map::build_range(cwd, &ris::config::MapConfig::default(), &range)?;
    match (html, list) {
        (Some(file), _) => ris::map::output(map, Show::Write(file)),
        (None, true) => ris::map::output(map, Show::List { steps }),
        (None, false) => ris::map::output(map, Show::Text),
    }
}

/// `ris map` in a project: the open phase's change set, a named
/// phase's, or a git range's, as text, as a list, written to a file,
/// or opened as a page.
pub(crate) fn map(
    p: &Project,
    actor: &Actor,
    json: bool,
    phase: Option<&MapTarget>,
    html: Option<&Path>,
    list: bool,
    steps: bool,
) -> Result<Output, CliError> {
    let l = p.load()?;
    let map = match phase {
        Some(MapTarget::Range(spec)) => {
            let range = ris::map::git_range(&p.work, spec)?;
            ris::map::build_range(&p.work, &p.config.map, &range)?
        }
        Some(MapTarget::Phase(id)) => ris::map::build(p, &l, &ris::map::range(p, &l, Some(*id))?)?,
        None => ris::map::build(p, &l, &ris::map::range(p, &l, None)?)?,
    };
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdout());
    match (
        ris::map::form(actor, json, html.is_some(), list, terminal),
        html,
    ) {
        (Form::Write, Some(file)) => ris::map::output(map, Show::Write(file)),
        (Form::Open, _) => {
            let file = p.root.join(ris::project::DIR).join(ris::map::PAGE_FILE);
            ris::map::output(
                map,
                Show::Open {
                    file: &file,
                    shown: &shown_beside(p, &file),
                    opener: &page_opener(),
                },
            )
        }
        (Form::List, _) => ris::map::output(map, Show::List { steps }),
        _ => ris::map::output(map, Show::Text),
    }
}

/// How `ris map` opens its page: in a window held by this program run
/// again, where it is built with one and can name itself; otherwise in
/// the browser.
fn page_opener() -> ris::map::Opener {
    match std::env::current_exe() {
        Ok(exe) if cfg!(feature = "window") => ris::map::Opener::window(&exe),
        _ => ris::map::Opener::platform(),
    }
}

/// `ris window FILE`: serve the page in FILE to a window of its own and
/// stay until the window is closed. Its first line of output is what
/// `ris map` waits for: [`ris::map::SHOWN`], or why there is no window.
pub(crate) fn window(actor: &Actor, file: &Path) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: a window is the person's; a seat never opens one\n  \
             next: `ris map --list` prints the same files, and `ris map --html FILE` writes the page"
                .into(),
        ));
    }
    #[cfg(feature = "window")]
    {
        use std::io::Write;
        let page = std::fs::read_to_string(file)?;
        // A reader that has gone is not this command's failure.
        let say = |line: &str| {
            let mut out = std::io::stdout();
            let _ = writeln!(out, "{line}").and_then(|()| out.flush());
        };
        let Err(why) = ris_window::show("ris map", page, || say(ris::map::SHOWN));
        say(&why);
        Err(CliError::Other(why))
    }
    #[cfg(not(feature = "window"))]
    Err(CliError::Other(format!(
        "this ris is built without a window, so {} is not shown in one\n  \
         next: build ris with `--features window`, or open the file in a browser",
        file.display()
    )))
}
