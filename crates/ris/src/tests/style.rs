use std::collections::BTreeSet;

use super::*;

#[test]
fn a_seats_colour_comes_from_its_name_alone() {
    // The same name gives the same colour every time it is asked.
    for name in ["heron", "rook", "wren", "kestrel", "kite"] {
        assert_eq!(seat_colour(name), seat_colour(name), "{name}");
    }
    // Pinned, so a change to the hash or the palette, which would give
    // every seat a different colour from the one it had, fails here.
    let got: Vec<AnsiColor> = ["heron", "rook", "wren"]
        .iter()
        .map(|n| seat_colour(n))
        .collect();
    assert_eq!(
        got,
        [AnsiColor::BrightBlue, AnsiColor::Cyan, AnsiColor::Green],
        "heron, rook, wren"
    );
}

#[test]
fn the_template_seats_take_different_colours() {
    // The seats `ris init` writes are heron, rook and wren; a project
    // that keeps them should see three colours.
    let got: Vec<(&str, AnsiColor)> = ["heron", "rook", "wren"]
        .iter()
        .map(|n| (*n, seat_colour(n)))
        .collect();
    let distinct: BTreeSet<u8> = got.iter().map(|(_, c)| *c as u8).collect();
    assert_eq!(distinct.len(), 3, "{got:?}");
}

#[test]
fn no_seat_takes_red() {
    assert!(!SEAT_COLOURS.contains(&AnsiColor::Red));
    assert!(!SEAT_COLOURS.contains(&AnsiColor::BrightRed));
}

/// Plain, every helper gives back its input as it is; coloured, each
/// wraps it in a style and a reset and keeps it whole.
#[test]
fn plain_leaves_the_text_as_it_is_and_coloured_wraps_it() {
    type Helper = fn(Styling, &str) -> String;
    let helpers: [(&str, Helper); 8] = [
        ("header", Styling::header),
        ("heading", Styling::heading),
        ("state", Styling::state),
        ("passed", Styling::passed),
        ("failed", Styling::failed),
        ("recommended", Styling::recommended),
        ("other", Styling::other),
        ("dim", Styling::dim),
    ];
    for (name, helper) in helpers {
        assert_eq!(helper(Styling::PLAIN, "ready"), "ready", "{name}");
        let coloured = helper(Styling::COLOURED, "ready");
        assert!(
            coloured.starts_with('\x1b') && coloured.ends_with("\x1b[0m"),
            "{name}: {coloured:?}"
        );
        assert!(coloured.contains("ready"), "{name}: {coloured:?}");
    }
    assert!(!Styling::PLAIN.on());
    assert!(Styling::COLOURED.on());
    assert!(!Styling::for_stdout(true).on(), "JSON is never coloured");
}

#[test]
fn a_coloured_prefix_keeps_the_seats_name_and_plain_output_is_untouched() {
    let prefix = "rook  |";
    assert_eq!(Styling::PLAIN.seat("rook", prefix), prefix);
    let coloured = Styling::COLOURED.seat("rook", prefix);
    assert!(coloured.starts_with('\x1b'), "{coloured:?}");
    assert!(coloured.contains(prefix), "{coloured:?}");
    assert!(coloured.ends_with("\x1b[0m"), "{coloured:?}");
}
