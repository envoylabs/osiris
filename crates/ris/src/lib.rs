//! The shell of osiris: the `ris` binary's library. Hosts the pure core,
//! owns the filesystem, the store and the clock, and renders output.

pub mod act;
pub mod adapter;
pub mod after_merge;
pub mod awake;
pub mod backlog;
pub mod blame;
pub mod check_clock;
pub mod checkout;
pub mod checkpoint;
pub mod checks;
pub mod cited;
pub mod colour;
pub mod config;
pub mod connect;
pub mod decide;
pub mod decisions;
pub(crate) mod diff;
pub mod drill;
pub mod evidence;
pub mod exits;
pub mod export;
pub mod fault;
pub mod follow;
pub mod git;
pub mod graph;
pub mod hand;
pub mod held;
pub mod hold_back;
pub mod home;
pub mod hook;
pub mod import;
pub mod install;
pub mod leap;
pub mod leap_view;
pub mod lock;
pub mod log_follower;
pub mod log_wait;
pub mod map;
pub mod map_live;
pub mod merge_line;
pub mod merge_lock;
pub mod metrics_view;
pub mod newer;
pub mod onmain;
pub mod parent_dir;
pub mod pass_on;
pub mod preflight;
pub mod prices;
pub mod process;
pub mod progress;
pub mod project;
pub mod push;
pub mod random;
pub mod records;
pub mod render;
pub mod repeat;
pub mod retired;
pub mod review;
pub mod reviews;
pub mod rules_file;
pub mod runner;
pub mod schema;
pub mod seats_running;
pub mod shell;
pub mod skills;
pub mod spot;
pub mod standard;
pub mod starter_check;
pub mod status;
pub mod steps;
pub mod style;
pub mod supervise;
pub mod supervisor_out;
pub mod syntax;
pub mod tools;
pub mod ui;
pub mod usage_ask;
pub mod usage_windows;
pub mod wait;
pub mod wake;
pub mod whole;
pub mod work;

#[cfg(test)]
#[path = "tests/page_stand_in.rs"]
pub(crate) mod page_stand_in;

#[cfg(test)]
#[path = "tests/page_schema.rs"]
pub(crate) mod page_schema;

#[cfg(test)]
#[path = "tests/built_from_a_log.rs"]
pub(crate) mod built_from_a_log;

#[cfg(test)]
#[path = "tests/until.rs"]
pub(crate) mod until;

#[cfg(test)]
#[path = "tests/written.rs"]
pub(crate) mod written;

#[cfg(test)]
#[path = "tests/scratch.rs"]
pub(crate) mod scratch;

#[cfg(test)]
#[path = "tests/release.rs"]
mod release;

#[cfg(test)]
#[path = "tests/git_apart.rs"]
pub(crate) mod git_apart;

#[cfg(test)]
#[path = "tests/git_identity.rs"]
pub(crate) mod git_identity;

#[cfg(test)]
#[path = "tests/map_scan.rs"]
pub(crate) mod map_scan;

#[cfg(test)]
#[path = "tests/json_keys.rs"]
pub(crate) mod json_keys;

#[cfg(test)]
#[path = "tests/log_fixture.rs"]
pub(crate) mod log_fixture;

#[cfg(test)]
#[path = "tests/merge_events.rs"]
pub(crate) mod merge_events;
