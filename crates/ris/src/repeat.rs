//! A step run again and again until it says to stop: the one statement
//! of the loop whose number of passes is the outside's to say (a wait for
//! the log to move, a prompt asked again, a line of merges that empties).
//! Each pass is given what the pass before left, so nothing is changed in
//! place between them.

use std::ops::ControlFlow::{self, Break, Continue};

/// Run `step` from `start`, each step given what the one before left,
/// until one breaks: what it broke with.
pub fn until_break<S, R>(start: S, step: impl Fn(S) -> ControlFlow<R, S>) -> R {
    match std::iter::repeat(()).try_fold(start, |state, ()| step(state)) {
        Break(ended) => ended,
        Continue(_) => unreachable!("an endless run of steps ends only by a break"),
    }
}

/// [`until_break`] for a step that can fail: the first failure ends the
/// steps and is given back.
pub fn try_until_break<S, R, E>(
    start: S,
    step: impl Fn(S) -> Result<ControlFlow<R, S>, E>,
) -> Result<R, E> {
    until_break(start, |state| match step(state) {
        Ok(Continue(next)) => Continue(next),
        Ok(Break(ended)) => Break(Ok(ended)),
        Err(e) => Break(Err(e)),
    })
}

#[cfg(test)]
#[path = "tests/repeat.rs"]
mod tests;
