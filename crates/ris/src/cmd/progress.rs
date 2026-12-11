//! `ris progress`: a window on the progress of the work, kept current
//! until it is closed. The window shows the progress page
//! (`ris::render::progress_page`), which asks the window for its data
//! on a timer (`ris::follow`); the window answers with the latest
//! document, which a follower (`ris::progress`) keeps current.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris_core::ids::Actor;

/// `ris progress`: the person's. A seat is refused, as `ris window`
/// refuses one. It has no `--json` data: it ends with its window.
pub(crate) fn progress(p: &Project, actor: &Actor) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: a window is the person's; a seat never opens one\n  \
             next: `ris summary` gives the same picture as text"
                .into(),
        ));
    }
    open_window(p)
}

/// Open the window on the work as it stands, with a follower keeping it
/// current on a thread of its own, and stay until the window is closed.
#[cfg(feature = "window")]
fn open_window(p: &Project) -> Result<Output, CliError> {
    use std::io::Write;
    let mut follower = ris::progress::Follower::new(Project::open(&p.root)?);
    let Some(first) = follower.look(ris::progress::Moment::now())? else {
        unreachable!("the first look builds the document");
    };
    let latest = follower.latest();
    std::thread::spawn(move || {
        let never = std::sync::atomic::AtomicBool::new(false);
        ris::progress::follow(follower, ris::progress::EVERY, &never);
    });
    // A reader that has gone is not this command's failure.
    let say = |line: &str| {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    };
    let Err(why) = ris_window::show_live(
        "ris progress",
        ris::render::progress_page(&first),
        vec![ris_window::Live::new(
            &format!("/{}", ris::progress::ASKS),
            move || latest.get(),
        )],
        || say("the progress window is open; it follows the work until you close it"),
    );
    Err(CliError::Other(why))
}

/// Without a window there is no way to follow the work: a page in a
/// browser cannot ask for new data without a port, and osiris opens
/// none.
#[cfg(not(feature = "window"))]
fn open_window(_: &Project) -> Result<Output, CliError> {
    Err(CliError::Other(
        "refused: this ris is built without a window, and a page in a browser cannot follow \
         the work without a port, which osiris does not open\n  \
         next: build ris with `--features window` (the build command of [install] in \
         .osiris/config.toml can say it), or run `ris summary` for the same picture as text"
            .into(),
    ))
}
