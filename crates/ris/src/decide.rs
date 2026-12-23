//! `ris decide` with no decision named: the person's queue of open
//! substantive decisions, walked one per screen. Each screen is the
//! decision's case (what `ris eli5` shows) and then a prompt: a single
//! key picks an option, or `o` takes an answer that is none of them,
//! typed as a line; a line gives the rationale or Enter skips it, and
//! the walk moves to the next. Each decision is taken as it is
//! answered, so quitting keeps what was decided.
//!
//! In a terminal, keys are read in raw mode, so a key needs no Enter.
//! With stdin not a terminal (a script, a test), each prompt reads one
//! line and its first character is the key.

use std::io::{self, BufRead, IsTerminal, Write};

use crate::project::{Appended, CliError, Loaded, Project};
use crate::render::{self, Output};
use crate::schema;
use crate::style::Styling;
use ris_core::command::{Choice, Command};
use ris_core::ids::{Actor, DecisionId};
use ris_core::primitives::{DecisionClass, DecisionState};

/// The person's queue: every open substantive decision, oldest first,
/// whatever phase raised it.
pub fn queue(l: &Loaded) -> Vec<DecisionId> {
    l.state
        .decisions
        .values()
        .filter(|d| d.class == DecisionClass::Substantive && d.state == DecisionState::Open)
        .map(|d| d.id)
        .collect()
}

/// `ris decide --json` with no decision: the queue, each entry the
/// document `ris eli5 --json` gives for it, for an editor mode or a GUI
/// to show and answer with `ris decide D-n --choose k`.
pub fn queue_output(l: &Loaded) -> Output {
    let ids = queue(l);
    let queue = ids
        .iter()
        .map(|id| render::case(l, &l.state.decisions[id]))
        .collect();
    let text = if ids.is_empty() {
        "no open substantive decisions".to_owned()
    } else {
        ids.iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    Output::of(text, &schema::Decide::Queue { queue })
}

/// What a key does at the prompt.
#[derive(Debug, PartialEq, Eq)]
pub enum Key {
    Pick(usize),
    /// None of the options: the person's own answer, asked for as text.
    Own,
    Skip,
    Quit,
}

/// A key read at the prompt, for a decision with `options` options:
/// a digit naming one picks it, `o` answers with none of them, `s`
/// moves on without deciding, `q` quits. Anything else is not an answer
/// and is read past.
pub fn key(c: char, options: usize) -> Option<Key> {
    match c {
        'q' | 'Q' => Some(Key::Quit),
        's' | 'S' => Some(Key::Skip),
        'o' | 'O' => Some(Key::Own),
        _ => c
            .to_digit(10)
            .map(|n| n as usize)
            .filter(|n| *n < options)
            .map(Key::Pick),
    }
}

/// Where the walk's keys and rationale come from. Each read takes the
/// input and gives it back with what was read, so the input that has
/// moved on is a new value.
pub trait Input: Sized {
    /// The next key; `None` when input ends or the person interrupts.
    fn key(self) -> io::Result<(Self, Option<char>)>;
    /// A line of text, without its newline; empty when input ends.
    fn line(self) -> io::Result<(Self, String)>;
    /// Whether each decision gets a cleared screen.
    fn clears(&self) -> bool;
}

/// Lines from a reader, as stdin is when it is not a terminal: each
/// prompt takes one line, and a key is its first character.
pub struct Lines<R>(pub R);

impl<R: BufRead> Lines<R> {
    /// The next line as read, its newline kept; empty when input ends.
    // Mutable by interface: `std::io::BufRead::read_line` reads through
    // `&mut self` into a `&mut String`.
    fn read(mut self) -> io::Result<(Self, String)> {
        // Mutable by interface: `std::io::BufRead::read_line` fills the
        // buffer it is handed through `&mut String`.
        let mut s = String::new();
        self.0.read_line(&mut s)?;
        Ok((self, s))
    }
}

impl<R: BufRead> Input for Lines<R> {
    fn key(self) -> io::Result<(Self, Option<char>)> {
        let (next, s) = self.read()?;
        let key = (!s.is_empty()).then(|| s.trim().chars().next().unwrap_or(' '));
        Ok((next, key))
    }

    fn line(self) -> io::Result<(Self, String)> {
        let (next, s) = self.read()?;
        Ok((next, s.trim_end_matches(['\r', '\n']).to_owned()))
    }

    fn clears(&self) -> bool {
        false
    }
}

/// The terminal: a key is read in raw mode, so it needs no Enter; the
/// rationale is read as an ordinary line.
pub struct Terminal;

/// Raw mode for as long as it lives, so every way out restores the
/// terminal.
struct Raw;

impl Raw {
    fn on() -> io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        Ok(Raw)
    }
}

impl Drop for Raw {
    // Mutable by interface: `std::ops::Drop::drop` takes `&mut self`.
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

impl Input for Terminal {
    fn key(self) -> io::Result<(Self, Option<char>)> {
        use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, read};
        let _raw = Raw::on()?;
        loop {
            let Event::Key(k) = read()? else { continue };
            if k.kind != KeyEventKind::Press {
                continue;
            }
            match k.code {
                KeyCode::Char('c' | 'd') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok((self, None));
                }
                KeyCode::Esc => return Ok((self, None)),
                KeyCode::Char(c) => return Ok((self, Some(c))),
                _ => {}
            }
        }
    }

    fn line(self) -> io::Result<(Self, String)> {
        let (_, line) = Lines(io::stdin().lock()).line()?;
        Ok((self, line))
    }

    fn clears(&self) -> bool {
        true
    }
}

/// Walk the queue with input from the terminal, or from stdin's lines
/// when it is not one. Each case is written with `styling`.
pub fn walk_stdin(p: &Project, actor: &Actor, styling: Styling) -> Result<Output, CliError> {
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    walk_stdin_to(p, actor, &mut io::stdout(), styling).map(|(said, _)| said)
}

/// [`walk_stdin`], writing to `out`, with what the process has appended
/// once the walk ends, as [`walk`] gives it.
pub fn walk_stdin_to(
    p: &Project,
    actor: &Actor,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    styling: Styling,
) -> Result<(Output, Appended), CliError> {
    if io::stdin().is_terminal() {
        walk(p, actor, Terminal, out, styling)
    } else {
        walk(p, actor, Lines(io::stdin().lock()), out, styling)
    }
}

/// The prompt under a decision's case. It names every way to answer on
/// every screen, the person's own answer among them, since the options
/// offered are never the only answers.
pub fn prompt(id: DecisionId, options: usize) -> String {
    format!(
        "{id}: pick 0-{}, o for none of these (your own answer), s to skip, q to quit: ",
        options.saturating_sub(1).min(9)
    )
}

/// Walk the queue: for each decision still open when its turn comes,
/// its case, then the prompt; a pick is taken at once with the
/// rationale given, which may be empty. `o` asks for the person's own
/// answer as a line and records it as `ris decide D-n --other` does; an
/// empty line there returns to the prompt, deciding nothing. Returns
/// what was taken and what is still open, and what the process has
/// appended once the walk ends: the walk is where its command's writes
/// begin, so it starts from a process that has appended nothing. Each
/// case is written with `styling`.
pub fn walk<I: Input>(
    p: &Project,
    actor: &Actor,
    input: I,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    styling: Styling,
) -> Result<(Output, Appended), CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "the queue of substantive decisions is the person's to take".into(),
        ));
    }
    let ids = queue(&p.load()?);
    if ids.is_empty() {
        let none = Output::of(
            "no open substantive decisions",
            &schema::Decide::Walk {
                taken: Vec::new(),
                open: Vec::new(),
            },
        );
        return Ok((none, Appended::none()));
    }
    let walker = Walker { p, actor, styling };
    // The input, or none once the walk quits, what was taken, and what
    // the process has appended in taking it.
    let (_, taken, appended) = ids.iter().try_fold(
        (Some(input), Vec::new(), Appended::none()),
        |(input, taken, appended), id| match input {
            None => Ok((None, taken, appended)),
            Some(input) => {
                let first = id == &ids[0];
                let (input, answered) = screen(&walker, &appended, input, out, *id, first)?;
                Ok::<_, CliError>(match answered {
                    Some(appended) => (input, [taken, vec![*id]].concat(), appended),
                    None => (input, taken, appended),
                })
            }
        },
    )?;
    let open = queue(&p.load_after(&appended)?);
    let list = |ids: &[DecisionId]| {
        ids.iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let taken_text = if taken.is_empty() {
        "none".to_owned()
    } else {
        list(&taken)
    };
    let still_open = if open.is_empty() {
        String::new()
    } else {
        format!("\nstill open: {}\n  next: `ris decide` again", list(&open))
    };
    let text = format!("\ntaken: {taken_text}{still_open}");
    let said = Output::of(text, &schema::Decide::Walk { taken, open });
    Ok((said, appended))
}

/// What every screen of one walk shares: the project walked, who walks
/// it, and the styling its cases are written with.
struct Walker<'a> {
    p: &'a Project,
    actor: &'a Actor,
    styling: Styling,
}

/// One decision's screen in the walk: its case and then [`answer`], for
/// a decision still open when its turn comes; one taken by another
/// command since the walk began is passed over. `first` is whether it
/// is the walk's first, which needs no blank line above it. Gives back
/// the input, none if the walk quits, and, where the decision was
/// taken, what the process has appended with it, `appended` being what
/// it had before.
fn screen<I: Input>(
    walker: &Walker,
    appended: &Appended,
    input: I,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    id: DecisionId,
    first: bool,
) -> Result<(Option<I>, Option<Appended>), CliError> {
    let Walker { p, actor, styling } = *walker;
    let l = p.load_after(appended)?;
    let d = &l.state.decisions[&id];
    if d.state != DecisionState::Open {
        return Ok((Some(input), None));
    }
    if input.clears() {
        write!(out, "\x1b[2J\x1b[H")?;
    } else if !first {
        writeln!(out)?;
    }
    write!(out, "{}", render::eli5_case(&l, d, styling).0)?;
    writeln!(out)?;
    answer(p, appended, actor, input, out, id, d.options)
}

/// The prompt for decision `id` and its answer: a pick or an own answer
/// is taken with the rationale that follows, a skip moves on, and a quit
/// ends the walk. An own answer left empty asks again. Gives back the
/// input, none if the walk quits, and, where the decision was taken,
/// what the process has appended with it, `appended` being what it had
/// before.
fn answer<I: Input>(
    p: &Project,
    appended: &Appended,
    actor: &Actor,
    input: I,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    id: DecisionId,
    options: usize,
) -> Result<(Option<I>, Option<Appended>), CliError> {
    let (input, asked) = ask(input, out, id, options)?;
    let (chosen, picked) = match asked {
        Asked::Quit => return Ok((None, None)),
        Asked::Skip => return Ok((Some(input), None)),
        Asked::Pick(n) => (Choice::Option(n), format!("option {n}")),
        Asked::Own(own) => (
            Choice::Other(p.text("other", &own)?),
            "your own answer, recorded as a new option".to_owned(),
        ),
    };
    write!(out, "rationale (Enter skips): ")?;
    out.flush()?;
    let (input, rationale) = input.line()?;
    let rationale = p.text("rationale", &rationale)?;
    let (l, _, appended) = p.run(
        appended,
        &Command::Decide {
            decision: id,
            by: actor.clone(),
            chosen,
            rationale,
        },
    )?;
    let follow_up = render::taken_follow_up(
        &l,
        &l.state.decisions[&id],
        crate::status::follower_running(p, &l),
    );
    writeln!(out, "{id} taken: {picked}{follow_up}")?;
    Ok((Some(input), Some(appended)))
}

/// What the person answered at the prompt: a key, with the text of an
/// own answer, trimmed and never empty.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Pick(usize),
    Own(String),
    Skip,
    Quit,
}

/// The prompt for decision `id`, asked again for as long as an own
/// answer is left empty, and what was answered at last. The prompts
/// are a fold and not a call nested in the last, since how many there
/// are is the input's to say.
fn ask<I: Input>(
    input: I,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    id: DecisionId,
    options: usize,
) -> io::Result<(I, Asked)> {
    use std::ops::ControlFlow::{Break, Continue};
    let ended = std::iter::repeat(()).try_fold(input, |input, ()| {
        match ask_once(input, out, id, options) {
            Err(e) => Break(Err(e)),
            Ok((input, None)) => Continue(input),
            Ok((input, Some(asked))) => Break(Ok((input, asked))),
        }
    });
    match ended {
        Break(result) => result,
        Continue(_) => unreachable!("the prompts end only by a break"),
    }
}

/// The prompt once, with the key echoed: what was answered, or `None`
/// for an own answer left empty, which asks again.
fn ask_once<I: Input>(
    input: I,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    id: DecisionId,
    options: usize,
) -> io::Result<(I, Option<Asked>)> {
    write!(out, "{}", prompt(id, options))?;
    out.flush()?;
    let (input, key) = next_key(input, options)?;
    match key {
        Key::Quit => {
            writeln!(out)?;
            Ok((input, Some(Asked::Quit)))
        }
        Key::Skip => {
            writeln!(out, "s")?;
            Ok((input, Some(Asked::Skip)))
        }
        Key::Pick(n) => {
            writeln!(out, "{n}")?;
            Ok((input, Some(Asked::Pick(n))))
        }
        Key::Own => {
            write!(out, "o\nyour own answer (Enter goes back): ")?;
            out.flush()?;
            let (input, own) = input.line()?;
            let own = own.trim();
            Ok((input, (!own.is_empty()).then(|| Asked::Own(own.to_owned()))))
        }
    }
}

/// The next key that is an answer for a decision with `options`
/// options, reading past any that is not; a quit when input ends. The
/// reads are a fold and not a call nested in the last, since how many
/// keys are read past is the input's to say.
fn next_key<I: Input>(input: I, options: usize) -> io::Result<(I, Key)> {
    use std::ops::ControlFlow::{Break, Continue};
    let ended = std::iter::repeat(()).try_fold(input, |input, ()| match input.key() {
        Err(e) => Break(Err(e)),
        Ok((input, None)) => Break(Ok((input, Key::Quit))),
        Ok((input, Some(c))) => match key(c, options) {
            Some(k) => Break(Ok((input, k))),
            None => Continue(input),
        },
    });
    match ended {
        Break(result) => result,
        Continue(_) => unreachable!("the reads end only by a break"),
    }
}

#[cfg(test)]
#[path = "tests/decide.rs"]
mod tests;
