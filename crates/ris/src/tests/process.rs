use super::*;

use ris_core::command::{Command, apply, seal};
use ris_core::event::Salt;
use ris_core::ids::Actor;

#[test]
fn a_process_names_its_own_id_and_group() {
    let me = own();
    assert_eq!(me.id, std::process::id());
    assert_eq!(
        pid(me.group),
        Some(rustix::process::getpgrp()),
        "the group it is in"
    );
}

#[test]
fn a_run_ends_the_group_it_leads() {
    let leads = Process {
        id: 4242,
        group: 4242,
    };
    assert_eq!(
        group_to_end(Ends::Run, leads),
        pid(4242).ok_or_else(String::new)
    );
}

#[test]
fn a_run_that_does_not_lead_its_group_ends_nothing() {
    let inside = Process {
        id: 4243,
        group: 4242,
    };
    assert_eq!(
        group_to_end(Ends::Run, inside).unwrap_err(),
        "this run, process 4243, does not lead its process group 4242, as one started by hand \
         inside another's group does not; nothing was signalled"
    );
}

#[test]
fn a_worker_ends_the_group_the_shell_that_started_it_leads() {
    let worker = Process {
        id: 4243,
        group: 4242,
    };
    assert_eq!(
        group_to_end(Ends::Work, worker),
        pid(4242).ok_or_else(String::new)
    );
}

#[test]
fn a_group_of_1_or_that_is_no_process_id_is_never_ended() {
    for (ends, group) in [Ends::Run, Ends::Work]
        .into_iter()
        .flat_map(|e| [(e, 0), (e, 1), (e, u32::MAX)])
    {
        let me = Process { id: group, group };
        assert_eq!(
            group_to_end(ends, me),
            Err(format!(
                "process group {group} is not one ris starts; nothing was signalled"
            )),
            "{ends:?} in group {group}"
        );
    }
}

/// The state of a log that holds `command` alone, as the core records
/// it.
fn state_after(command: &Command) -> State {
    let empty = State::default();
    let effects = apply(&empty, command).unwrap();
    State::fold(&seal(&empty, effects, 1, |_| Salt([1; 16]))).unwrap()
}

fn pause(seat: &str, at: StopAt) -> Command {
    Command::Pause {
        seats: vec![AgentName(seat.to_owned())],
        at,
        actor: Actor::Person,
    }
}

#[test]
fn only_a_seat_brought_down_at_once_is_stopped_now() {
    let rook = AgentName("rook".to_owned());
    assert!(!stopped_now(&State::default(), &rook));
    for at in [StopAt::Claim, StopAt::Commit] {
        assert!(
            !stopped_now(&state_after(&pause("rook", at)), &rook),
            "{at:?}"
        );
    }
    let now = state_after(&pause("rook", StopAt::Now));
    assert!(stopped_now(&now, &rook));
    assert!(
        !stopped_now(&now, &AgentName("kite".to_owned())),
        "another seat's stop is not this one's"
    );
}
