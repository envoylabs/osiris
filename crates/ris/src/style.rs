//! Colour, when it helps and only then.
//!
//! Styling is on when stdout is a terminal, `NO_COLOR` is unset and the
//! output is text rather than JSON; otherwise every helper returns its
//! input unchanged, so transcripts and pipes stay plain. The choice is
//! a [`Styling`], made by the binary where it reads the command line
//! and passed to each part that prints in colour: nothing remembers it.

use std::io::IsTerminal;

use anstyle::{AnsiColor, Style};

/// Whether what is printed is coloured. It is a value handed down, not
/// a setting read from anywhere, so a function that prints in colour
/// says so in its signature and a test chooses either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Styling {
    on: bool,
}

impl Styling {
    /// No colour: what a pipe, a file, JSON output and a test that reads
    /// the words are given.
    pub const PLAIN: Styling = Styling { on: false };

    /// Colour: what a terminal is given.
    pub const COLOURED: Styling = Styling { on: true };

    /// The choice for this process's stdout. `json` forces plain output.
    pub fn for_stdout(json: bool) -> Styling {
        Styling {
            on: !json && std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal(),
        }
    }

    /// Whether styling is on.
    pub fn on(self) -> bool {
        self.on
    }

    fn paint(self, style: Style, s: &str) -> String {
        if self.on {
            format!("{style}{s}{style:#}")
        } else {
            s.to_owned()
        }
    }

    /// `s` in `seat`'s colour: the prefix `ris logs` puts on each line
    /// when it shows more than one seat.
    pub fn seat(self, seat: &str, s: &str) -> String {
        self.paint(Style::new().fg_color(Some(seat_colour(seat).into())), s)
    }

    /// A section header: `== report ==`.
    pub fn header(self, s: &str) -> String {
        self.paint(
            Style::new().bold().fg_color(Some(AnsiColor::Cyan.into())),
            s,
        )
    }

    /// A sub-heading inside a section: `substantive decisions:`.
    pub fn heading(self, s: &str) -> String {
        self.paint(Style::new().bold(), s)
    }

    /// An item's state word, coloured by what it means for the person.
    pub fn state(self, s: &str) -> String {
        let style = match s {
            "ready" => Style::new().fg_color(Some(AnsiColor::Green.into())),
            "claimed" => Style::new().fg_color(Some(AnsiColor::Yellow.into())),
            "blocked" => Style::new().fg_color(Some(AnsiColor::Red.into())),
            "done" => Style::new().fg_color(Some(AnsiColor::Blue.into())),
            "merged" => Style::new().dimmed(),
            _ => Style::new(),
        };
        self.paint(style, s)
    }

    /// A check that passed.
    pub fn passed(self, s: &str) -> String {
        self.paint(Style::new().fg_color(Some(AnsiColor::Green.into())), s)
    }

    /// A check that failed, or a refusal.
    pub fn failed(self, s: &str) -> String {
        self.paint(Style::new().bold().fg_color(Some(AnsiColor::Red.into())), s)
    }

    /// The recommendation mark on an option.
    pub fn recommended(self, s: &str) -> String {
        self.paint(
            Style::new().bold().fg_color(Some(AnsiColor::Green.into())),
            s,
        )
    }

    /// The mark on an answer given outside the options.
    pub fn other(self, s: &str) -> String {
        self.paint(
            Style::new()
                .bold()
                .fg_color(Some(AnsiColor::Magenta.into())),
            s,
        )
    }

    /// De-emphasised text: hashes, footers.
    pub fn dim(self, s: &str) -> String {
        self.paint(Style::new().dimmed(), s)
    }
}

/// The colours a seat may take: few enough to tell apart at a glance
/// on most terminal themes. Red is left out, since elsewhere it means a
/// failure or a refusal.
const SEAT_COLOURS: [AnsiColor; 6] = [
    AnsiColor::Cyan,
    AnsiColor::Green,
    AnsiColor::Yellow,
    AnsiColor::Blue,
    AnsiColor::Magenta,
    AnsiColor::BrightBlue,
];

/// A seat's colour, from its name alone, so it is the same on every
/// run and every machine: a 32-bit FNV-1a hash of the name picks from
/// [`SEAT_COLOURS`]. The standard library's hasher is not used because
/// it does not promise the same output between Rust releases. Two
/// seats may share a colour; the seat's name is always printed beside
/// it, so nothing depends on the colour.
pub fn seat_colour(seat: &str) -> AnsiColor {
    let h = seat.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    SEAT_COLOURS[h as usize % SEAT_COLOURS.len()]
}

#[cfg(test)]
#[path = "tests/style.rs"]
mod tests;
