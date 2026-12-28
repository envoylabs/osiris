//! The integration tests of `ris`, as one test program: each file here
//! is a module of it, holding the tests of one area. One program and
//! not a program a file, since a program file just linked starts slowly
//! the first time and a rebuild makes each test program new
//! (`autotests` in `Cargo.toml` gives the measurement).
//! Every file beside this one is declared here; `test_layout.rs` fails
//! on one that is not.

mod common;

mod after_merge;
mod awake;
mod bounded_waits;
mod built;
mod cold_start;
mod cut;
mod first_run;
mod git_identity;
mod install;
mod itertools;
mod json_contract;
mod lock;
mod map;
mod map_languages;
mod map_live;
mod merge_line;
mod merge_lock_wait;
mod mutation;
mod newer_log;
mod one_commit;
mod one_runner;
mod one_wait;
mod one_window;
mod phase_branch;
mod phase_reviews;
mod preflight;
mod push;
mod review;
mod rules_file;
mod run_described;
mod runner;
mod runner_codex;
mod schema;
mod scripted_phase;
mod seat;
mod server_merge;
mod stand_ins;
mod status;
mod test_layout;
mod test_starts;
mod three_seats;
mod up;
mod up_after_server_merge;
mod wait_for_work;
mod wake;
mod watch;
mod width;
mod work_apart;
mod write_tools;
