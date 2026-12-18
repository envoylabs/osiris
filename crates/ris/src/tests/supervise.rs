//! The supervisor's rules, each by itself, against a real store: a
//! project of the test's own, changed through the core's commands as
//! the shell would change it. What the rules ask of the outside (whether
//! a run's process is alive, why a run stopped) the test answers. No
//! process runs and nothing waits.

use std::path::PathBuf;

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, AgentName};

use super::*;
use crate::project::Project;

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open. Not a git repository: nothing here asks git.
fn project(name: &str) -> Project {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("ris-supervise-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let p = Project::init(&dir, false).unwrap();
    let goal = p.text("goal", "the phase").unwrap();
    run(
        &p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    )
    .unwrap();
    p
}

/// Record `command` in `p`'s log, through the project opened for this
/// write alone, as the supervisor writes (`cmd::supervise::record`):
/// the project's way to append takes it mutably.
fn run(p: &Project, command: &Command) -> Result<(), crate::project::CliError> {
    Project::open(&p.root)?.run(command).map(|_| ())
}

fn name(seat: &str) -> AgentName {
    AgentName(seat.to_owned())
}

/// The one builder these tests supervise.
fn rook() -> Vec<Seat> {
    vec![Seat {
        name: name("rook"),
        role: Role::Builder,
    }]
}

fn add_item(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: None,
        },
    )
    .unwrap();
}

fn run_start(p: &Project, seat: &str) {
    let runner = p.text("runner", "claude").unwrap();
    run(
        p,
        &Command::RunStart {
            seat: name(seat),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
        },
    )
    .unwrap();
}

fn run_stop(p: &Project, seat: &str) {
    run(
        p,
        &Command::RunStop {
            seat: name(seat),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
        },
    )
    .unwrap();
}

fn person(p: &Project, command: fn(Vec<AgentName>, Actor) -> Command, seat: &str) {
    run(p, &command(vec![name(seat)], Actor::Person)).unwrap();
}

fn up(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Up { seats, actor }
}

fn pause(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Pause { seats, actor }
}

fn resume(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Resume { seats, actor }
}

/// The plan with every run's process `alive` or not and every latest
/// run stopped for `stopped`, for the log as `p` holds it.
fn plan_of(
    p: &Project,
    happened: Happened,
    wait_for_work: bool,
    alive: bool,
    stopped: Option<&'static str>,
) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        wait_for_work,
        SpotScope::Off,
        happened,
        &Looks {
            alive: &|_| alive,
            stopped: &|_, _| stopped,
        },
    )
}

/// The acts of the plan for a log that moved, with runs alive and the
/// latest run stopped for want of work.
fn acts(p: &Project) -> Vec<Act> {
    plan_of(p, Happened::Log, true, true, Some("nothing_left")).acts
}

fn start(rule: Rule) -> Vec<Act> {
    vec![Act::Start(name("rook"), rule)]
}

#[test]
fn a_run_whose_process_is_gone_has_its_stop_recorded_at_any_look() {
    let p = project("gone");
    run_start(&p, "rook");
    for happened in [Happened::Log, Happened::Time] {
        let plan = plan_of(&p, happened, true, false, None);
        assert_eq!(
            plan.acts,
            [Act::RecordStop(name("rook"), Rule::GoneRun)],
            "{happened:?}"
        );
        // A run in the log is looked at again, since its process's end
        // writes nothing.
        assert_eq!(plan.look_again, Some(RUN_LOOK));
        assert!(!plan.end);
    }
    // Alive, it is left to record its own stop.
    assert!(plan_of(&p, Happened::Log, true, true, None).acts.is_empty());
}

#[test]
fn a_seat_brought_up_is_started_until_its_run_starts_or_its_start_fails() {
    let p = project("brought-up");
    person(&p, up, "rook");
    assert_eq!(acts(&p), start(Rule::BroughtUp));
    // Only when the log moved: a time to look again gives no start.
    assert!(
        plan_of(&p, Happened::Time, true, true, None)
            .acts
            .is_empty()
    );
    // Its run started: it is not started again for that.
    run_start(&p, "rook");
    assert!(acts(&p).is_empty());
    run_stop(&p, "rook");
    assert_eq!(
        plan_of(&p, Happened::Log, false, true, Some("ended")).acts,
        []
    );

    // A start that failed before its run is a setup fault, and ends it.
    person(&p, up, "rook");
    assert_eq!(acts(&p), start(Rule::BroughtUp));
    let what = p.text("what", "nowhere to work").unwrap();
    run(
        &p,
        &Command::SetupFault {
            seat: name("rook"),
            what,
        },
    )
    .unwrap();
    assert!(
        plan_of(&p, Happened::Log, false, true, Some("setup_fault"))
            .acts
            .is_empty()
    );
}

#[test]
fn a_seat_brought_up_is_started_with_no_phase_open_as_up_started_it() {
    let p = project("no-phase");
    run(&p, &Command::PhaseClose).unwrap();
    person(&p, up, "rook");
    assert_eq!(acts(&p), start(Rule::BroughtUp));
}

#[test]
fn a_paused_seat_is_not_started() {
    let p = project("paused");
    // A run that stopped for want of work, and the seat brought up.
    run_start(&p, "rook");
    run_stop(&p, "rook");
    person(&p, up, "rook");
    add_item(&p, "new work");
    assert_eq!(acts(&p), start(Rule::BroughtUp));
    // Paused, neither rule starts it.
    person(&p, pause, "rook");
    assert!(acts(&p).is_empty());
    // Nor resumed: the pause took back its bringing up and ended its
    // wait, and only `ris up` starts it now.
    person(&p, resume, "rook");
    add_item(&p, "more new work");
    assert!(acts(&p).is_empty());
}

#[test]
fn a_pause_ends_a_wait_for_work_and_a_resume_does_not_start_it_again() {
    let p = project("pause-ends-wait");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    person(&p, pause, "rook");
    person(&p, resume, "rook");
    add_item(&p, "work new to it");
    assert!(acts(&p).is_empty());
    // A run that starts and stops again begins a wait of its own.
    run_start(&p, "rook");
    run_stop(&p, "rook");
    add_item(&p, "more work new to it");
    assert_eq!(acts(&p), start(Rule::NewWork));
}

#[test]
fn a_seat_brought_up_and_paused_before_its_start_is_not_started_on_resume() {
    let p = project("up-then-pause");
    person(&p, up, "rook");
    person(&p, pause, "rook");
    person(&p, resume, "rook");
    assert!(acts(&p).is_empty());
}

#[test]
fn a_run_s_stop_reason_is_asked_as_the_log_stood_at_the_stop() {
    let p = project("reason-at-stop");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    add_item(&p, "work new to it");
    let stop = latest_stop(&p.load().unwrap().log, &name("rook")).unwrap();
    // The answer is `nothing_left` only for the log as it was at the stop.
    let at_stop = |l: &Loaded, _: &AgentName| (l.state.len == stop).then_some("nothing_left");
    let plan = plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        Happened::Log,
        &Looks {
            alive: &|_| true,
            stopped: &at_stop,
        },
    );
    assert_eq!(plan.acts, start(Rule::NewWork));
}

#[test]
fn a_seat_that_stopped_for_want_of_work_is_started_for_work_new_to_it() {
    let p = project("new-work");
    add_item(&p, "work it stopped with");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    // What was in its queue at the stop is no reason, however the log
    // moves.
    run_start(&p, "finch");
    run_stop(&p, "finch");
    assert!(acts(&p).is_empty());

    add_item(&p, "work new to it");
    assert_eq!(acts(&p), start(Rule::NewWork));
    // Only where the configuration has it wait for work.
    assert!(
        plan_of(&p, Happened::Log, false, true, Some("nothing_left"))
            .acts
            .is_empty()
    );
    // Only after a stop it waits after: not a usage limit, a setup
    // fault or a run that ended otherwise.
    for reason in ["usage_limit", "setup_fault", "ended", "paused"] {
        assert!(
            plan_of(&p, Happened::Log, true, true, Some(reason))
                .acts
                .is_empty(),
            "{reason}"
        );
    }
    // With a run of it going, nothing is started.
    run_start(&p, "rook");
    assert!(acts(&p).is_empty());
}

#[test]
fn nothing_is_started_for_new_work_once_the_phase_it_stopped_in_has_closed() {
    let p = project("closed");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    run(&p, &Command::PhaseClose).unwrap();
    let goal = p.text("goal", "the next phase").unwrap();
    run(
        &p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    )
    .unwrap();
    add_item(&p, "work of the next phase");
    assert!(acts(&p).is_empty());
}

#[test]
fn a_seat_that_never_ran_does_not_wait_for_work() {
    let p = project("never-ran");
    add_item(&p, "the work");
    assert!(acts(&p).is_empty());
}

#[test]
fn a_gone_run_is_recorded_before_its_seat_is_started() {
    let p = project("first-rule");
    run_start(&p, "rook");
    person(&p, up, "rook");
    assert_eq!(
        plan_of(&p, Happened::Log, true, false, None).acts,
        [Act::RecordStop(name("rook"), Rule::GoneRun)]
    );
}

#[test]
fn the_supervisor_ends_when_nothing_is_left_it_could_do_without_the_person() {
    let p = project("ends");
    let ends_now =
        |p: &Project, wait_for_work: bool| ends(&p.load().unwrap(), &rook(), wait_for_work);
    // A seat that may wait for work keeps it.
    assert!(!ends_now(&p, true));
    assert!(ends_now(&p, false));
    // So does a seat brought up and not started, and a run in the log.
    person(&p, up, "rook");
    assert!(!ends_now(&p, false));
    run_start(&p, "rook");
    assert!(!ends_now(&p, false));
    run_stop(&p, "rook");
    assert!(ends_now(&p, false));
    // Every seat paused, nothing can wait.
    person(&p, pause, "rook");
    assert!(ends_now(&p, true));
    // Nor with no phase open.
    run(
        &p,
        &Command::Resume {
            seats: vec![name("rook")],
            actor: Actor::Person,
        },
    )
    .unwrap();
    assert!(!ends_now(&p, true));
    run(&p, &Command::PhaseClose).unwrap();
    assert!(ends_now(&p, true));
}

/// A supervisor that planned its end lets go of its lock and looks once
/// more: a seat brought up after the plan, by a `ris up` that saw the
/// lock still held, has it carry on; with nothing new, it ends.
#[test]
fn a_supervisor_that_planned_its_end_carries_on_for_a_seat_brought_up_since() {
    let p = project("last-look");
    let ends_now = |p: &Project| ends(&p.load().unwrap(), &rook(), false);
    let planned = plan_of(&p, Happened::Log, false, true, None);
    assert!(planned.end);
    // Nothing new: the last look ends it too.
    assert!(ends_now(&p));
    person(&p, up, "rook");
    assert!(!ends_now(&p));
}

#[test]
fn a_seat_is_due_while_it_runs_is_brought_up_or_waits() {
    let p = project("due");
    let due_now = |p: &Project, waiting: bool| due(&p.load().unwrap(), &rook(), &|_| waiting);
    assert!(!due_now(&p, false));
    assert!(due_now(&p, true));
    person(&p, up, "rook");
    assert!(due_now(&p, false));
    run_start(&p, "rook");
    assert!(due_now(&p, false));
    run_stop(&p, "rook");
    assert!(!due_now(&p, false));
}
