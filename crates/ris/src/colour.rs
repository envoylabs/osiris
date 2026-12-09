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
use std::sync::LazyLock;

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

/// Every syntax definition: syntect's own and those two-face adds.
static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// The scopes that make a span one kind, the first that matches
/// standing. A scope is matched by its leading atoms, as editors'
/// colour schemes match them.
static KINDS: LazyLock<Vec<(Scope, Option<TokenKind>)>> = LazyLock::new(|| {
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
});

/// The syntax definition for a file, from its name: by the whole name
/// (`Makefile`), then by what follows its last dot, as the library
/// finds one for a file. `None` when it knows neither.
fn syntax_of(path: &str) -> Option<&'static SyntaxReference> {
    let name = path.rsplit('/').next().unwrap_or(path);
    SYNTAXES.find_syntax_by_extension(name).or_else(|| {
        let (_, extension) = name.rsplit_once('.')?;
        SYNTAXES.find_syntax_by_extension(extension)
    })
}

/// Whether a file's name is one a syntax definition is found for.
pub fn known(path: &str) -> bool {
    syntax_of(path).is_some()
}

/// What the innermost scope that says anything makes a span: the scopes
/// are read from the innermost out, so a keyword inside a string's
/// interpolation is a keyword, and the sign that opens a string, which
/// says nothing itself, is the string's.
fn kind_of(scopes: &[Scope]) -> Option<TokenKind> {
    scopes.iter().rev().find_map(|scope| {
        KINDS
            .iter()
            .find(|(prefix, _)| prefix.is_prefix_of(*scope))
            .map(|(_, kind)| *kind)
    })?
}

/// The length of `text` in UTF-16 code units.
fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// One line's spans: `cuts` are the byte offsets where its scopes
/// change, each with the kind that holds from there, in order. Spans of
/// one kind that touch are one span, and white space alone is no span.
fn spans(line: &str, cuts: &[(usize, Option<TokenKind>)]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (i, (from, kind)) in cuts.iter().enumerate() {
        let to = cuts.get(i + 1).map_or(line.len(), |(next, _)| *next);
        let (Some(kind), Some(text)) = (kind, line.get(*from..to)) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let start = units(&line[..*from]);
        let end = start + units(text);
        match out.last_mut() {
            Some(last) if last.1 == start && last.2 == *kind => last.1 = end,
            _ => out.push((start, end, *kind)),
        }
    }
    out
}

/// The coloured spans of each line of a file, in order: one entry a
/// line, empty for a line with nothing coloured. `None` when no syntax
/// definition is found for the file's name. A file the definition
/// cannot read to its end is coloured as far as it was read.
pub fn tokens(path: &str, text: &str) -> Option<Vec<Vec<Span>>> {
    let mut state = ParseState::new(syntax_of(path)?);
    let mut stack = ScopeStack::new();
    let mut out = Vec::new();
    let mut readable = true;
    for line in text.split_inclusive('\n') {
        let ops = if readable {
            state.parse_line(line, &SYNTAXES).unwrap_or_else(|_| {
                readable = false;
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let shown = line.trim_end_matches(['\n', '\r']);
        let mut cuts = vec![(0, kind_of(stack.as_slice()))];
        for (at, op) in &ops {
            if stack.apply(op).is_err() {
                readable = false;
                break;
            }
            cuts.push(((*at).min(shown.len()), kind_of(stack.as_slice())));
        }
        out.push(if readable {
            spans(shown, &cuts)
        } else {
            Vec::new()
        });
    }
    Some(out)
}

/// The lines of a unified diff the page draws, as line numbers in the
/// old file (the removed lines) and in the new (the added and the
/// unchanged).
pub fn drawn(diff: &str) -> (BTreeSet<u64>, BTreeSet<u64>) {
    let (mut old, mut new) = (BTreeSet::new(), BTreeSet::new());
    let (mut was, mut now, mut in_hunk) = (0, 0, false);
    for line in diff.lines() {
        if let Some((a, b)) = hunk_start(line) {
            (was, now, in_hunk) = (a, b, true);
            continue;
        }
        if !in_hunk {
            continue;
        }
        match line.as_bytes().first() {
            Some(b'+') => {
                new.insert(now);
                now += 1;
            }
            Some(b'-') => {
                old.insert(was);
                was += 1;
            }
            // Git's remark that a file does not end in a newline.
            Some(b'\\') => {}
            _ => {
                new.insert(now);
                was += 1;
                now += 1;
            }
        }
    }
    (old, new)
}

/// The first old and new line numbers a hunk's header names
/// (`@@ -3,7 +3,9 @@`), or `None` for any other line.
fn hunk_start(line: &str) -> Option<(u64, u64)> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let first = |part: &str| part.split(',').next()?.parse::<u64>().ok();
    let old = first(parts.next()?)?;
    let new = first(parts.next()?.strip_prefix('+')?)?;
    Some((old, new))
}

/// Of a file's `text`, the coloured spans of the lines numbered in
/// `wanted`, leaving out lines with nothing coloured; empty when no
/// line is wanted, there is no text, or no syntax definition is found.
fn kept(path: &str, text: Option<&String>, wanted: &BTreeSet<u64>) -> BTreeMap<u64, Vec<Span>> {
    let Some(lines) = text
        .filter(|_| !wanted.is_empty())
        .and_then(|t| tokens(path, t))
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
/// lines, and the lines of each function the calls view shows in full.
/// `old` and `new` hold the whole text of the files at the range's base
/// and at its tip, by path. A file with nothing coloured is left out.
pub fn of_map(
    map: &crate::schema::Map,
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
) -> BTreeMap<String, LineColours> {
    let mut wanted: BTreeMap<&str, (BTreeSet<u64>, BTreeSet<u64>)> = BTreeMap::new();
    for (path, diff) in &map.diffs {
        wanted.insert(path, drawn(diff));
    }
    for f in map
        .call_graph
        .functions
        .iter()
        .filter(|f| f.lines.is_some())
    {
        wanted.entry(&f.path).or_default().1.extend(f.start..=f.end);
    }
    wanted
        .into_iter()
        .filter_map(|(path, (was, now))| {
            let lines = LineColours {
                old: kept(path, old.get(path), &was),
                new: kept(path, new.get(path), &now),
            };
            (lines != LineColours::default()).then(|| (path.to_owned(), lines))
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/colour.rs"]
mod tests;
