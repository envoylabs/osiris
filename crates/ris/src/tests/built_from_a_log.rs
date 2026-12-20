//! The commands whose `--json` data a function under `render` builds
//! from the loaded log alone, as the schema names them. Their data is
//! held to the committed schema on a log a test writes, with no
//! process (`render/tests/contract.rs`, which fails unless it validates
//! each of these and no other). The schema's process test
//! (`tests/schema.rs`) reads this list too, and holds every other
//! command of the schema to its own runs.

pub(crate) const COMMANDS: &[&str] = &[
    "audit",
    "decide",
    "decision follow-ups",
    "eli5",
    "inbox",
    "metrics",
    "ready",
    "report",
    "show",
    "summary",
];
