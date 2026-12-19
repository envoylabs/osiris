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

/// The `ris done` of I-442 said to run for `seat`, as its directory's
/// `seat` file gives it; the directory is never read.
fn done_for(seat: &str) -> Running {
    Running {
        item: ItemId(442),
        kind: Kind::Done,
        seat: seat.to_owned(),
        waited: false,
        dir: PathBuf::from("never-read"),
    }
}

/// The record that a worker of `process` began the work of `kind` on
/// `item` for the seat `by`.
fn begun(item: u32, kind: Kind, by: &str, process: u32) -> Structure {
    Structure::WorkBegun {
        item: ItemId(item),
        kind,
        by: Actor::Agent(AgentName(by.to_owned())),
        process: Process {
            id: process,
            group: process + 1,
        },
    }
}

/// [`worker`] over `records`, given oldest first as a log holds them.
fn worker_in(records: &[Structure], work: &Running) -> Result<Process, String> {
    worker(records.iter().rev(), work)
}

#[test]
fn the_worker_to_stop_is_the_latest_the_log_names_for_the_item_and_command() {
    let records = [
        begun(442, Kind::Done, "builder", 100),
        begun(442, Kind::Done, "builder", 200),
        begun(442, Kind::Merge, "builder", 300),
        begun(7, Kind::Done, "builder", 400),
    ];
    assert_eq!(
        worker_in(&records, &done_for("builder")),
        Ok(Process {
            id: 200,
            group: 201
        })
    );
}

#[test]
fn work_with_no_worker_in_the_log_names_none_to_stop() {
    // What a seat can make by hand: a directory, with nothing in the log.
    let records = [begun(442, Kind::Merge, "builder", 300)];
    assert_eq!(
        worker_in(&records, &done_for("builder")).unwrap_err(),
        "has no worker recorded in the log; nothing was signalled"
    );
}

#[test]
fn work_said_to_run_for_another_seat_than_the_log_names_is_not_stopped() {
    // A directory's seat file changed to name another seat: the worker
    // the log names began for the first, and is not stopped for the other.
    let records = [begun(442, Kind::Done, "builder", 100)];
    assert_eq!(
        worker_in(&records, &done_for("other")).unwrap_err(),
        "is recorded in the log as begun for builder, not for other; nothing was signalled"
    );
}

#[test]
fn the_person_is_named_as_a_seat_file_names_them() {
    assert_eq!(seat_name(&Actor::Person), "person");
    assert_eq!(
        seat_name(&Actor::Agent(AgentName("heron".to_owned()))),
        "heron"
    );
    let record = Structure::WorkBegun {
        item: ItemId(442),
        kind: Kind::Done,
        by: Actor::Person,
        process: Process { id: 5, group: 5 },
    };
    assert_eq!(
        worker_in(&[record], &done_for("person")),
        Ok(Process { id: 5, group: 5 })
    );
}
