//! A unified diff, as `git diff` writes it, read line by line: each
//! line of a hunk with the number it has in the old file and in the new.
//!
//! The format is read here and nowhere else: the map takes from it the
//! lines a change added and removed ([`crate::map::changes`]), and the
//! page's colours the lines it draws ([`crate::colour::drawn`]).

/// What a line of a hunk is to the two files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// In the new file only.
    Added,
    /// In the old file only.
    Removed,
    /// In both.
    Unchanged,
}

/// One line of a hunk, placed in the two files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub side: Side,
    /// Its number in the old file; for an added line, the number of the
    /// old line it sits before.
    pub was: u64,
    /// Its number in the new file; for a removed line, the number of
    /// the new line it sat before.
    pub now: u64,
}

/// What a line of a unified diff is.
enum Line {
    /// A hunk's header, with the first old and new line numbers it
    /// names.
    Hunk(u64, u64),
    /// A line of one of the files, or of both.
    Of(Side),
    /// Git's remark that a file does not end in a newline.
    Remark,
}

impl Line {
    fn of(line: &str) -> Self {
        match (hunk_start(line), line.as_bytes().first()) {
            (Some((old, new)), _) => Self::Hunk(old, new),
            (None, Some(b'+')) => Self::Of(Side::Added),
            (None, Some(b'-')) => Self::Of(Side::Removed),
            (None, Some(b'\\')) => Self::Remark,
            (None, _) => Self::Of(Side::Unchanged),
        }
    }
}

/// Where the reading of a diff stands before one of its lines: the
/// number the next old line has and the next new one, and whether a
/// hunk has begun. What comes before the first hunk is the file's
/// header, and is no line of either file.
#[derive(Clone, Copy, Default)]
struct Reading {
    was: u64,
    now: u64,
    in_hunk: bool,
}

impl Reading {
    /// The reading after `line`.
    fn after(self, line: &Line) -> Self {
        let (was, now) = (self.was, self.now);
        match line {
            Line::Hunk(was, now) => Self {
                was: *was,
                now: *now,
                in_hunk: true,
            },
            _ if !self.in_hunk => self,
            Line::Of(Side::Added) => Self {
                now: now + 1,
                ..self
            },
            Line::Of(Side::Removed) => Self {
                was: was + 1,
                ..self
            },
            Line::Remark => self,
            Line::Of(Side::Unchanged) => Self {
                was: was + 1,
                now: now + 1,
                ..self
            },
        }
    }

    /// `line` as it is placed, where it is a line of a hunk.
    fn placed(self, line: &Line) -> Option<Placed> {
        match line {
            Line::Of(side) if self.in_hunk => Some(Placed {
                side: *side,
                was: self.was,
                now: self.now,
            }),
            _ => None,
        }
    }
}

/// The lines of the hunks of a unified diff, in order, each placed.
pub(crate) fn placed(diff: &str) -> Vec<Placed> {
    let lines: Vec<Line> = diff.lines().map(Line::of).collect();
    // The reading before each line, each made from the one before it.
    let readings = std::iter::successors(Some((0, Reading::default())), |(at, reading)| {
        lines.get(*at).map(|line| (at + 1, reading.after(line)))
    })
    .map(|(_, reading)| reading);
    lines
        .iter()
        .zip(readings)
        .filter_map(|(line, reading)| reading.placed(line))
        .collect()
}

/// The first old and new line numbers a hunk's header names
/// (`@@ -3,7 +3,9 @@`), or `None` for any other line.
fn hunk_start(line: &str) -> Option<(u64, u64)> {
    let (old, rest) = line.strip_prefix("@@ -")?.split_once(' ')?;
    let first = |part: &str| part.split(',').next()?.parse::<u64>().ok();
    Some((
        first(old)?,
        first(rest.split(' ').next()?.strip_prefix('+')?)?,
    ))
}
