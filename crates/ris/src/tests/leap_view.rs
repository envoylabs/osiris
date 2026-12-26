//! What the Leap view's document shows, as the log says it, on logs the
//! test writes (`crate::written`). The document itself is read from a
//! repository, and is tested against one in `cmd/tests/leap.rs`.

use super::*;
use crate::written::{after, loaded_with, open, seat, text};
use ris_core::command::Command;
use ris_core::ids::{Actor, CommitHash};

fn leap() -> Command {
    Command::LeapDraw {
        by: Actor::Person,
        phase: PhaseId(1),
        tip: CommitHash("c1".to_owned()),
        places: text("[]"),
        count: 0,
    }
}

/// With no phase open nothing is shown; an open phase shows its latest
/// leap, which a later leap replaces.
#[test]
fn the_latest_leap_of_the_open_phase_is_what_is_shown() {
    let none = loaded_with(crate::config::SpotScope::Codebase, []);
    assert_eq!(
        shown(&none),
        Shown {
            open: None,
            leap: None,
            judged: None,
            picks: 0
        }
    );
    let opened = after(none, [open("the work")]);
    assert_eq!(shown(&opened).open, Some(PhaseId(1)));
    assert_eq!(shown(&opened).leap, None);
    let leapt = after(opened, [leap()]);
    let first = shown(&leapt).leap.expect("a leap was drawn");
    let again = after(leapt, [leap()]);
    let second = shown(&again).leap.expect("a second leap was drawn");
    assert!(second > first, "{second} is the later of the two");
}

/// An answer to a leap changes nothing the document shows, so it reads
/// nothing again; a spot check drawing places does, since a place says
/// which spot checks drew it.
#[test]
fn an_answer_shows_nothing_new_and_a_spot_check_s_pick_does() {
    let leapt = after(
        loaded_with(crate::config::SpotScope::Codebase, [open("the work")]),
        [leap()],
    );
    let before = shown(&leapt);
    let draw = before.leap.expect("a leap was drawn");
    let answered = after(
        leapt,
        [Command::LeapAnswer {
            by: Actor::Person,
            phase: PhaseId(1),
            draw,
            place: 1,
            about: None,
            goal: text("wrong"),
            checks: Vec::new(),
        }],
    );
    assert_eq!(shown(&answered), before);
    let picked = after(
        answered,
        [Command::SpotPick {
            by: seat("wren"),
            phase: PhaseId(1),
            previous: None,
            tip: CommitHash("c1".to_owned()),
            places: text("[]"),
            count: 0,
        }],
    );
    assert_eq!(shown(&picked), Shown { picks: 1, ..before });
}
