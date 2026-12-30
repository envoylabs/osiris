//! The supervisor's step after its looks end, against a real store: a
//! project of the test's own with one seat, whose lock the test owns as
//! a supervisor would. No process runs and nothing waits.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName};

use ris::supervise::Rule;

use super::{Round, after_looks, ended_said, last_look, owned_said, rounds, start_args};

/// A project in a directory of the test's own, named in its canonical
/// form, with the builder rook and no wait for work, so that nothing is
/// left for a supervisor to do until a seat is brought up.
fn project(name: &str) -> PathBuf {
    let dir = crate::cmd::own::dir(&format!("supervise-last-{name}"));
    Project::init(&dir, false, &ris::starter_check::Starter::NoProjectFile).unwrap();
    std::fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [runner]\nwait_for_work = false\n\
         [agents.rook]\nrole = \"builder\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join(".osiris/runs")).unwrap();
    dir
}

/// The supervisor's lock in the project at `root`, owned by the test.
fn own_lock(root: &Path) -> (PathBuf, std::fs::File) {
    let p = Project::open(root).unwrap();
    let lock = ris::status::supervisor_lock_file(&p);
    let held = ris::lock::own(&lock).unwrap().expect("the lock is free");
    (lock, held)
}

/// The last look, as the supervisor takes it, which first checks that
/// the lock at `lock` is free: a look taken while it is held fails.
fn looks_with_the_lock_free(lock: &Path) -> impl Fn(&Path) -> Result<bool, CliError> + '_ {
    move |root| {
        assert_eq!(
            ris::lock::owned(lock),
            Some(false),
            "the last look is taken only once the lock is let go"
        );
        last_look(root)
    }
}

#[test]
fn a_seat_brought_up_while_the_lock_was_held_has_the_supervisor_carry_on() {
    let root = project("brought-up");
    let (lock, held) = own_lock(&root);
    // The plan to end was made with nothing left; then a `ris up`, seeing
    // the lock held, brought rook up and started no supervisor.
    assert!(!last_look(&root).unwrap());
    Project::open(&root)
        .unwrap()
        .run(&Command::Up {
            seats: vec![AgentName("rook".to_owned())],
            finish: false,
            actor: Actor::Person,
        })
        .unwrap();
    assert_eq!(
        after_looks(held, &root, &looks_with_the_lock_free(&lock)).unwrap(),
        Round::Again
    );
}

#[test]
fn each_final_round_records_its_reason_and_only_a_completed_handover_is_recorded() {
    use super::end_record;
    use ris_core::primitives::{ErrorKind, SupervisorEnd};

    assert_eq!(end_record(&Ok(Round::Again)), None);
    assert_eq!(
        end_record(&Ok(Round::Ended)),
        Some(SupervisorEnd::NothingLeft)
    );
    assert_eq!(
        end_record(&Ok(Round::Another)),
        Some(SupervisorEnd::AnotherAlive)
    );
    assert_eq!(
        end_record(&Err(CliError::Config("detail".into()))),
        Some(SupervisorEnd::Error(ErrorKind::Config))
    );
    assert_eq!(
        end_record(&Err(CliError::HandOver {
            unknown: ris_core::unknown::Unknown::Kind("future".into()),
            seq: 1,
            args: vec![]
        })),
        None
    );

    let root = project("exit-record");
    let p = Project::open(&root).unwrap();
    let (lock, held) = own_lock(&root);
    super::supervise(&p, &Actor::Person, true, None, &[]).unwrap();
    let log = p.load().unwrap();
    let reasons: Vec<_> = log
        .log
        .iter()
        .filter_map(|event| match event.structure {
            ris_core::event::Structure::SupervisorEnded { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(
        reasons,
        [SupervisorEnd::HandedOver, SupervisorEnd::AnotherAlive]
    );
    assert_eq!(ris::status::supervisor(&p, &log).last_end, None);
    ris::lock::let_go(held).unwrap();
    assert_eq!(ris::lock::owned(&lock), Some(false));
    let status = ris::status::supervisor(&p, &log);
    assert_eq!(status.last_end, Some(SupervisorEnd::AnotherAlive));
    assert!(
        ris::status::supervisor_line(&status)
            .contains("last recorded exit: another supervisor was alive")
    );
}

#[test]
fn only_the_latest_lock_owners_exit_explains_why_it_is_down() {
    use ris_core::primitives::{ErrorKind, SupervisorEnd};

    let root = project("missing-exit");
    let p = Project::open(&root).unwrap();
    super::supervise(&p, &Actor::Person, false, None, &[]).unwrap();
    let status = || ris::status::supervisor(&p, &p.load().unwrap());
    let first = status().latest_run.unwrap();
    assert_eq!(first.end, Some(SupervisorEnd::NothingLeft));
    assert!(
        ris::status::supervisor_line(&status()).contains("last recorded exit: nothing left to do")
    );

    p.run(&Command::SupervisorStarted).unwrap();
    p.run(&Command::SupervisorEnded {
        started: Some(first.started),
        reason: SupervisorEnd::NothingLeft,
    })
    .unwrap();
    let missing = status();
    assert_eq!(missing.last_end, Some(SupervisorEnd::NothingLeft));
    assert!(ris::status::supervisor_line(&missing).ends_with("ended with no record"));
    let start = missing.latest_run.unwrap();
    assert_eq!(start.end, None);
    for (reason, line) in [
        (SupervisorEnd::Error(ErrorKind::Store), "error (store)"),
        (
            SupervisorEnd::HandedOver,
            "handed over to the installed ris",
        ),
    ] {
        p.run(&Command::SupervisorStarted).unwrap();
        let started = Some(status().latest_run.unwrap().started);
        p.run(&Command::SupervisorEnded { started, reason })
            .unwrap();
        assert!(ris::status::supervisor_line(&status()).ends_with(line));
    }
}

/// A supervisor handed over to the installed ris records its end against
/// the start of the run that handed over, so that run is the one shown
/// as handed over; an end recorded against no start would leave it shown
/// as ended with no record.
#[test]
fn a_handed_over_end_names_the_start_of_the_run_that_handed_over() {
    use ris_core::event::Structure;
    use ris_core::primitives::SupervisorEnd;

    let root = project("handed-over");
    let p = Project::open(&root).unwrap();
    p.run(&Command::SupervisorStarted).unwrap();
    let status = || ris::status::supervisor(&p, &p.load().unwrap());
    let previous = status().latest_run.unwrap().started;
    let (_lock, held) = own_lock(&root);
    super::supervise(&p, &Actor::Person, true, Some(previous), &[]).unwrap();
    let handed_over: Vec<_> = p
        .load()
        .unwrap()
        .log
        .iter()
        .filter_map(|event| match event.structure {
            Structure::SupervisorEnded {
                started,
                reason: SupervisorEnd::HandedOver,
            } => Some(started),
            _ => None,
        })
        .collect();
    assert_eq!(handed_over, [Some(previous)]);
    // The status reads the recorded runs only once no supervisor holds
    // the lock.
    ris::lock::let_go(held).unwrap();
    let run = status().latest_run.unwrap();
    assert_eq!(run.started, previous);
    assert_eq!(run.end, Some(SupervisorEnd::HandedOver));
}

/// A hand-over this build refuses, for an argument it does not know,
/// still records the end of the run that handed over, with the refusal
/// as its reason, and starts no run of its own; the run would otherwise
/// be shown as ended with no record, as it was when the parser refused
/// the hand-over before the command ran.
#[test]
fn a_hand_over_that_is_refused_records_the_end_of_the_run_that_handed_over() {
    use ris_core::event::Structure;
    use ris_core::primitives::{ErrorKind, SupervisorEnd};

    let root = project("hand-over-refused");
    let p = Project::open(&root).unwrap();
    p.run(&Command::SupervisorStarted).unwrap();
    let previous = ris::status::supervisor(&p, &p.load().unwrap())
        .latest_run
        .unwrap()
        .started;
    let refused = super::supervise(
        &p,
        &Actor::Person,
        true,
        Some(previous),
        &["--from-a-later-build=1".to_owned()],
    )
    .err()
    .expect("the hand-over is refused");
    assert!(
        refused
            .to_string()
            .contains("was given --from-a-later-build=1, which this ris does not know"),
        "{refused}"
    );
    let supervisors: Vec<_> = p
        .load()
        .unwrap()
        .log
        .iter()
        .filter_map(|event| match event.structure {
            Structure::SupervisorStarted => Some(None),
            Structure::SupervisorEnded { started, reason } => Some(Some((started, reason))),
            _ => None,
        })
        .collect();
    assert_eq!(
        supervisors,
        [
            None,
            Some((Some(previous), SupervisorEnd::Error(ErrorKind::Other)))
        ]
    );
    let run = ris::status::supervisor(&p, &p.load().unwrap())
        .latest_run
        .unwrap();
    assert_eq!(run.started, previous);
    assert_eq!(run.end, Some(SupervisorEnd::Error(ErrorKind::Other)));
}

/// A start is given only with a hand-over: without one, `ris supervise`
/// refuses it and records nothing.
#[test]
fn a_start_given_with_no_hand_over_is_refused_and_records_nothing() {
    let root = project("start-alone");
    let p = Project::open(&root).unwrap();
    let before = p.load().unwrap().log.len();
    let refused = super::supervise(&p, &Actor::Person, false, Some(1), &[])
        .err()
        .expect("the start is refused");
    assert!(
        refused
            .to_string()
            .contains("`--started` is given only by a supervisor handing itself over"),
        "{refused}"
    );
    assert_eq!(p.load().unwrap().log.len(), before);
}

/// The places in the log of `p` of the supervisor starts it holds,
/// oldest first.
fn starts(p: &Project) -> Vec<u64> {
    p.load()
        .unwrap()
        .log
        .iter()
        .filter(|event| {
            matches!(
                event.structure,
                ris_core::event::Structure::SupervisorStarted
            )
        })
        .map(|event| event.seq)
        .collect()
}

/// A supervisor whose round carries on lets its lock go, and another may
/// own the lock, start and end before it takes the lock again. The round
/// that takes it again records a start of its own, later than the
/// other's, and its end cites that start: so the status shows this
/// supervisor's end, or that it has none, and not the other's.
#[test]
fn a_round_that_takes_the_lock_again_records_a_start_that_its_end_names() {
    use ris::status::SupervisorRun;
    use ris_core::primitives::{ErrorKind, SupervisorEnd};

    let root = project("re-taken");
    let p = Project::open(&root).unwrap();
    let lock = ris::status::supervisor_lock_file(&p);
    // Round 0 lets the lock go and carries on; before round 1 takes it,
    // another supervisor runs whole, ending with nothing left. Round 1
    // fails.
    let round = |held: std::fs::File, n: u64| {
        ris::lock::let_go(held)?;
        if n > 0 {
            return Err(CliError::Config("detail".into()));
        }
        super::supervise(&p, &Actor::Person, false, None, &[])?;
        Ok(Round::Again)
    };
    let (started, ended) = rounds(&p, &lock, &round);
    assert!(matches!(ended, Err(CliError::Config(_))));
    let [first, other, again] = starts(&p)[..] else {
        panic!("each time the lock is taken a start is recorded");
    };
    assert!(first < other && other < again);
    assert_eq!(started, Some(again));

    // Killed here, it has no end, and the other's is not taken for one.
    let status = || ris::status::supervisor(&p, &p.load().unwrap());
    assert_eq!(
        status().latest_run,
        Some(SupervisorRun {
            started: again,
            end: None,
            said: Vec::new(),
        })
    );
    assert!(ris::status::supervisor_line(&status()).ends_with("ended with no record"));

    // Its end, recorded against the start `rounds` gave, is the one shown.
    let reason = SupervisorEnd::Error(ErrorKind::Config);
    p.run(&Command::SupervisorEnded { started, reason })
        .unwrap();
    assert_eq!(status().latest_run.unwrap().end, Some(reason));
}

/// An end that cites a start older than the newest one is not the end of
/// the newest lock owner's run, whatever it says.
#[test]
fn an_end_naming_an_earlier_start_is_not_the_latest_runs_end() {
    use ris::status::SupervisorRun;
    use ris_core::primitives::{ErrorKind, SupervisorEnd};

    let root = project("earlier-start");
    let p = Project::open(&root).unwrap();
    p.run(&Command::SupervisorStarted).unwrap();
    p.run(&Command::SupervisorStarted).unwrap();
    let [first, other] = starts(&p)[..] else {
        panic!("two starts were recorded");
    };
    for (started, reason) in [
        (other, SupervisorEnd::NothingLeft),
        (first, SupervisorEnd::Error(ErrorKind::Store)),
    ] {
        let started = Some(started);
        p.run(&Command::SupervisorEnded { started, reason })
            .unwrap();
    }
    assert_eq!(
        ris::status::supervisor(&p, &p.load().unwrap()).latest_run,
        Some(SupervisorRun {
            started: other,
            end: Some(SupervisorEnd::NothingLeft),
            said: Vec::new(),
        })
    );
}

/// A supervisor that ended with no record of its end printed why on its
/// output, and the status shows the last lines it printed there, found
/// by the start the log records for it: not those of an earlier
/// supervisor, whose lines come before its start line.
#[test]
fn the_status_of_a_supervisor_ended_with_no_record_shows_what_it_printed_last() {
    let root = project("printed-last");
    let p = Project::open(&root).unwrap();
    p.run(&Command::SupervisorStarted).unwrap();
    let [earlier] = starts(&p)[..] else {
        panic!("one start was recorded");
    };
    p.run(&Command::SupervisorStarted).unwrap();
    let [_, started] = starts(&p)[..] else {
        panic!("two starts were recorded");
    };
    std::fs::write(
        ris::supervisor_out::file(&p),
        [
            ris::supervisor_out::start_line(earlier, 0),
            "supervisor: started".to_owned(),
            "the earlier supervisor's line".to_owned(),
            ris::supervisor_out::start_line(started, 0),
            "supervisor: started".to_owned(),
            "supervisor: could not record exit Error(Store): the disk is full".to_owned(),
        ]
        .join("\n"),
    )
    .unwrap();
    let status = ris::status::supervisor(&p, &p.load().unwrap());
    assert_eq!(
        ris::status::supervisor_line(&status),
        "supervisor: not running; `ris up` starts it\n  \
         supervisor ended with no record; it printed last:\n    \
         supervisor: started\n    \
         supervisor: could not record exit Error(Store): the disk is full"
    );
}

/// The supervisor says it started once: the round after a carry-on owns
/// the lock again and says nothing of it.
#[test]
fn only_the_first_round_says_the_supervisor_started() {
    assert_eq!(owned_said(0), Some("supervisor: started"));
    for n in [1, 2, 7] {
        assert_eq!(owned_said(n), None, "round {n}");
    }
}

/// What the supervisor says as it ends, each way, as agents read it.
#[test]
fn the_supervisor_says_how_it_ended_in_words_kept_stable() {
    assert_eq!(
        ended_said(&Round::Another),
        (
            "supervisor: another is alive; this one ends",
            "another supervisor is alive"
        )
    );
    assert_eq!(
        ended_said(&Round::Ended),
        (
            "supervisor: ended: nothing is left that it could do until `ris up`",
            "nothing is left that it could do until `ris up`"
        )
    );
}

#[test]
fn with_nothing_new_the_supervisor_ends_after_its_last_look() {
    let root = project("nothing-new");
    let (lock, held) = own_lock(&root);
    assert_eq!(
        after_looks(held, &root, &looks_with_the_lock_free(&lock)).unwrap(),
        Round::Ended
    );
    // The lock is free once it has ended.
    assert_eq!(ris::lock::owned(&lock), Some(false));
}

#[test]
fn a_seat_started_at_its_limits_reset_is_recorded_as_started_at_one() {
    let rook = AgentName("rook".into());
    assert_eq!(
        start_args(&rook, Rule::LimitReset),
        ["seat", "start", "rook", "--quiet", "--at-reset"]
    );
    // No other rule starts a seat at a reset.
    [
        Rule::GoneRun,
        Rule::BroughtUp,
        Rule::NewWork,
        Rule::Hand(ris::hand::Wake::Merged),
        Rule::GoneMerge,
        Rule::CheckFailed,
    ]
    .into_iter()
    .for_each(|rule| {
        assert_eq!(
            start_args(&rook, rule),
            ["seat", "start", "rook", "--quiet"],
            "{rule:?}"
        )
    });
}
