//! The one way a ris process waits for another to write the log: block
//! until the log's head has moved past a given point, or a deadline
//! passes. What a caller does once the log has moved is the caller's;
//! how ris learns that it moved is this module's alone, so that a
//! timer here can give way to an event from the operating system
//! without any caller changing.
//!
//! Today the head is read again on a timer: one indexed read of the
//! store, every [`LOOK_EVERY`].

use std::time::{Duration, Instant};

use crate::project::{CliError, Project};

/// How often the head is read again while nothing has moved it.
pub const LOOK_EVERY: Duration = Duration::from_millis(250);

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
    loop {
        let (head, _) = p.head()?;
        if head > seen {
            return Ok(Moved::To(head));
        }
        let pause = match deadline {
            None => LOOK_EVERY,
            Some(at) => match at.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => left.min(LOOK_EVERY),
                _ => return Ok(Moved::Deadline),
            },
        };
        std::thread::sleep(pause);
    }
}

/// Block until the log of `p` holds more than `seen` events, however
/// long that takes, and return its head: [`past`] with no deadline.
pub fn until_past(p: &Project, seen: u64) -> Result<u64, CliError> {
    loop {
        if let Moved::To(head) = past(p, seen, None)? {
            return Ok(head);
        }
    }
}

#[cfg(test)]
#[path = "tests/log_wait.rs"]
mod tests;
