//! A shell command read as the words a shell would run, or refused.
//!
//! The hook that holds a seat to its role's commands (`crate::hook`) is
//! given a command as one string. This reads it only as far as telling a
//! plain command (a program and its arguments) from anything a shell
//! would do more with, and it has no effect: it runs nothing and expands
//! nothing.
//!
//! It splits the command into words, honouring single quotes, double
//! quotes and backslashes, and refuses everything else a shell acts on
//! (D-169): an operator or a redirection outside quotes, a substitution
//! or a variable anywhere a shell would expand it, a variable set in
//! front of the command, a comment, and a line break outside quotes. A
//! commit message of the form `type(scope): summary` has brackets and
//! line breaks inside a quoted argument, which is why the reader must
//! know what is inside quotes.
//!
//! Characters a shell expands into more arguments only (`*`, `?`, `~`,
//! braces) are kept as they are written: they change what a program is
//! given, never which program runs.

/// Why a command is not read as a plain command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Nothing to run.
    Empty,
    /// An operator or a redirection outside quotes: the character.
    Operator(char),
    /// A `$` or a backquote where a shell expands it.
    Substitution,
    /// A variable set in front of the command: its name.
    Assignment(String),
    /// A `#` that starts a comment.
    Comment,
    /// A line break outside quotes.
    LineBreak,
    /// A quote that is never closed, or a backslash with nothing after it.
    Unclosed,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "it is empty"),
            Self::Operator(c) => write!(
                f,
                "it has `{c}` outside quotes: run one plain command at a time, \
                 with no pipe, redirection or second command"
            ),
            Self::Substitution => write!(
                f,
                "it has a `$` or a backquote a shell would expand: write the value out, \
                 or put it in single quotes"
            ),
            Self::Assignment(name) => {
                write!(f, "it sets {name} in front of the command")
            }
            Self::Comment => write!(f, "it has a `#` outside quotes, which starts a comment"),
            Self::LineBreak => write!(f, "it has a line break outside quotes"),
            Self::Unclosed => write!(f, "a quote or a backslash in it is left open"),
        }
    }
}

/// What a shell acts on outside quotes, besides quotes, backslashes,
/// `$`, the backquote and blanks: operators, redirections and grouping.
const OPERATORS: &[char] = &['|', '&', ';', '<', '>', '(', ')'];

/// What a backslash escapes inside double quotes; before anything else
/// it stands for itself.
const ESCAPED_IN_DOUBLE: &[char] = &['$', '`', '"', '\\'];

/// The words of `command` as a shell would pass them to the program it
/// names, when the command is one plain command.
pub fn words(command: &str) -> Result<Vec<String>, Unreadable> {
    let mut out = Vec::new();
    // The word being read; `None` between words, so that `''` is a word.
    let mut word: Option<String> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => out.extend(word.take()),
            '\n' | '\r' => return Err(Unreadable::LineBreak),
            '#' if word.is_none() => return Err(Unreadable::Comment),
            '$' | '`' => return Err(Unreadable::Substitution),
            c if OPERATORS.contains(&c) => return Err(Unreadable::Operator(c)),
            '\\' => match chars.next() {
                // A backslash before a line break joins two lines.
                Some('\n' | '\r') => return Err(Unreadable::LineBreak),
                Some(next) => word.get_or_insert_default().push(next),
                None => return Err(Unreadable::Unclosed),
            },
            '\'' => single_quoted(&mut chars, word.get_or_insert_default())?,
            '"' => double_quoted(&mut chars, word.get_or_insert_default())?,
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    match out.first() {
        None => Err(Unreadable::Empty),
        Some(first) => match assigned(first) {
            Some(name) => Err(Unreadable::Assignment(name.to_owned())),
            None => Ok(out),
        },
    }
}

/// The rest of a single-quoted stretch, onto `word`: every character as
/// it is, up to the closing quote.
fn single_quoted(chars: &mut std::str::Chars, word: &mut String) -> Result<(), Unreadable> {
    for c in chars {
        if c == '\'' {
            return Ok(());
        }
        word.push(c);
    }
    Err(Unreadable::Unclosed)
}

/// The rest of a double-quoted stretch, onto `word`. A shell still
/// expands `$` and the backquote here, so either is refused unless a
/// backslash stands before it.
fn double_quoted(chars: &mut std::str::Chars, word: &mut String) -> Result<(), Unreadable> {
    while let Some(c) = chars.next() {
        match c {
            '"' => return Ok(()),
            '$' | '`' => return Err(Unreadable::Substitution),
            '\\' => match chars.next() {
                Some(next) if ESCAPED_IN_DOUBLE.contains(&next) => word.push(next),
                // A backslash before a line break joins two lines.
                Some('\n') => {}
                Some(next) => {
                    word.push('\\');
                    word.push(next);
                }
                None => return Err(Unreadable::Unclosed),
            },
            c => word.push(c),
        }
    }
    Err(Unreadable::Unclosed)
}

/// The name a word sets, when the word has the form of a shell
/// assignment (`NAME=value`). The reader has taken the quotes off by
/// now, so a quoted word of this form is refused too: it would name a
/// program no role is allowed.
fn assigned(word: &str) -> Option<&str> {
    let (name, _) = word.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    ((first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then_some(name)
}

#[cfg(test)]
#[path = "tests/shell.rs"]
mod tests;
