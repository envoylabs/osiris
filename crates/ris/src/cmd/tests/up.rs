use std::collections::BTreeMap;

use ris::config::{AgentConfig, Role};
use ris::project::CliError;

use super::{said, seats_named, works_in_a_worktree};

fn agents(seats: &[(&str, Role)]) -> BTreeMap<String, AgentConfig> {
    seats
        .iter()
        .map(|(name, role)| {
            (
                (*name).to_owned(),
                AgentConfig {
                    role: *role,
                    runner: None,
                    model: None,
                    start: true,
                },
            )
        })
        .collect()
}

#[test]
fn the_seats_are_those_named_or_every_seat_and_an_unknown_name_is_refused() {
    let agents = agents(&[("rook", Role::Builder), ("heron", Role::Lead)]);
    // None named: every seat, in the configuration's order.
    assert_eq!(seats_named(&agents, &[]).unwrap(), ["heron", "rook"]);
    // Named: those, in the order given.
    let named = ["rook".to_owned(), "heron".to_owned()];
    assert_eq!(seats_named(&agents, &named).unwrap(), ["rook", "heron"]);
    // One the configuration does not hold refuses the whole command.
    let unknown = ["rook".to_owned(), "wren".to_owned()];
    match seats_named(&agents, &unknown) {
        Err(CliError::UnknownAgent(name)) => assert_eq!(name, "wren"),
        other => panic!("expected the unknown seat to be refused, got {other:?}"),
    }
}

#[test]
fn a_builder_always_works_in_a_worktree_and_the_lead_only_with_phase_branches() {
    assert!(works_in_a_worktree(Role::Builder, true));
    assert!(works_in_a_worktree(Role::Builder, false));
    assert!(works_in_a_worktree(Role::Lead, true));
    assert!(!works_in_a_worktree(Role::Lead, false));
    for reads in [Role::Auditor, Role::Advisor] {
        assert!(!works_in_a_worktree(reads, true));
        assert!(!works_in_a_worktree(reads, false));
    }
}

#[test]
fn up_says_what_changed_or_that_nothing_did_and_names_the_seats_left_alone() {
    let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        said(&[], &[], &[], true),
        "nothing to do: the harness matches .osiris/config.toml"
    );
    assert_eq!(
        said(&lines(&["rook: resumed", "rook: paused"]), &[], &[], true),
        "rook: resumed\nrook: paused"
    );
    // Seats left alone are said after either, the retired first.
    assert_eq!(
        said(&[], &lines(&["kite", "swift"]), &lines(&["wren"]), true),
        "nothing to do: the harness matches .osiris/config.toml\n\
         in the log but not in the file, left alone: kite, swift\n\
         attended (start = false), left alone: wren"
    );
    assert_eq!(
        said(&lines(&["rook: resumed"]), &[], &lines(&["wren"]), true),
        "rook: resumed\nattended (start = false), left alone: wren"
    );
}

/// Once a seat has started, `ris up` names how to watch the work: the
/// progress window where this ris has one, the summary where not. A
/// start that failed, or that stopped at once, is nothing to watch.
#[test]
fn up_names_how_to_watch_the_work_once_a_seat_has_started() {
    // The line `ris up` writes for a seat that started.
    let started = vec![
        "rook: resumed".to_owned(),
        crate::cmd::seat::started_line("rook"),
    ];
    assert_eq!(
        said(&started, &[], &["wren".to_owned()], true),
        "rook: resumed\n\
         rook: started; `ris logs rook` follows it\n  \
         next: `ris progress` follows the work in a window until you close it\n\
         attended (start = false), left alone: wren"
    );
    assert!(
        said(&started, &[], &[], false)
            .ends_with("follows it\n  next: `ris summary` shows where the work stands")
    );
    for line in [
        "rook: failed to start: no agent tool",
        "rook: started and already stopped: nothing to claim",
    ] {
        assert!(!said(&[line.to_owned()], &[], &[], true).contains("next:"));
    }
}
