//! A unified diff, as `git diff` writes it, read line by line: each
//! line of a hunk with the number it has in the old file and in the new.
//!
//! The format is read here and nowhere else: the map takes from it the
//! lines a change added and removed ([`crate::map::changes`]), the
//! page's colours the lines it draws ([`crate::colour::drawn`]), and the
//! exit scan the lines a commit adds, with the file each is in
//! ([`crate::exits::scan_diff`]).
//!
//! A diff is read one file at a time. What comes before a file's first
//! hunk is its header, and from that hunk on every line of the file's
//! part is a hunk's header or a line of a hunk: once a hunk has begun,
//! no line is taken for the file's header by how its text begins. A
//! diff of several files is first cut into its files ([`files`]).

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
pub(crate) struct Placed<'a> {
    pub side: Side,
    /// Its text, without the sign that begins it in the diff.
    pub text: &'a str,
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

    /// `line`, which the diff wrote as `raw`, as it is placed, where it
    /// is a line of a hunk.
    fn placed<'a>(self, line: &Line, raw: &'a str) -> Option<Placed<'a>> {
        match line {
            Line::Of(side) if self.in_hunk => Some(Placed {
                side: *side,
                text: raw.get(1..).unwrap_or_default(),
                was: self.was,
                now: self.now,
            }),
            _ => None,
        }
    }
}

/// The lines of the hunks of one file's unified diff, in order, each
/// placed.
pub(crate) fn placed(diff: &str) -> Vec<Placed<'_>> {
    let lines: Vec<Line> = diff.lines().map(Line::of).collect();
    // The reading before each line, each made from the one before it.
    let readings = std::iter::successors(Some((0, Reading::default())), |(at, reading)| {
        lines.get(*at).map(|line| (at + 1, reading.after(line)))
    })
    .map(|(_, reading)| reading);
    lines
        .iter()
        .zip(diff.lines())
        .zip(readings)
        .filter_map(|((line, raw), reading)| reading.placed(line, raw))
        .collect()
}

/// What begins the line that opens a file's part of a diff of several
/// files, as `git diff` writes it. No line of a hunk begins so: each
/// begins with its sign, which is a space where the line is in both
/// files.
const FILE_START: &str = "diff --git ";

/// A unified diff of several files, cut into its files in order: each
/// part runs from the line that opens a file to the next such line. A
/// diff with no such line is one file's, and an empty one is none's.
pub(crate) fn files(diff: &str) -> Vec<&str> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(
            diff.match_indices(FILE_START)
                .map(|(at, _)| at)
                .filter(|at| diff[..*at].ends_with('\n')),
        )
        .collect();
    let ends = starts.iter().skip(1).copied().chain([diff.len()]);
    starts
        .iter()
        .zip(ends)
        .map(|(start, end)| &diff[*start..end])
        .filter(|part| !part.is_empty())
        .collect()
}

/// The name the header of one file's diff gives the new file
/// (`+++ b/src/a.rs`), without the `b/` git puts before it and the tab
/// it puts after a name with a space in it; `None` where the header
/// names none.
pub(crate) fn new_name(diff: &str) -> Option<&str> {
    diff.lines()
        .take_while(|line| hunk_start(line).is_none())
        .find_map(|line| line.strip_prefix("+++ "))
        .map(|name| name.strip_prefix("b/").unwrap_or(name))
        .map(|name| name.split_once('\t').map_or(name, |(name, _)| name))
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
