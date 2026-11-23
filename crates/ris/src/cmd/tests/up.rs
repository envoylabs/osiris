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
        said(&[], &[], &[]),
        "nothing to do: the harness matches .osiris/config.toml"
    );
    assert_eq!(
        said(&lines(&["rook: resumed", "rook: started"]), &[], &[]),
        "rook: resumed\nrook: started"
    );
    // Seats left alone are said after either, the retired first.
    assert_eq!(
        said(&[], &lines(&["kite", "swift"]), &lines(&["wren"])),
        "nothing to do: the harness matches .osiris/config.toml\n\
         in the log but not in the file, left alone: kite, swift\n\
         attended (start = false), left alone: wren"
    );
    assert_eq!(
        said(&lines(&["rook: resumed"]), &[], &lines(&["wren"])),
        "rook: resumed\nattended (start = false), left alone: wren"
    );
}
