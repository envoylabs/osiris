//! The integration tests of `ris`, as one test program: each file here
//! is a module of it, holding the tests of one area. One program and
//! not a program a file, since a program file just linked starts slowly
//! the first time and a rebuild makes each test program new
//! (`autotests` in `Cargo.toml` gives the measurement).
//! Every file beside this one is declared here; `test_layout.rs` fails
//! on one that is not.

mod common;

mod action;
mod actor;
mod advisor;
mod after_merge;
mod audit_scope;
mod bounded_waits;
mod built;
mod cold_start;
mod decide;
mod docs_item;
mod first_run;
mod follow_ups;
mod four_steps;
mod git_identity;
mod import;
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
mod pause;
mod phase_branch;
mod phase_reviews;
mod phase_tag;
mod preflight;
mod push;
mod retire;
mod review;
mod rework;
mod rules_file;
mod run_described;
mod runner;
mod runner_codex;
mod scan;
mod schema;
mod scripted_phase;
mod seat;
mod server_merge;
mod skills;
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
mod window;
mod work_apart;
