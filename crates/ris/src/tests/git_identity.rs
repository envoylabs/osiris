//! The fixed git identity a test's commits are made by, stated once for
//! the program's own tests and the integration tests, so that no test
//! depends on the identity, or the lack of one, of the machine it runs
//! on.

/// The name a test's commits are made by.
pub const NAME: &str = "ris";

/// The address a test's commits are made by, which is no one's.
pub const EMAIL: &str = "ris@localhost";
