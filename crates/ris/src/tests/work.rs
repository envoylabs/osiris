use ris_core::ids::AgentName;

use super::*;

#[test]
fn a_work_directory_is_named_for_its_item_and_command_and_read_back() {
    let n = name(ItemId(366), Kind::Merge);
    assert_eq!(n, "I-366.merge");
    assert_eq!(parse_name(&n), Some((ItemId(366), Kind::Merge)));
    assert_eq!(
        parse_name("I-7.done"),
        Some((ItemId(7), Kind::Done)),
        "done reads back"
    );
    assert_eq!(parse_name("I-7.check"), None, "no such command");
    assert_eq!(parse_name("notes"), None, "no command at all");
    assert_eq!(parse_name("X-7.done"), None, "no item");
}

#[test]
fn work_runs_while_its_lock_is_owned_whatever_its_exit_file_says() {
    assert_eq!(stands_from(Some(true), None), Stands::Running);
    // A stale exit code from an earlier run does not end a running one.
    assert_eq!(stands_from(Some(true), Some("0")), Stands::Running);
}

#[test]
fn work_with_a_free_lock_ended_with_its_code_or_died_without_one() {
    assert_eq!(stands_from(Some(false), Some("3\n")), Stands::Ended(3));
    assert_eq!(stands_from(Some(false), Some("0")), Stands::Ended(0));
    assert_eq!(stands_from(Some(false), None), Stands::Died);
    assert_eq!(
        stands_from(Some(false), Some("")),
        Stands::Died,
        "a code half written is no code"
    );
}

#[test]
fn work_never_started_has_no_lock_file() {
    assert_eq!(stands_from(None, None), Stands::Never);
    assert_eq!(stands_from(None, Some("0")), Stands::Never);
}

#[test]
fn the_person_is_named_as_a_seat_file_names_them() {
    assert_eq!(seat_name(&Actor::Person), "person");
    assert_eq!(
        seat_name(&Actor::Agent(AgentName("heron".to_owned()))),
        "heron"
    );
}
