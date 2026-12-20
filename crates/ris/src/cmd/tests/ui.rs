//! Who may open a window, on the commands' own functions against a
//! project of the test's own (`cmd::own`). The refusal is decided by
//! `ris::ui::may_start` and tested there; here each command that opens
//! or holds a window is shown to ask it first, so a seat is refused
//! before anything is opened. No test opens a window: only a seat is
//! asked here, and a seat is refused.

use std::path::Path;

use ris::project::CliError;
use ris::ui::View;
use ris_core::ids::{Actor, AgentName};

use super::{hold, ui};
use crate::cmd::map::window;
use crate::cmd::own;

/// The first line of a refusal in words.
fn first_line(result: Result<ris::render::Output, CliError>) -> String {
    match result {
        Err(CliError::Other(why)) => why.lines().next().unwrap_or("").to_owned(),
        Err(other) => panic!("expected a refusal in words, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

/// Every seat, whatever its role, is refused the window on the work in
/// the words `ris window` refuses it with: to start one, on either
/// view, and to be the process that holds one.
#[test]
fn a_seat_is_refused_the_window_on_the_work_as_any_window() {
    let p = own::project("ui-seat");
    for name in ["heron", "rook", "wren"] {
        let seat = Actor::Agent(AgentName(name.to_owned()));
        let refused = first_line(window(&seat, Path::new("page.html")));
        assert_eq!(
            refused, "refused: a window is the person's; a seat never opens one",
            "{name}"
        );
        for (asked, said) in [
            ("ui", first_line(ui(&p, &seat, View::Progress))),
            ("ui --view map", first_line(ui(&p, &seat, View::Map))),
            ("ui --hold", first_line(hold(&p, &seat, View::Progress))),
        ] {
            assert_eq!(said, refused, "{name}: {asked}");
        }
    }
}

/// A ris built without a window says so to the person, and how to build
/// one; nothing is shown, so no window opens here.
#[cfg(not(feature = "window"))]
#[test]
fn a_ris_built_without_a_window_says_so_and_how_to_build_one() {
    let said = match window(&Actor::Person, Path::new("page.html")) {
        Err(CliError::Other(why)) => why,
        other => panic!(
            "expected a refusal in words, got {:?}",
            other.map(|o| o.text)
        ),
    };
    assert!(said.contains("built without a window"), "{said}");
    assert!(said.contains("--features window"), "{said}");
}
