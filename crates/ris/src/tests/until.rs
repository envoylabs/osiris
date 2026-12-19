//! The one wait of the library's unit tests: look until a condition
//! holds, or fail naming what was waited for once [`DEADLINE`] has
//! passed. The integration tests have their own, with the same deadline
//! (`crates/ris/tests/common`), since they are another crate.
//!
//! A condition a test looks at once can be false for a moment where it
//! has nothing to do with what the test checks. A lock a test lets go is
//! one such: another test in the same process that starts a child
//! process hands the child a copy of every open file, the lock among
//! them, which the child holds until it runs its program, and on a
//! loaded machine that takes long enough to be seen. A test that checks
//! that a lock let go is free waits for it here.

use std::time::{Duration, Instant};

/// The longest a unit test waits for a condition that working code
/// meets at once. Seats run their checks at the same time, each a full
/// workspace test run, so it is long enough that only a condition that
/// never holds reaches it: it bounds a hang and is no measure of speed.
/// The integration tests' deadline is the same.
pub(crate) const DEADLINE: Duration = Duration::from_secs(180);

/// How long a wait goes before it looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// Wait until `done` holds, or fail naming `what`.
pub(crate) fn until(what: &str, done: &dyn Fn() -> bool) {
    until_some(what, &|| done().then_some(()));
}

/// Wait until `found` gives something, and give it, or fail naming
/// `what`.
pub(crate) fn until_some<T>(what: &str, found: &dyn Fn() -> Option<T>) -> T {
    let start = Instant::now();
    std::iter::repeat(())
        .find_map(|()| {
            found().or_else(|| {
                assert!(
                    start.elapsed() < DEADLINE,
                    "timed out after {DEADLINE:?}: {what}"
                );
                std::thread::sleep(LOOK_AGAIN);
                None
            })
        })
        .expect("the looks end only by finding")
}
