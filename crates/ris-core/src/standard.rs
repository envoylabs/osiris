//! What a program can check of how a decision put to the person is
//! written. The whole standard, with its procedure and its examples, is
//! the skill named [`SKILL`]; the points here are the part of it that
//! needs no judgement. Each is stated once, in [`Point::said`]: the
//! refusal of a decision that fails one gives those words, and a test
//! holds the skill's checklist to them.
//!
//! A decision is held to the points where a seat writes it for the
//! person: a substantive decision as it is raised, a case as it is
//! attached, and both as a decision sent back is written again. What
//! the person writes for themselves is not held to them, nor is a
//! mechanical decision, which is taken as it is raised.

use serde::{Deserialize, Serialize};

use crate::event::key;
use crate::ids::{DecisionId, ItemId, named_in};

/// The skill that says how a decision is written, as `ris skill` calls
/// it.
pub const SKILL: &str = "osiris-decide";

/// One point of the standard that a program checks.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Point {
    OneSentence,
    OneQuestion,
    NoId,
    NoPath,
    NoCodeName,
    Today,
    EveryOption,
}

impl Point {
    pub const ALL: &[Point] = &[
        Self::OneSentence,
        Self::OneQuestion,
        Self::NoId,
        Self::NoPath,
        Self::NoCodeName,
        Self::Today,
        Self::EveryOption,
    ];

    /// The point, as the skill's checklist states it and as a refusal
    /// gives it.
    pub fn said(self) -> &'static str {
        match self {
            Self::OneSentence => "the question is one sentence",
            Self::OneQuestion => "the question has one question mark at most",
            Self::NoId => "the question and the options cite no item and no decision by its id",
            Self::NoPath => "the question and the options hold no path of a file",
            Self::NoCodeName => "the question and the options hold no name from the code",
            Self::Today => "the summary of the case says what happens today, in that word",
            Self::EveryOption => "every option has a point for it or a point against it",
        }
    }
}

/// One point of the standard that only a reader checks: what a decision
/// can pass a program on and still fail the person on. An auditor reads
/// each queued decision against these and records the ones it fails.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderPoint {
    FactsChecked,
    AnsweredAlone,
    OptionsSeen,
    CommandsNamed,
    SummaryWalks,
    OneThing,
}

impl ReaderPoint {
    pub const ALL: &[ReaderPoint] = &[
        Self::FactsChecked,
        Self::AnsweredAlone,
        Self::OptionsSeen,
        Self::CommandsNamed,
        Self::SummaryWalks,
        Self::OneThing,
    ];

    /// The point's name, as a command takes it and as a record gives it
    /// with `_` for `-`.
    pub fn name(self) -> &'static str {
        match self {
            Self::FactsChecked => "facts-checked",
            Self::AnsweredAlone => "answered-alone",
            Self::OptionsSeen => "options-seen",
            Self::CommandsNamed => "commands-named",
            Self::SummaryWalks => "summary-walks",
            Self::OneThing => "one-thing",
        }
    }

    /// The point, as the skill's checklist states it.
    pub fn said(self) -> &'static str {
        match self {
            Self::FactsChecked => {
                "Every fact in the case was checked, and the case says where: each is in the \
                 list of facts under the summary, with a check that bears it out, and none is \
                 marked not checked that its raiser could have checked."
            }
            Self::AnsweredAlone => {
                "The question can be answered by someone who has read nothing else."
            }
            Self::OptionsSeen => {
                "Each option says what the person will see happen, and which one is what \
                 happens today."
            }
            Self::CommandsNamed => {
                "Every command and flag an option adds or changes is given as typed, and no \
                 word like form, mechanism or shape stands for it."
            }
            Self::SummaryWalks => {
                "The summary opens with what happened and what is asked, and walks through \
                 today and then each option from what is typed."
            }
            Self::OneThing => "It asks one thing.",
        }
    }
}

impl std::str::FromStr for ReaderPoint {
    type Err = String;

    /// The point `name` names; the refusal of any other word lists each
    /// name with what it says.
    fn from_str(name: &str) -> Result<Self, String> {
        Self::ALL
            .iter()
            .copied()
            .find(|point| point.name() == name)
            .ok_or_else(|| {
                let each = Self::ALL
                    .iter()
                    .map(|point| format!("  {}: {}", point.name(), point.said()))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "no point of the checklist is called so; the points a reader checks:\n{each}"
                )
            })
    }
}

/// A point a decision fails, and the field that fails it, called as the
/// text fields of a decision are: `question`, `option.1`, `summary`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub field: String,
    pub point: Point,
}

/// The points a decision's question and options fail, the question's
/// first and then each option's in turn.
pub fn wording(question: &str, options: &[&str]) -> Vec<Fault> {
    let of_question = [
        (Point::OneSentence, sentences(question) > 1),
        (Point::OneQuestion, question.matches('?').count() > 1),
    ]
    .into_iter()
    .filter(|(_, failed)| *failed)
    .map(|(point, _)| point)
    .chain(names(question))
    .map(|point| Fault {
        field: "question".to_owned(),
        point,
    });
    let of_options = options.iter().enumerate().flat_map(|(n, option)| {
        names(option).map(move |point| Fault {
            field: key::option(n),
            point,
        })
    });
    of_question.chain(of_options).collect()
}

/// The points a decision's case fails: its summary, and `points`, the
/// number of points for or against that each option has, in order.
pub fn case(summary: &str, points: &[usize]) -> Vec<Fault> {
    let today = (!says_today(summary)).then(|| Fault {
        field: "summary".to_owned(),
        point: Point::Today,
    });
    today
        .into_iter()
        .chain(unpointed(points).map(|n| Fault {
            field: key::option(n),
            point: Point::EveryOption,
        }))
        .collect()
}

/// The options with no point for or against, from the number each has.
pub fn unpointed(points: &[usize]) -> impl Iterator<Item = usize> + '_ {
    points
        .iter()
        .enumerate()
        .filter(|(_, count)| **count == 0)
        .map(|(n, _)| n)
}

/// The points about names that `text` fails: an id, a path, a name from
/// the code.
fn names(text: &str) -> impl Iterator<Item = Point> {
    [
        (Point::NoId, holds_id(text)),
        (Point::NoPath, words(text).any(is_path)),
        (Point::NoCodeName, text.split_whitespace().any(is_code_name)),
    ]
    .into_iter()
    .filter(|(_, failed)| *failed)
    .map(|(point, _)| point)
}

/// How many sentences `question` is: one, and one more for each full
/// stop, question mark or exclamation mark with white space and more
/// text after it. An abbreviation written with a full stop and a space
/// after it counts as an end, so a question is written without one.
fn sentences(question: &str) -> usize {
    let question = question.trim();
    1 + question
        .char_indices()
        .filter(|(at, c)| {
            matches!(c, '.' | '?' | '!')
                && question[at + c.len_utf8()..].starts_with(char::is_whitespace)
        })
        .count()
}

/// Whether `text` holds an item's id or a decision's, written as `ris`
/// prints it.
fn holds_id(text: &str) -> bool {
    named_in::<ItemId>(text).next().is_some() || named_in::<DecisionId>(text).next().is_some()
}

/// The words of `text`: what white space parts, without the quotes and
/// brackets around each and the punctuation that ends a clause after it.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().map(|word| {
        word.trim_start_matches(['(', '[', '"', '\'', '`'])
            .trim_end_matches([')', ']', '"', '\'', '`', ',', ';', ':', '?', '!', '.'])
    })
}

/// Whether `word` is a file's path: it has a slash and starts as a path
/// does, has two slashes, or ends in a name with an extension; or it is
/// a file's name with a line number after a colon. A pair of words
/// joined by a slash, as in "and/or", is no path, and nor is a word
/// with no letter in it, such as a date or a ratio.
fn is_path(word: &str) -> bool {
    let slashed = word.contains('/')
        && (word.starts_with(['.', '/', '~'])
            || word.matches('/').count() > 1
            || word
                .rsplit('/')
                .next()
                .is_some_and(|last| last.contains('.')));
    let at_line = word.rsplit_once(':').is_some_and(|(file, line)| {
        file.contains('.') && !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit())
    });
    word.contains(char::is_alphabetic) && (slashed || at_line)
}

/// Whether `word`, as white space parts it, is a name as code writes
/// one: it joins words with an underscore, holds `::`, or holds `()`. A
/// name in capitals and small letters with nothing between is not
/// counted, since the names of products are written so too.
fn is_code_name(word: &str) -> bool {
    let joined = word.split('_').collect::<Vec<_>>().windows(2).any(|pair| {
        pair[0].ends_with(|c: char| c.is_alphanumeric())
            && pair[1].starts_with(|c: char| c.is_alphanumeric())
    });
    joined || word.contains("::") || word.contains("()")
}

/// Whether `summary` holds the word "today", in capitals or small
/// letters.
fn says_today(summary: &str) -> bool {
    summary
        .split(|c: char| !c.is_alphabetic())
        .any(|word| word.eq_ignore_ascii_case("today"))
}

#[cfg(test)]
#[path = "tests/standard.rs"]
mod tests;
