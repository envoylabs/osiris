//! The checks that run after merges, on `ris after-merge`'s and the
//! hand-over's own functions: run by ris and the person only, and named
//! where a hand-over leaves them for after the merge. Running them on
//! the phase branch's head is a process's, in `tests/after_merge.rs`.

use ris_core::ids::{Actor, AgentName};

use super::{after_merge, left_for_after};
use crate::cmd::own;

#[test]
fn a_seat_may_not_run_the_checks_after_merges() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that may record takes its
    // project so.
    let mut p = own::project("after-merge-seat");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let why = match after_merge(&mut p, &heron, ris::after_merge::Again::Failed) {
        Err(e) => e.to_string(),
        Ok(out) => panic!("a seat ran them: {}", out.text),
    };
    assert!(why.contains("run by ris, with no agent"), "{why}");
    assert!(why.contains(ris::after_merge::COMMAND), "{why}");
}

/// With no check left for after merges, the person's run runs nothing
/// and says why, whatever the phase holds.
#[test]
fn with_no_check_after_merges_nothing_is_run() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that may record takes its
    // project so.
    let mut p = own::project("after-merge-none");
    own::open(&p, "the work");
    let out = after_merge(&mut p, &Actor::Person, ris::after_merge::Again::Failed).unwrap();
    assert_eq!(
        out.text,
        "after merges: nothing run: no check in .osiris/checks.toml has `when = \"after-merge\"`"
    );
    assert_eq!(out.json["runs"], serde_json::json!([]));
}

#[test]
fn a_hand_over_names_the_checks_it_leaves_for_after_the_merge() {
    assert_eq!(left_for_after(&[]), None);
    assert_eq!(
        left_for_after(&["e2e".to_owned()]).as_deref(),
        Some(
            "left for after the merge: e2e; ris runs it on the phase branch once it lands, \
             and `ris status` says where it stands"
        )
    );
    assert_eq!(
        left_for_after(&["e2e".to_owned(), "bench".to_owned()]).as_deref(),
        Some(
            "left for after the merge: e2e, bench; ris runs them on the phase branch once it \
             lands, and `ris status` says where they stand"
        )
    );
}
