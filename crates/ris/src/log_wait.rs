//! The one way a ris process waits for another to write the log: block
//! until the log's head has moved past a given point, or a deadline
//! passes. What a caller does once the log has moved is the caller's;
//! how ris learns that it moved is this module's alone, so that a
//! timer here can give way to an event from the operating system
//! without any caller changing.
//!
//! The head is read again when the system says the store's directory
//! has changed, which a process that appends to the log makes it do
//! ([`crate::wake::log_moved`]), and at least every
//! [`crate::wake::SAFETY`] ([`crate::wake`]): one indexed read of the
//! store each time.

use std::time::Instant;

use crate::project::{CliError, Project};

/// How a wait for the log ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// The log's head is now this many events, past the point waited on.
    To(u64),
    /// The deadline passed with the head still at the point waited on.
    Deadline,
}

/// Block until the log of `p` holds more than `seen` events, or until
/// `deadline` passes; with no deadline, until the log moves. A head
/// already past `seen` returns at once, without waiting.
pub fn past(p: &Project, seen: u64, deadline: Option<Instant>) -> Result<Moved, CliError> {
    let moved = crate::wake::until(&crate::wake::paths(p), deadline, || head_past(p, seen))?;
    Ok(moved.map_or(Moved::Deadline, Moved::To))
}

/// Block until the log of `p` holds more than `seen` events or
/// [`crate::wake::SAFETY`] has passed: the wait between two looks of a
/// process that looks again either way.
pub fn a_while(p: &Project, seen: u64) -> Result<Moved, CliError> {
    past(p, seen, Some(Instant::now() + crate::wake::SAFETY))
}

/// Block until the log of `p` holds more than `seen` events, however
/// long that takes, and return its head: [`past`] with no deadline.
pub fn until_past(p: &Project, seen: u64) -> Result<u64, CliError> {
    match past(p, seen, None)? {
        Moved::To(head) => Ok(head),
        Moved::Deadline => unreachable!("a wait with no deadline ends only when the log has moved"),
    }
}

/// The log's head when it is past `seen`; nothing while it is not.
fn head_past(p: &Project, seen: u64) -> Result<Option<u64>, CliError> {
    let (head, _) = p.head()?;
    Ok((head > seen).then_some(head))
}

#[cfg(test)]
#[path = "tests/log_wait.rs"]
mod tests;
