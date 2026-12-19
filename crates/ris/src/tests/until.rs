//! The one wait of the tests, and its deadline: look until a condition
//! holds, or fail saying what was waited for once the deadline has
//! passed. The library's unit tests take this file in as
//! `crate::until`, and the integration tests, another crate, take the
//! same file into their `common` module, so the deadline and the wait
//! are stated here alone.
//!
//! A condition a test looks at once can be false for a moment where it
//! has nothing to do with what the test checks. A lock a test releases
//! by closing its file, to stand for its holder's process ending, is
//! one such: another thread of the test binary that starts a process
//! hands the child a copy of every descriptor, the lock's among them,
//! which the child holds until it runs its program. Measured on macOS
//! with four threads starting `git` as the tests do, a lock let go was
//! found still held in about one round in 270, for up to about 1.3 ms,
//! and longer on a loaded machine. A test that checks that such a lock
//! is free waits for it here. A lock let go of by `crate::lock::let_go`,
//! which unlocks, is free at once, and a test of it does not wait.

use std::ops::ControlFlow;
use std::time::{Duration, Instant};

/// The longest a test waits for a condition that working code meets in
/// well under a second, or for a process it started to end. Seats run
/// their checks at the same time, each a full workspace test run, and on
/// a machine loaded that way a bound of seconds is passed by tests that
/// would have succeeded; this one is long enough that only a condition
/// that never holds, or a process that never ends, reaches it. It bounds
/// a hang and is no measure of speed. A wait ends as soon as its
/// condition holds.
pub(crate) const DEADLINE: Duration = Duration::from_secs(180);

/// How long a wait goes before it looks again: short, since a test that
/// runs `ris` waits here for each run to end.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Wait until `done` holds, or fail naming `what` once [`DEADLINE`] has
/// passed.
pub(crate) fn until(what: &str, done: impl FnMut() -> bool) {
    until_within(DEADLINE, done, || what.to_owned());
}

/// Wait until `found` gives something, and give it, or fail naming
/// `what` once [`DEADLINE`] has passed.
pub(crate) fn until_some<T>(what: &str, found: impl FnMut() -> Option<T>) -> T {
    first_within(DEADLINE, std::iter::repeat_with(found), || what.to_owned())
}

/// Wait until `done` holds, or fail once `bound` has passed with the
/// text `failed` gives, which is worked out only then.
pub(crate) fn until_within(
    bound: Duration,
    done: impl FnMut() -> bool,
    failed: impl FnOnce() -> String,
) {
    first_within(
        bound,
        std::iter::repeat_with(done).map(|held| held.then_some(())),
        failed,
    );
}

/// The first of `looks` that finds something; or fail once `bound` has
/// passed with the text `failed` gives.
fn first_within<T>(
    bound: Duration,
    looks: impl Iterator<Item = Option<T>>,
    failed: impl FnOnce() -> String,
) -> T {
    found_within(bound, looks).unwrap_or_else(|| panic!("timed out: {}", failed()))
}

/// The first of `looks` that finds something; `None` once `bound` has
/// passed with nothing found, for a caller that must undo something
/// before it fails, such as stop a process it started.
pub(crate) fn found_within<T>(
    bound: Duration,
    looks: impl Iterator<Item = Option<T>>,
) -> Option<T> {
    settled_within(bound, looks.map(|look| look.ok_or(()))).ok()
}

/// The first of `looks` that is `Ok`, looking again every
/// [`LOOK_AGAIN`]; or, once `bound` has passed, `Err` with the last look,
/// which is `None` only where there was none. A look that carries what
/// the looks before it gathered (what a process has printed so far)
/// gives it back so that a failure can show it. Every wait of the tests
/// is this one.
pub(crate) fn settled_within<T, L>(
    bound: Duration,
    looks: impl Iterator<Item = Result<T, L>>,
) -> Result<T, Option<L>> {
    let start = Instant::now();
    let settled = looks.into_iter().try_fold(None, |_, look| match look {
        Ok(found) => ControlFlow::Break(Ok(found)),
        Err(last) if start.elapsed() >= bound => ControlFlow::Break(Err(Some(last))),
        Err(last) => {
            std::thread::sleep(LOOK_AGAIN);
            ControlFlow::Continue(Some(last))
        }
    });
    match settled {
        ControlFlow::Break(settled) => settled,
        // The looks ran out before the bound: the last is all there is.
        ControlFlow::Continue(last) => Err(last),
    }
}
