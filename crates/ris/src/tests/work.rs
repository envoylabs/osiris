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

fn pid(n: i32) -> Pid {
    Pid::from_raw(n).unwrap()
}

/// A running piece of work whose directory holds `group` and, when
/// given, `pid`, written as a seat could write them. The directory is
/// the test's own, named in its canonical form.
fn planted(test: &str, group: &str, worker: Option<String>) -> Running {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let dir = base.join(format!("ris-work-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(GROUP), group).unwrap();
    if let Some(w) = worker {
        fs::write(dir.join(PID), w).unwrap();
    }
    Running {
        item: ItemId(442),
        kind: Kind::Done,
        seat: "builder".to_string(),
        waited: false,
        dir,
    }
}

/// Stop `work` with a kill that only records the group it was asked to
/// kill, so a test sees whether anything would have been signalled and
/// never signals.
fn stop_recorded(work: &Running) -> (Option<String>, Vec<Pid>) {
    let asked = std::cell::RefCell::new(Vec::new());
    let said = stop_with(work, |g| {
        asked.borrow_mut().push(g);
        None
    });
    let _ = fs::remove_dir_all(&work.dir);
    (said, asked.into_inner())
}

#[test]
fn a_planted_group_of_1_is_refused_without_signalling() {
    let me = std::process::id().to_string();
    let (said, asked) = stop_recorded(&planted("group-1", "1\n", Some(me)));
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    let said = said.expect("a refusal");
    assert!(
        said.starts_with("done of I-442 has recorded process group 1, which ris never starts"),
        "{said}"
    );
}

#[test]
fn a_planted_group_the_worker_is_not_in_is_refused_without_signalling() {
    // The worker named is this test's own process, which runs, and the
    // group is one it is not in: a group ris did not start.
    let me = std::process::id().to_string();
    let mine = rustix::process::getpgrp();
    let other = if mine.as_raw_nonzero().get() == 0x7fff_fff0 {
        0x7fff_fff1
    } else {
        0x7fff_fff0
    };
    let (said, asked) = stop_recorded(&planted("other", &other.to_string(), Some(me)));
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    let said = said.expect("a refusal");
    assert!(
        said.contains(&format!("runs in group {mine}; nothing was signalled")),
        "{said}"
    );
}

#[test]
fn a_group_with_no_worker_recorded_beside_it_is_refused_without_signalling() {
    let mine = rustix::process::getpgrp().to_string();
    let (said, asked) = stop_recorded(&planted("no-pid", &mine, None));
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    assert!(
        said.expect("a refusal")
            .contains("has recorded no worker process"),
        "a group file alone is not enough"
    );
}

#[test]
fn a_negative_group_reads_as_none_recorded() {
    let me = std::process::id().to_string();
    let (said, asked) = stop_recorded(&planted("negative", "-5", Some(me)));
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    assert_eq!(
        said.as_deref(),
        Some("done of I-442 has recorded no process group to stop")
    );
}

#[test]
fn the_group_the_recorded_worker_runs_in_is_the_one_killed() {
    // The kill is recorded, not sent: the group is this test run's own.
    let me = std::process::id().to_string();
    let mine = rustix::process::getpgrp();
    let (said, asked) = stop_recorded(&planted("own", &mine.to_string(), Some(me)));
    assert_eq!(said, None);
    assert_eq!(asked, vec![mine]);
}

#[test]
fn what_a_worker_records_as_it_begins_lets_its_own_group_be_killed() {
    let work = planted("begun", "", None);
    begun(&work.dir).unwrap();
    let (said, asked) = stop_recorded(&work);
    assert_eq!(said, None);
    assert_eq!(asked, vec![rustix::process::getpgrp()]);
}

#[test]
fn a_worker_that_no_longer_runs_leaves_its_group_alone() {
    let found = Err(rustix::io::Errno::SRCH);
    let why = killable(Some(pid(4242)), Some(pid(4243)), Some(found)).unwrap_err();
    assert_eq!(
        why,
        "has recorded worker 4243, which no longer runs; group 4242 was not signalled"
    );
}

#[test]
fn a_worker_whose_group_cannot_be_read_leaves_its_group_alone() {
    let found = Err(rustix::io::Errno::PERM);
    let why = killable(Some(pid(4242)), Some(pid(4243)), Some(found)).unwrap_err();
    assert!(
        why.starts_with("could not read the group of its worker 4243 ("),
        "{why}"
    );
    assert!(why.ends_with("); group 4242 was not signalled"), "{why}");
}
