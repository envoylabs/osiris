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
    // Mutable by interface: `std::fmt::Display::fmt` hands its
    // implementer the formatter through `&mut`.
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
/// runs, when the command is one plain command.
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
/// a commit message that holds a command runs nothing. A line with a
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
///
/// Each character is read by [`step`] from the [`Mode`] the one before
/// it left, into at most two [`Mark`]s; the marks, split at each end of
/// a command and then at each end of a word, are the words.
fn commands_read(line: &str, reading: Reading) -> Result<Vec<Vec<String>>, Unreadable> {
    let chars: Vec<char> = line.chars().collect();
    let start: Result<Read, Unreadable> = Ok((0, Mode::Between, [None, None]));
    let read = std::iter::successors(Some(start), |before| {
        let (at, mode, _) = before.as_ref().ok()?;
        let c = *chars.get(*at)?;
        Some(step(*mode, c, reading).map(|(mode, marks)| (at + 1, mode, marks)))
    })
    .collect::<Result<Vec<Read>, Unreadable>>()?;
    let last = read.last().map_or(Mode::Between, |(_, mode, _)| *mode);
    if last.is_open() {
        return Err(Unreadable::Unclosed);
    }
    let marks: Vec<Mark> = read
        .iter()
        .flat_map(|(_, _, marks)| marks.iter().flatten().copied())
        .collect();
    let word = |marks: &[Mark]| -> String {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Char(c) => Some(*c),
                _ => None,
            })
            .collect()
    };
    Ok(marks
        .split(|m| *m == Mark::EndCommand)
        .map(|command| {
            command
                .split(|m| *m == Mark::EndWord)
                .filter(|marks| !marks.is_empty())
                .map(word)
                .collect()
        })
        .collect())
}

/// A character read: where the next is, the mode it left, and its marks.
type Read = (usize, Mode, [Option<Mark>; 2]);

/// Where a reader stands between two characters of a command line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Between words, outside quotes.
    Between,
    /// In a word, outside quotes.
    InWord,
    /// After a backslash outside quotes; `in_word` where a word was
    /// being read before it.
    Escaped { in_word: bool },
    /// Inside single quotes.
    Single,
    /// Inside double quotes.
    Double,
    /// After a backslash inside double quotes.
    DoubleEscaped,
    /// In a comment, which runs to the end of its line.
    Comment,
}

impl Mode {
    /// Whether a line that ends here leaves a quote or a backslash open.
    fn is_open(self) -> bool {
        matches!(
            self,
            Mode::Escaped { .. } | Mode::Single | Mode::Double | Mode::DoubleEscaped
        )
    }
}

/// What a character adds to what is read: a character of a word, the
/// start of a word that may hold none (`''`), the end of a word, the
/// end of a command.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Char(char),
    Open,
    EndWord,
    EndCommand,
}

/// The mode the character `c` leaves from `mode`, and its marks; or why
/// a command line holding it is not read as `reading` reads one. A
/// shell still expands `$` and the backquote inside double quotes, so
/// read `Plain` either is refused there too unless a backslash stands
/// before it.
fn step(mode: Mode, c: char, reading: Reading) -> Result<(Mode, [Option<Mark>; 2]), Unreadable> {
    let plain = reading == Reading::Plain;
    let one = |mark: Mark| [Some(mark), None];
    let none = [None, None];
    let ends_command = [Some(Mark::EndWord), Some(Mark::EndCommand)];
    Ok(match mode {
        Mode::Between | Mode::InWord => match c {
            ' ' | '\t' => (Mode::Between, one(Mark::EndWord)),
            '\n' | '\r' if plain => return Err(Unreadable::LineBreak),
            '\n' | '\r' => (Mode::Between, ends_command),
            '#' if mode == Mode::Between && plain => return Err(Unreadable::Comment),
            '#' if mode == Mode::Between => (Mode::Comment, ends_command),
            '$' | '`' if plain => return Err(Unreadable::Substitution),
            c if OPERATORS.contains(&c) && plain => return Err(Unreadable::Operator(c)),
            c if OPERATORS.contains(&c) => (Mode::Between, ends_command),
            '\\' => {
                let in_word = mode == Mode::InWord;
                (Mode::Escaped { in_word }, none)
            }
            '\'' => (Mode::Single, one(Mark::Open)),
            '"' => (Mode::Double, one(Mark::Open)),
            c => (Mode::InWord, one(Mark::Char(c))),
        },
        // A backslash before a line break joins two lines.
        Mode::Escaped { .. } if matches!(c, '\n' | '\r') && plain => {
            return Err(Unreadable::LineBreak);
        }
        Mode::Escaped { in_word: true } if matches!(c, '\n' | '\r') => (Mode::InWord, none),
        Mode::Escaped { in_word: false } if matches!(c, '\n' | '\r') => (Mode::Between, none),
        Mode::Escaped { .. } => (Mode::InWord, one(Mark::Char(c))),
        Mode::Single => match c {
            '\'' => (Mode::InWord, none),
            c => (Mode::Single, one(Mark::Char(c))),
        },
        Mode::Double => match c {
            '"' => (Mode::InWord, none),
            '$' | '`' if plain => return Err(Unreadable::Substitution),
            '\\' => (Mode::DoubleEscaped, none),
            c => (Mode::Double, one(Mark::Char(c))),
        },
        Mode::DoubleEscaped => match c {
            c if ESCAPED_IN_DOUBLE.contains(&c) => (Mode::Double, one(Mark::Char(c))),
            // A backslash before a line break joins two lines.
            '\n' => (Mode::Double, none),
            c => (Mode::Double, [Some(Mark::Char('\\')), Some(Mark::Char(c))]),
        },
        Mode::Comment => match c {
            '\n' | '\r' => (Mode::Between, none),
            _ => (Mode::Comment, none),
        },
    })
}

/// The name a word sets, when the word has the form of a shell
/// assignment (`NAME=value`). The reader has taken the quotes off by
/// now, so a quoted word of this form is refused too: it would be the
/// name of a program no role is allowed.
fn assigned(word: &str) -> Option<&str> {
    let (name, _) = word.split_once('=')?;
    let first = name.chars().next()?;
    ((first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .skip(1)
            .all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then_some(name)
}

#[cfg(test)]
#[path = "tests/shell.rs"]
mod tests;
