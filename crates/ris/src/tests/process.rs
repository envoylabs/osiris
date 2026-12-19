use super::*;

fn pid_of(n: u32) -> Pid {
    pid(n).unwrap()
}

/// What the kill of [`stop_recorded`] says, before the group it names.
const ASKED: &str = "asked to kill group ";

/// Stop `recorded` with a kill that only says which group it was asked
/// to kill, so a test sees whether anything would have been signalled
/// and never signals: what was said where no kill was asked for, and the
/// groups a kill was asked for.
fn stop_recorded(recorded: Process) -> (Option<String>, Vec<Pid>) {
    let said = stop_with(recorded, |g| Some(format!("{ASKED}{}", g.as_raw_nonzero())));
    match said.as_deref().and_then(|s| s.strip_prefix(ASKED)) {
        Some(group) => (None, vec![pid_of(group.parse().unwrap())]),
        None => (said, Vec::new()),
    }
}

/// A group this test's process is not in.
fn another_group() -> u32 {
    if own().group == 0x7fff_fff0 {
        0x7fff_fff1
    } else {
        0x7fff_fff0
    }
}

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
fn the_group_the_recorded_process_runs_in_is_the_one_killed() {
    // The kill is recorded, not sent: the group is this test run's own.
    let (said, asked) = stop_recorded(own());
    assert_eq!(said, None);
    assert_eq!(asked, vec![rustix::process::getpgrp()]);
}

#[test]
fn a_recorded_group_of_1_is_refused_without_signalling() {
    let (said, asked) = stop_recorded(Process { group: 1, ..own() });
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    assert_eq!(
        said.as_deref(),
        Some("is recorded in process group 1, which ris never starts; nothing was signalled")
    );
}

#[test]
fn a_recorded_group_that_is_no_process_id_is_refused_without_signalling() {
    for group in [0, u32::MAX] {
        let (said, asked) = stop_recorded(Process { group, ..own() });
        assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled for {group}");
        assert!(
            said.expect("a refusal").contains("which ris never starts"),
            "group {group}"
        );
    }
}

#[test]
fn a_recorded_group_the_process_is_not_in_is_refused_without_signalling() {
    // The process named is this test's own, which runs, and the group
    // is one it is not in: as where the id has gone to another process.
    let group = another_group();
    let (said, asked) = stop_recorded(Process { group, ..own() });
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    let mine = rustix::process::getpgrp();
    assert_eq!(
        said,
        Some(format!(
            "is recorded in process group {group}, but its process {} runs in group {mine}; \
             nothing was signalled",
            own().id
        ))
    );
}

#[test]
fn a_recorded_process_that_is_no_process_id_reads_as_one_that_no_longer_runs() {
    let (said, asked) = stop_recorded(Process {
        id: 0,
        group: own().group,
    });
    assert_eq!(asked, Vec::<Pid>::new(), "nothing is signalled");
    assert!(
        said.expect("a refusal")
            .starts_with("is recorded as process 0, which no longer runs"),
    );
}

#[test]
fn a_process_that_no_longer_runs_leaves_its_group_alone() {
    let recorded = Process {
        id: 4243,
        group: 4242,
    };
    let why = killable(recorded, Err(rustix::io::Errno::SRCH)).unwrap_err();
    assert_eq!(
        why,
        "is recorded as process 4243, which no longer runs; group 4242 was not signalled"
    );
}

#[test]
fn a_process_whose_group_cannot_be_read_leaves_its_group_alone() {
    let recorded = Process {
        id: 4243,
        group: 4242,
    };
    let why = killable(recorded, Err(rustix::io::Errno::PERM)).unwrap_err();
    assert!(
        why.starts_with("could not read the group of its process 4243 ("),
        "{why}"
    );
    assert!(why.ends_with("); group 4242 was not signalled"), "{why}");
    assert_eq!(killable(recorded, Ok(pid_of(4242))), Ok(pid_of(4242)));
}

#[test]
fn a_run_with_no_process_in_the_log_is_not_stopped() {
    let why = leader(None).unwrap_err();
    assert!(
        why.starts_with("has no process recorded in the log"),
        "{why}"
    );
    assert!(why.ends_with("nothing was signalled"), "{why}");
}

#[test]
fn a_run_that_does_not_lead_its_group_is_not_stopped_with_it() {
    let recorded = Process {
        id: 4243,
        group: 4242,
    };
    assert_eq!(
        leader(Some(recorded)).unwrap_err(),
        "is recorded as process 4243 in process group 4242, which it does not lead; nothing \
         was signalled"
    );
    let leads = Process {
        id: 4242,
        group: 4242,
    };
    assert_eq!(leader(Some(leads)), Ok(leads));
}

/// A lock file of the test's own, in a directory named in its canonical
/// form, holding `text`.
fn lock_file(test: &str, text: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let dir = base.join(format!("ris-process-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("run.lock");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_run_whose_lock_is_free_has_nothing_left_to_stop() {
    let path = lock_file("free", "");
    assert_eq!(stop_run(&path, None), None, "whatever the log names");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_process_id_written_in_a_held_run_lock_is_not_read() {
    // The file names this test's own process, which leads no group the
    // log names for the run: as a seat could write any process there.
    let path = lock_file("planted", &format!("{}\n", std::process::id()));
    let held = std::fs::File::open(&path).unwrap();
    held.lock().unwrap();
    let said = stop_run(&path, None).expect("a refusal");
    crate::lock::let_go(held).unwrap();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
    assert!(
        said.starts_with("the run has no process recorded in the log"),
        "{said}"
    );
}
