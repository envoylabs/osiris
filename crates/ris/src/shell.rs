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

/// The shells a command may be wrapped in, by name or by path.
pub const SHELLS: &[&str] = &["bash", "sh", "zsh"];

/// The flags that give one of `SHELLS` the command it runs.
pub const SHELL_COMMAND_FLAGS: &[&str] = &["-c", "-lc"];

/// How a command line is read: `Plain` refuses anything a shell would
/// do more with than run one program (`words`); `Line` reads every
/// command of a line, ends a command at an operator, a line break or a
/// comment, and keeps a `$` or a backquote as the character it is
/// (`commands`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Plain,
    Line,
}

/// The words of `command` as a shell would pass them to the program it
/// names, when the command is one plain command.
pub fn words(command: &str) -> Result<Vec<String>, Unreadable> {
    let out: Vec<String> = commands_read(command, Reading::Plain)?
        .into_iter()
        .flatten()
        .collect();
    match out.first() {
        None => Err(Unreadable::Empty),
        Some(first) => match assigned(first) {
            Some(name) => Err(Unreadable::Assignment(name.to_owned())),
            None => Ok(out),
        },
    }
}

/// Every command a command `line` runs, as the words of each, in order:
/// the line split at each operator, line break and comment outside
/// quotes, with the variables set in front of a command left off, and a
/// command that wraps another in a shell (`bash -lc '...'`) read as the
/// commands inside it. A quoted word is one word, whatever it holds, so
/// a commit message that names a command runs nothing. A line with a
/// quote left open runs nothing, and gives none. It runs and expands
/// nothing: a `$` is kept as it is written.
pub fn commands(line: &str) -> Vec<Vec<String>> {
    commands_read(line, Reading::Line)
        .unwrap_or_default()
        .into_iter()
        .map(|words| {
            words
                .into_iter()
                .skip_while(|w| assigned(w).is_some())
                .collect::<Vec<String>>()
        })
        .flat_map(|words| match wrapped(&words) {
            Some(inner) => commands(inner),
            None => vec![words],
        })
        .filter(|words| !words.is_empty())
        .collect()
}

/// The command a `line` wraps in a shell, where the line is that one
/// command alone (`bash -lc 'ris inbox'` gives `ris inbox`), read with
/// the quote rules of `commands` and with `$` kept as it is written.
/// `None` for any other line: no shell, another flag, more than one
/// word after the flag, a second command, or a quote left open.
pub fn unwrapped(line: &str) -> Option<String> {
    let read: Vec<Vec<String>> = commands_read(line, Reading::Line)
        .ok()?
        .into_iter()
        .filter(|words| !words.is_empty())
        .collect();
    let [words] = &read[..] else {
        return None;
    };
    wrapped(words).map(str::to_owned)
}

/// The command inside a shell wrapper: `words` being one of `SHELLS`, a
/// flag that gives it a command, and the command as one word.
pub fn wrapped(words: &[String]) -> Option<&str> {
    let [program, flag, inner] = words else {
        return None;
    };
    let name = std::path::Path::new(program).file_name()?.to_str()?;
    (SHELLS.contains(&name) && SHELL_COMMAND_FLAGS.contains(&flag.as_str()))
        .then_some(inner.as_str())
}

/// The commands of `line` as `reading` reads it, each its words. Read
/// `Plain`, the first thing that ends a command is refused, so there is
/// one command at most.
fn commands_read(line: &str, reading: Reading) -> Result<Vec<Vec<String>>, Unreadable> {
    let plain = reading == Reading::Plain;
    let mut out: Vec<Vec<String>> = vec![Vec::new()];
    // The word being read; `None` between words, so that `''` is a word.
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    // Ends the word being read, and then the command, where `end` says.
    let mut close = |word: &mut Option<String>, end: bool| {
        let current = out
            .last_mut()
            .expect("there is always a command being read");
        current.extend(word.take());
        if end {
            out.push(Vec::new());
        }
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => close(&mut word, false),
            '\n' | '\r' if plain => return Err(Unreadable::LineBreak),
            '\n' | '\r' => close(&mut word, true),
            '#' if word.is_none() && plain => return Err(Unreadable::Comment),
            // A comment runs to the end of its line.
            '#' if word.is_none() => {
                close(&mut word, true);
                chars.by_ref().find(|c| matches!(c, '\n' | '\r'));
            }
            '$' | '`' if plain => return Err(Unreadable::Substitution),
            c if OPERATORS.contains(&c) && plain => return Err(Unreadable::Operator(c)),
            c if OPERATORS.contains(&c) => close(&mut word, true),
            '\\' => match chars.next() {
                // A backslash before a line break joins two lines.
                Some('\n' | '\r') if plain => return Err(Unreadable::LineBreak),
                Some('\n' | '\r') => {}
                Some(next) => word.get_or_insert_default().push(next),
                None => return Err(Unreadable::Unclosed),
            },
            '\'' => single_quoted(&mut chars, word.get_or_insert_default())?,
            '"' => double_quoted(&mut chars, word.get_or_insert_default(), reading)?,
            c => word.get_or_insert_default().push(c),
        }
    }
    close(&mut word, false);
    Ok(out)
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
/// expands `$` and the backquote here, so read `Plain` either is refused
/// unless a backslash stands before it.
fn double_quoted(
    chars: &mut std::str::Chars,
    word: &mut String,
    reading: Reading,
) -> Result<(), Unreadable> {
    while let Some(c) = chars.next() {
        match c {
            '"' => return Ok(()),
            '$' | '`' if reading == Reading::Plain => return Err(Unreadable::Substitution),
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
