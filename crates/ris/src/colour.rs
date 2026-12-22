//! Code coloured by its syntax, for the map page (D-149).
//!
//! A file's text is read by a syntax definition found from its name,
//! and each line comes back as the spans of it that are a keyword, a
//! string, a comment, a number, a type or a function's name. The page
//! draws a span in a colour of its own palette; the rest of a line is
//! drawn as it was. A file no definition is found for gives nothing,
//! and is drawn as it was.
//!
//! The whole file is read, in order, because a token is known only from
//! what came before it: a comment or a string that spans lines is one
//! on each line it covers. A diff is fragments of two files, so the map
//! reads each side whole and keeps the lines the page draws
//! ([`of_map`]).
//!
//! The definitions are syntect's, with those two-face adds (TypeScript,
//! TOML and others syntect does not bundle). This colours only: the
//! map's functions, calls and effect sites are read by its own parser
//! ([`crate::syntax`], D-109).

use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools;
use serde::Serialize;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

/// What a span of code is, as the page colours it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Keyword,
    String,
    Comment,
    Number,
    Type,
    Function,
}

/// One coloured span of a line: where it starts and where it ends (the
/// position after its last character), counted in UTF-16 code units as
/// the page's strings are, and what it is.
pub type Span = (u32, u32, TokenKind);

/// The coloured spans of the lines of one file the page draws, by line
/// number from 1: `old` in the file at the range's base, which the
/// removed lines of its diff are from, and `new` in the file at the
/// tip, which the added and unchanged lines and the functions of the
/// calls view are from. A line with nothing coloured is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct LineColours {
    pub old: BTreeMap<u64, Vec<Span>>,
    pub new: BTreeMap<u64, Vec<Span>>,
}

/// What code is coloured by: every syntax definition, syntect's own and
/// those two-face adds, and the kind each scope makes a span. It is
/// loaded once by what colours a map, and every file is read by it.
pub struct Syntaxes {
    set: SyntaxSet,
    kinds: Vec<(Scope, Option<TokenKind>)>,
}

/// The scopes that make a span one kind, the first that matches
/// standing. A scope is matched by its leading atoms, as editors'
/// colour schemes match them.
fn kinds() -> Vec<(Scope, Option<TokenKind>)> {
    [
        ("comment", Some(TokenKind::Comment)),
        ("string", Some(TokenKind::String)),
        ("constant.numeric", Some(TokenKind::Number)),
        ("constant.language", Some(TokenKind::Keyword)),
        // An operator written as a word is a keyword; one written as a
        // sign is left in the line's own colour.
        ("keyword.operator.word", Some(TokenKind::Keyword)),
        ("keyword.operator", None),
        ("keyword", Some(TokenKind::Keyword)),
        ("storage", Some(TokenKind::Keyword)),
        ("entity.name.function", Some(TokenKind::Function)),
        ("support.function", Some(TokenKind::Function)),
        ("variable.function", Some(TokenKind::Function)),
        ("entity.name.type", Some(TokenKind::Type)),
        ("entity.name.class", Some(TokenKind::Type)),
        ("entity.name.struct", Some(TokenKind::Type)),
        ("entity.name.enum", Some(TokenKind::Type)),
        ("entity.name.trait", Some(TokenKind::Type)),
        ("entity.name.interface", Some(TokenKind::Type)),
        ("entity.name.namespace", Some(TokenKind::Type)),
        ("entity.other.inherited-class", Some(TokenKind::Type)),
        ("support.type", Some(TokenKind::Type)),
        ("support.class", Some(TokenKind::Type)),
    ]
    .into_iter()
    .map(|(scope, kind)| (Scope::new(scope).expect("a scope's name"), kind))
    .collect()
}

impl Syntaxes {
    /// Every definition and the kinds, loaded.
    pub fn load() -> Self {
        Self {
            set: two_face::syntax::extra_newlines(),
            kinds: kinds(),
        }
    }

    /// The syntax definition for a file, from its name: by the whole
    /// name (`Makefile`), then by what follows its last dot, as the
    /// library finds one for a file. `None` when it knows neither.
    fn syntax_of(&self, path: &str) -> Option<&SyntaxReference> {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.set.find_syntax_by_extension(name).or_else(|| {
            let (_, extension) = name.rsplit_once('.')?;
            self.set.find_syntax_by_extension(extension)
        })
    }

    /// Whether a file's name is one a syntax definition is found for.
    pub fn known(&self, path: &str) -> bool {
        self.syntax_of(path).is_some()
    }

    /// What the innermost scope that says anything makes a span: the
    /// scopes are read from the innermost out, so a keyword inside a
    /// string's interpolation is a keyword, and the sign that opens a
    /// string, which says nothing itself, is the string's.
    fn kind_of(&self, scopes: &[Scope]) -> Option<TokenKind> {
        scopes.iter().rev().find_map(|scope| {
            self.kinds
                .iter()
                .find(|(prefix, _)| prefix.is_prefix_of(*scope))
                .map(|(_, kind)| *kind)
        })?
    }
}

/// The length of `text` in UTF-16 code units.
fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// One line's spans: `cuts` are the byte offsets where its scopes
/// change, each with the kind that holds from there, in order. Spans of
/// one kind that touch are one span, and white space alone is no span.
fn spans(line: &str, cuts: &[(usize, Option<TokenKind>)]) -> Vec<Span> {
    cuts.iter()
        .enumerate()
        .filter_map(|(i, (from, kind))| {
            let to = cuts.get(i + 1).map_or(line.len(), |(next, _)| *next);
            let (kind, text) = ((*kind)?, line.get(*from..to)?);
            let start = units(&line[..*from]);
            (!text.trim().is_empty()).then(|| (start, start + units(text), kind))
        })
        .coalesce(|before, span| {
            if before.1 == span.0 && before.2 == span.2 {
                Ok((before.0, span.1, span.2))
            } else {
                Err((before, span))
            }
        })
        .collect()
}

impl Syntaxes {
    /// The coloured spans of each line of a file, in order: one entry a
    /// line, empty for a line with nothing coloured. `None` when no
    /// syntax definition is found for the file's name. A file the
    /// definition cannot read to its end is coloured as far as it was
    /// read.
    pub fn tokens(&self, path: &str, text: &str) -> Option<Vec<Vec<Span>>> {
        // Mutable by interface: `syntect::parsing::ParseState::parse_line`
        // takes `&mut self`: the state of the file's reading is kept in
        // it from one line to the next.
        let mut state = ParseState::new(self.syntax_of(path)?);
        // Mutable by interface: `syntect::parsing::ScopeStack::apply`
        // takes `&mut self`: the scopes that hold are kept in it from
        // one change of scope to the next.
        let mut stack = ScopeStack::new();
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        // The lines as far as the definition reads them: the first it
        // cannot read ends the reading.
        let read: Vec<Vec<Span>> = lines
            .iter()
            .map_while(|line| {
                let ops = state.parse_line(line, &self.set).ok()?;
                let shown = line.trim_end_matches(['\n', '\r']);
                let first = (0, self.kind_of(stack.as_slice()));
                let changes = ops
                    .iter()
                    .map(|(at, op)| {
                        stack.apply(op).ok()?;
                        Some(((*at).min(shown.len()), self.kind_of(stack.as_slice())))
                    })
                    .collect::<Option<Vec<_>>>()?;
                let cuts: Vec<_> = std::iter::once(first).chain(changes).collect();
                Some(spans(shown, &cuts))
            })
            .collect();
        let unread = lines.len() - read.len();
        Some(
            read.into_iter()
                .chain(std::iter::repeat_n(Vec::new(), unread))
                .collect(),
        )
    }
}

/// What a line of a unified diff is.
enum DiffLine {
    /// A hunk's header, with the first old and new line numbers it
    /// names.
    Hunk(u64, u64),
    Added,
    Removed,
    /// Git's remark that a file does not end in a newline.
    Remark,
    Unchanged,
}

impl DiffLine {
    fn of(line: &str) -> Self {
        match (hunk_start(line), line.as_bytes().first()) {
            (Some((old, new)), _) => Self::Hunk(old, new),
            (None, Some(b'+')) => Self::Added,
            (None, Some(b'-')) => Self::Removed,
            (None, Some(b'\\')) => Self::Remark,
            (None, _) => Self::Unchanged,
        }
    }
}

/// Where the reading of a diff stands before one of its lines: the
/// number the next old line has and the next new one, and whether a
/// hunk has begun.
#[derive(Clone, Copy, Default)]
struct Reading {
    was: u64,
    now: u64,
    in_hunk: bool,
}

impl Reading {
    /// The reading after `line`.
    fn after(self, line: &DiffLine) -> Self {
        let (was, now) = (self.was, self.now);
        match line {
            DiffLine::Hunk(was, now) => Self {
                was: *was,
                now: *now,
                in_hunk: true,
            },
            _ if !self.in_hunk => self,
            DiffLine::Added => Self {
                now: now + 1,
                ..self
            },
            DiffLine::Removed => Self {
                was: was + 1,
                ..self
            },
            DiffLine::Remark => self,
            DiffLine::Unchanged => Self {
                was: was + 1,
                now: now + 1,
                ..self
            },
        }
    }

    /// The number `line` is drawn at in the old file, and in the new.
    fn drawn(self, line: &DiffLine) -> (Option<u64>, Option<u64>) {
        match line {
            _ if !self.in_hunk => (None, None),
            DiffLine::Hunk(..) | DiffLine::Remark => (None, None),
            DiffLine::Removed => (Some(self.was), None),
            DiffLine::Added | DiffLine::Unchanged => (None, Some(self.now)),
        }
    }
}

/// The lines of a unified diff the page draws, as line numbers in the
/// old file (the removed lines) and in the new (the added and the
/// unchanged).
pub fn drawn(diff: &str) -> (BTreeSet<u64>, BTreeSet<u64>) {
    let lines: Vec<DiffLine> = diff.lines().map(DiffLine::of).collect();
    // The reading before each line, each made from the one before it.
    let readings = std::iter::successors(Some((0, Reading::default())), |(at, reading)| {
        lines.get(*at).map(|line| (at + 1, reading.after(line)))
    })
    .map(|(_, reading)| reading);
    let (old, new): (Vec<_>, Vec<_>) = lines
        .iter()
        .zip(readings)
        .map(|(line, reading)| reading.drawn(line))
        .unzip();
    (
        old.into_iter().flatten().collect(),
        new.into_iter().flatten().collect(),
    )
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

impl Syntaxes {
    /// Of a file's `text`, the coloured spans of the lines numbered in
    /// `wanted`, leaving out lines with nothing coloured; empty when no
    /// line is wanted, there is no text, or no syntax definition is
    /// found.
    fn kept(
        &self,
        path: &str,
        text: Option<&String>,
        wanted: &BTreeSet<u64>,
    ) -> BTreeMap<u64, Vec<Span>> {
        let Some(lines) = text
            .filter(|_| !wanted.is_empty())
            .and_then(|t| self.tokens(path, t))
        else {
            return BTreeMap::new();
        };
        wanted
            .iter()
            .filter_map(|n| {
                let spans = lines.get(usize::try_from(*n).ok()?.checked_sub(1)?)?;
                (!spans.is_empty()).then(|| (*n, spans.clone()))
            })
            .collect()
    }

    /// The colours of every line the page draws of `map`: each diff's
    /// lines, and the lines of each function the calls view shows in
    /// full. `old` and `new` hold the whole text of the files at the
    /// range's base and at its tip, by path. A file with nothing
    /// coloured is left out.
    pub fn of_map(
        &self,
        map: &crate::schema::Map,
        old: &BTreeMap<String, String>,
        new: &BTreeMap<String, String>,
    ) -> BTreeMap<String, LineColours> {
        let diffs = map
            .diffs
            .iter()
            .map(|(path, diff)| (path.as_str(), drawn(diff)));
        let shown = map
            .call_graph
            .functions
            .iter()
            .filter(|f| f.lines.is_some())
            .map(|f| {
                (
                    f.path.as_str(),
                    (BTreeSet::new(), (f.start..=f.end).collect()),
                )
            });
        diffs
            .chain(shown)
            .into_group_map()
            .into_iter()
            .filter_map(|(path, wanted)| {
                let was: BTreeSet<u64> = wanted.iter().flat_map(|(was, _)| was).copied().collect();
                let now: BTreeSet<u64> = wanted.iter().flat_map(|(_, now)| now).copied().collect();
                let lines = LineColours {
                    old: self.kept(path, old.get(path), &was),
                    new: self.kept(path, new.get(path), &now),
                };
                (lines != LineColours::default()).then(|| (path.to_owned(), lines))
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/colour.rs"]
mod tests;
