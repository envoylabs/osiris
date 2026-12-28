//! The supervisor's rules, each by itself, against a real store: a
//! project of the test's own, changed through the core's commands as
//! the shell would change it. What the rules ask of the outside (whether
//! a run's process is alive, why a run stopped) the test answers. No
//! process runs and nothing waits.

use crate::project::writes as own;
use crate::project::writes::add as add_item;
use crate::written::seat as name;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, CommitHash, DecisionId, ItemId};
use ris_core::primitives::StopAt;

use super::*;
use crate::hand::AsideOn;
use crate::project::Project;
use crate::status::StopReason;

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open. Not a git repository: nothing here asks git.
fn project(name: &str) -> Project {
    let dir = crate::scratch::dir(&format!("supervise-{name}"));
    own::in_phase(&dir)
}

/// Record `command` in `p`'s log as a write that stands alone, as the
/// supervisor writes (`Project::run`).
fn run(p: &Project, command: &Command) -> Result<(), crate::project::CliError> {
    p.run(command).map(|_| ())
}

/// The one builder these tests supervise.
fn rook() -> Vec<Seat> {
    vec![Seat {
        name: name("rook"),
        role: Role::Builder,
    }]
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
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    )
    .unwrap();
}

fn run_stop(p: &Project, seat: &str) {
    run_stop_resetting(p, seat, None);
}

/// Record the stop of `seat`'s run, with the time its usage limit
/// resets where `resets_at` gives one.
fn run_stop_resetting(p: &Project, seat: &str, resets_at: Option<u64>) {
    run_stop_as(p, seat, resets_at, false);
}

/// Record the stop of `seat`'s run as one that ended because its agent
/// tool could not reach its service, and give the time of that stop as
/// the log has it.
fn run_stop_unreachable(p: &Project, seat: &str) -> u64 {
    run_stop_as(p, seat, None, true);
    let l = p.load().unwrap();
    l.event(latest_stop(&l.log, &name(seat)).unwrap())
        .unwrap()
        .at
}

/// Record the stop of `seat`'s run with what a stop records of how its
/// run ended: `resets_at` and `unreachable`, as `Command::RunStop` takes
/// them.
fn run_stop_as(p: &Project, seat: &str, resets_at: Option<u64>, unreachable: bool) {
    run(
        p,
        &Command::RunStop {
            seat: name(seat),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
            resets_at,
            ended_at: None,
            held_back_until: None,
            unreachable,
            usage_limit: None,
        },
    )
    .unwrap();
}

fn person(p: &Project, command: fn(Vec<AgentName>, Actor) -> Command, seat: &str) {
    run(p, &command(vec![name(seat)], Actor::Person)).unwrap();
}

fn up(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Up {
        seats,
        finish: false,
        actor,
    }
}

fn pause(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Pause {
        seats,
        at: StopAt::Claim,
        actor,
    }
}

fn resume(seats: Vec<AgentName>, actor: Actor) -> Command {
    Command::Resume { seats, actor }
}

/// What the outside answers where a test says nothing of it: every run's
/// process alive, no checks or merge of a seat's running, no latest run
/// stopped, the process of every merge in the line alive, no check
/// that runs after merges, the look at the start of the epoch, and no
/// seat holding back near its usage limit. A test gives only the
/// answers it is about, and takes the rest from here (`..QUIET`).
const QUIET: Looks<'static> = Looks {
    alive: &|_| true,
    working: &|_| false,
    stopped: &|_, _, _| None,
    merging: &|_| true,
    after_merge: AfterMerge::NONE,
    now: 0,
    held: &|_| None,
};

/// The plan with every run's process `alive` or not and every latest
/// run stopped for `stopped`, for the log as `p` holds it.
fn plan_of(
    p: &Project,
    happened: Happened,
    wait_for_work: bool,
    alive: bool,
    stopped: Option<StopReason>,
) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        wait_for_work,
        SpotScope::Off,
        happened,
        &Looks {
            alive: &|_| alive,
            stopped: &|_, _, _| stopped,
            ..QUIET
        },
    )
}

/// The acts of the plan for a log that moved, with runs alive and the
/// latest run stopped for want of work.
fn acts(p: &Project) -> Vec<Act> {
    plan_of(p, Happened::Log, true, true, Some(StopReason::NothingLeft)).acts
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
        plan_of(&p, Happened::Log, false, true, Some(StopReason::NoResult)).acts,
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
            about: None,
        },
    )
    .unwrap();
    assert!(
        plan_of(&p, Happened::Log, false, true, Some(StopReason::SetupFault))
            .acts
            .is_empty()
    );
}

/// The plan at `now` for a log that holds rook's run stopped on its
/// usage limit, every run's process alive, with `wait_for_work` and
/// whether rook's work runs (`working`) as given.
fn limit_plan(
    p: &Project,
    happened: Happened,
    now: u64,
    wait_for_work: bool,
    working: bool,
) -> Plan {
    plan_at(
        p,
        happened,
        now,
        wait_for_work,
        working,
        StopReason::UsageLimit,
    )
}

/// The plan at `now` for a log that holds rook's run stopped because its
/// agent tool could not reach its service, with the rest as
/// [`limit_plan`] takes it.
fn reach_plan(
    p: &Project,
    happened: Happened,
    now: u64,
    wait_for_work: bool,
    working: bool,
) -> Plan {
    plan_at(
        p,
        happened,
        now,
        wait_for_work,
        working,
        StopReason::Unreachable,
    )
}

/// The plan at `now` for the log as `p` holds it, rook's latest run
/// having stopped for `stopped`, every run's process alive, with
/// `wait_for_work` and whether rook's work runs (`working`) as given.
fn plan_at(
    p: &Project,
    happened: Happened,
    now: u64,
    wait_for_work: bool,
    working: bool,
    stopped: StopReason,
) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        wait_for_work,
        SpotScope::Off,
        happened,
        &Looks {
            stopped: &|_, _, _| Some(stopped),
            working: &|_| working,
            now,
            ..QUIET
        },
    )
}

/// What a duration is in the log's milliseconds.
fn millis(wait: Duration) -> u64 {
    u64::try_from(wait.as_millis()).unwrap()
}

/// rook's run started and stopped on its usage limit, which resets an
/// hour after now, as the log's times go: that reset.
fn stopped_on_limit(p: &Project) -> u64 {
    let reset = crate::project::now_millis() + 3_600_000;
    run_start(p, "rook");
    run_stop_resetting(p, "rook", Some(reset));
    reset
}

#[test]
fn a_seat_stopped_on_its_limit_is_started_again_once_the_limit_resets() {
    let p = project("limit-reset");
    let reset = stopped_on_limit(&p);
    for happened in [Happened::Log, Happened::Time] {
        // A minute before: nothing yet, a look again at the reset, and
        // the supervisor does not end.
        let before = limit_plan(&p, happened, reset - 60_000, true, false);
        assert!(before.acts.is_empty(), "{happened:?}");
        assert_eq!(
            before.look_again,
            Some(Duration::from_secs(60)),
            "{happened:?}"
        );
        assert!(!before.end, "{happened:?}");
        // An hour before, the look again is no further off than a
        // minute, so that time the machine slept is not waited out.
        assert_eq!(
            limit_plan(&p, happened, reset - 3_600_000, true, false).look_again,
            Some(RESET_LOOK),
            "{happened:?}"
        );
        // At the reset, and after it, the seat is started.
        for now in [reset, reset + 1] {
            assert_eq!(
                limit_plan(&p, happened, now, true, false).acts,
                start(Rule::LimitReset),
                "{happened:?} at {now}"
            );
        }
    }
    // Started, it is running and not started again for the same stop.
    run_start(&p, "rook");
    assert!(
        limit_plan(&p, Happened::Log, reset, true, false)
            .acts
            .is_empty()
    );
}

#[test]
fn a_limit_s_reset_starts_nothing_without_the_wait_for_work() {
    let p = project("limit-no-wait");
    let reset = stopped_on_limit(&p);
    let plan = limit_plan(&p, Happened::Log, reset, false, false);
    assert!(plan.acts.is_empty());
    assert_eq!(plan.look_again, None);
    assert!(plan.end);
}

#[test]
fn a_limit_with_no_reset_recorded_leaves_the_seat_to_the_person() {
    let p = project("limit-unknown");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    let plan = limit_plan(&p, Happened::Log, u64::MAX, true, false);
    assert!(plan.acts.is_empty());
    assert_eq!(plan.look_again, None);
    assert!(plan.end);
}

#[test]
fn a_reset_no_later_than_its_stop_is_read_as_none() {
    let p = project("limit-past");
    run_start(&p, "rook");
    run_stop_resetting(&p, "rook", Some(1));
    let plan = limit_plan(&p, Happened::Log, u64::MAX, true, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);
    assert_eq!(restart(&p.load().unwrap(), &name("rook"), true), None);
}

#[test]
fn a_seat_whose_tool_could_not_reach_its_service_is_started_again_after_a_wait() {
    let p = project("reach-again");
    run_start(&p, "rook");
    let stop = run_stop_unreachable(&p, "rook");
    let due = stop + millis(REACH_FIRST);
    assert_eq!(
        restart(&p.load().unwrap(), &name("rook"), true),
        Some(Restart {
            at: due,
            rule: Rule::Reach
        })
    );
    for happened in [Happened::Log, Happened::Time] {
        // A second before: nothing yet, a look again when the wait is
        // over, and the supervisor does not end.
        let before = reach_plan(&p, happened, due - 1000, true, false);
        assert!(before.acts.is_empty(), "{happened:?}");
        assert_eq!(
            before.look_again,
            Some(Duration::from_secs(1)),
            "{happened:?}"
        );
        assert!(!before.end, "{happened:?}");
        // When the wait is over, and after it, the seat is started.
        for now in [due, due + 1] {
            assert_eq!(
                reach_plan(&p, happened, now, true, false).acts,
                start(Rule::Reach),
                "{happened:?} at {now}"
            );
        }
    }
    // Started, it is running and not started again for the same stop.
    run_start(&p, "rook");
    assert!(
        reach_plan(&p, Happened::Log, due, true, false)
            .acts
            .is_empty()
    );
}

#[test]
fn the_wait_after_each_run_in_a_row_that_reached_nothing_doubles_to_the_longest() {
    assert_eq!(reach_wait(0), None);
    assert_eq!(reach_wait(1), Some(REACH_FIRST));
    assert_eq!(reach_wait(2), Some(REACH_FIRST * 2));
    assert_eq!(reach_wait(5), Some(REACH_FIRST * 16));
    // The sixth would be 32 times the first, which is past the longest.
    assert!(REACH_FIRST * 32 > REACH_LONGEST);
    assert_eq!(reach_wait(6), Some(REACH_LONGEST));
    assert_eq!(reach_wait(REACH_ATTEMPTS), Some(REACH_LONGEST));
    assert_eq!(reach_wait(REACH_ATTEMPTS + 1), None);
    assert_eq!(reach_wait(u32::MAX), None);

    // From the log: the second such run in a row waits twice the first.
    let p = project("reach-longer");
    run_start(&p, "rook");
    run_stop_unreachable(&p, "rook");
    run_start(&p, "rook");
    let second = run_stop_unreachable(&p, "rook");
    assert_eq!(
        restart(&p.load().unwrap(), &name("rook"), true).map(|r| r.at),
        Some(second + millis(REACH_FIRST * 2))
    );
}

#[test]
fn a_run_that_ended_another_way_is_not_started_again_and_ends_the_row() {
    let p = project("reach-other");
    run_start(&p, "rook");
    run_stop_unreachable(&p, "rook");
    // The next run reaches its service and stops as any run does: this
    // rule starts nothing after it.
    run_start(&p, "rook");
    run_stop(&p, "rook");
    assert_eq!(restart(&p.load().unwrap(), &name("rook"), true), None);
    let plan = plan_at(&p, Happened::Log, u64::MAX, true, false, StopReason::Error);
    assert!(plan.acts.is_empty());
    assert!(plan.end);
    // A run after it that reaches nothing is the first of its row.
    run_start(&p, "rook");
    let stop = run_stop_unreachable(&p, "rook");
    assert_eq!(
        restart(&p.load().unwrap(), &name("rook"), true).map(|r| r.at),
        Some(stop + millis(REACH_FIRST))
    );
}

#[test]
fn past_its_attempts_a_seat_waits_for_the_person_whose_ris_up_gives_them_anew() {
    let p = project("reach-bound");
    for _ in 0..REACH_ATTEMPTS {
        run_start(&p, "rook");
        run_stop_unreachable(&p, "rook");
    }
    // The last run that is followed by another.
    assert!(restart(&p.load().unwrap(), &name("rook"), true).is_some());
    run_start(&p, "rook");
    run_stop_unreachable(&p, "rook");
    assert_eq!(restart(&p.load().unwrap(), &name("rook"), true), None);
    let plan = reach_plan(&p, Happened::Log, u64::MAX, true, false);
    assert!(plan.acts.is_empty());
    assert_eq!(plan.look_again, None);
    assert!(plan.end);
    // The person brings the seat up, and its run reaches nothing again:
    // the first of a new row.
    person(&p, up, "rook");
    run_start(&p, "rook");
    let stop = run_stop_unreachable(&p, "rook");
    assert_eq!(
        restart(&p.load().unwrap(), &name("rook"), true),
        Some(Restart {
            at: stop + millis(REACH_FIRST),
            rule: Rule::Reach
        })
    );
}

#[test]
fn a_service_not_reached_starts_no_seat_where_a_limit_s_reset_would_not() {
    let p = project("reach-no-wait");
    run_start(&p, "rook");
    run_stop_unreachable(&p, "rook");
    // Without the wait for work.
    let plan = reach_plan(&p, Happened::Log, u64::MAX, false, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);
    // While its work runs, at any look.
    for happened in [Happened::Log, Happened::Time] {
        assert!(
            reach_plan(&p, happened, u64::MAX, true, true)
                .acts
                .is_empty(),
            "{happened:?}"
        );
    }

    let paused = project("reach-paused");
    run_start(&paused, "rook");
    run_stop_unreachable(&paused, "rook");
    person(&paused, pause, "rook");
    person(&paused, resume, "rook");
    let plan = reach_plan(&paused, Happened::Log, u64::MAX, true, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);

    let closed = project("reach-closed");
    run_start(&closed, "rook");
    run_stop_unreachable(&closed, "rook");
    run(&closed, &Command::PhaseClose).unwrap();
    let plan = reach_plan(&closed, Happened::Log, u64::MAX, true, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);
}

#[test]
fn a_run_stopped_while_its_seat_held_back_is_started_again_when_the_hold_ends() {
    let p = project("held-back-stop");
    let until = crate::project::now_millis() + 3_600_000;
    run_start(&p, "rook");
    run(
        &p,
        &Command::RunStop {
            seat: name("rook"),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
            resets_at: None,
            ended_at: None,
            held_back_until: Some(until),
            unreachable: false,
            usage_limit: None,
        },
    )
    .unwrap();
    assert_eq!(
        restart(&p.load().unwrap(), &name("rook"), true),
        Some(Restart {
            at: until,
            rule: Rule::LimitReset
        })
    );
    let before = limit_plan(&p, Happened::Time, until - 60_000, true, false);
    assert!(before.acts.is_empty());
    assert!(!before.end);
    assert_eq!(
        limit_plan(&p, Happened::Time, until, true, false).acts,
        start(Rule::LimitReset)
    );
}

#[test]
fn a_seat_that_holds_back_with_nothing_in_hand_is_started_by_no_rule_until_its_hold_ends() {
    let p = project("held-back");
    person(&p, up, "rook");
    let until = 7_200_000;
    let held = |now: u64| {
        plan(
            &p.load().unwrap(),
            &rook(),
            true,
            SpotScope::Off,
            Happened::Log,
            &Looks {
                stopped: &|_, _, _| Some(StopReason::NothingLeft),
                now,
                held: &|_| (now < until).then_some(until),
                ..QUIET
            },
        )
    };
    // Held back: brought up, it is not started, and the supervisor
    // looks again by the hold's end, with every rule, and does not end.
    let during = held(until - 30_000);
    assert!(during.acts.is_empty(), "{:?}", during.acts);
    assert_eq!(during.look_again, Some(Duration::from_secs(30)));
    assert!(during.every_rule_again);
    assert!(!during.end);
    // Its hold over, the rule that was due starts it.
    assert_eq!(held(until).acts, start(Rule::BroughtUp));
}

/// The plan at `now` for the log as `p` holds it, every run's process
/// alive, rook's latest run stopped for `stopped`, and rook holding back
/// near its usage limit until `until`.
fn held_plan(p: &Project, happened: Happened, now: u64, stopped: StopReason, until: u64) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        happened,
        &Looks {
            stopped: &|_, _, _| Some(stopped),
            now,
            held: &|_| (now < until).then_some(until),
            ..QUIET
        },
    )
}

/// A seat that holds back finishes what it has: the merge of the item it
/// finished refused, it is started to fix it, and not left until its
/// window resets.
#[test]
fn a_seat_that_holds_back_is_started_when_its_finished_item_s_merge_is_refused() {
    let p = holding("held-refused", true);
    run(
        &p,
        &Command::MergeRefused {
            item: ItemId(1),
            reason: ris_core::primitives::MergeReason::Check,
        },
    )
    .unwrap();
    let plan = held_plan(&p, Happened::Log, 0, StopReason::NothingLeft, u64::MAX);
    assert_eq!(plan.acts, hand_start(Wake::Refused));
}

/// A seat that holds back, whose one item is handed over and waits for
/// its merge, is not started for new work: the item needs nothing of it,
/// and its claim of the new work would be refused. Its merge refused, it
/// is started to put the item right.
#[test]
fn a_seat_that_holds_back_with_its_item_in_the_merge_line_is_started_for_no_new_work() {
    let p = project("held-merge-line");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    hand_over(&p);
    own::finish(&p, ItemId(1), name("rook"));
    run_stop(&p, "rook");
    add_item(&p, "new work");
    let until = 7_200_000;
    assert_eq!(
        held_plan(&p, Happened::Log, until, StopReason::NothingLeft, until).acts,
        start(Rule::NewWork),
        "not held, its new work starts it"
    );
    let during = held_plan(&p, Happened::Log, 0, StopReason::NothingLeft, until);
    assert!(during.acts.is_empty(), "{:?}", during.acts);
    run(
        &p,
        &Command::MergeRefused {
            item: ItemId(1),
            reason: ris_core::primitives::MergeReason::Check,
        },
    )
    .unwrap();
    assert_eq!(
        held_plan(&p, Happened::Log, 0, StopReason::NothingLeft, until).acts,
        hand_start(Wake::Refused)
    );
}

/// A seat that holds back, whose run stopped on its tool's limit with an
/// item claimed, is started at the limit's reset to finish it, though a
/// window of its own threshold still holds it back.
#[test]
fn a_seat_that_holds_back_with_an_item_claimed_is_started_at_its_limit_s_reset() {
    let p = project("held-limit-claimed");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    let reset = crate::project::now_millis() + 3_600_000;
    run_stop_resetting(&p, "rook", Some(reset));
    for happened in [Happened::Log, Happened::Time] {
        assert_eq!(
            held_plan(&p, happened, reset, StopReason::UsageLimit, u64::MAX).acts,
            start(Rule::LimitReset),
            "{happened:?}"
        );
    }
}

/// A seat that holds back with nothing in hand is started for no new
/// work: neither brought up nor with new work in its queue, until its
/// hold ends.
#[test]
fn a_seat_that_holds_back_with_nothing_in_hand_is_started_for_no_new_work() {
    let p = project("held-new-work");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    add_item(&p, "new work");
    let until = 7_200_000;
    assert_eq!(
        held_plan(&p, Happened::Log, until, StopReason::NothingLeft, until).acts,
        start(Rule::NewWork),
        "not held, its new work starts it"
    );
    let during = held_plan(&p, Happened::Log, 0, StopReason::NothingLeft, until);
    assert!(during.acts.is_empty(), "{:?}", during.acts);
    assert!(!during.end);
    person(&p, up, "rook");
    let brought = held_plan(&p, Happened::Log, 0, StopReason::NothingLeft, until);
    assert!(brought.acts.is_empty(), "{:?}", brought.acts);
}

#[test]
fn a_pause_or_a_failed_start_after_the_limit_ends_its_wait() {
    let paused = project("limit-paused");
    let reset = stopped_on_limit(&paused);
    person(&paused, pause, "rook");
    person(&paused, resume, "rook");
    let plan = limit_plan(&paused, Happened::Log, reset, true, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);

    let faulted = project("limit-faulted");
    let reset = stopped_on_limit(&faulted);
    let what = faulted.text("what", "nowhere to work").unwrap();
    run(
        &faulted,
        &Command::SetupFault {
            seat: name("rook"),
            what,
            about: None,
        },
    )
    .unwrap();
    assert!(
        limit_plan(&faulted, Happened::Log, reset, true, false)
            .acts
            .is_empty()
    );
}

#[test]
fn a_limit_s_reset_starts_nothing_once_its_phase_has_closed() {
    let p = project("limit-closed");
    let reset = stopped_on_limit(&p);
    run(&p, &Command::PhaseClose).unwrap();
    let plan = limit_plan(&p, Happened::Log, reset, true, false);
    assert!(plan.acts.is_empty());
    assert!(plan.end);
}

#[test]
fn a_limit_s_reset_starts_no_seat_while_its_work_runs() {
    let p = project("limit-working");
    let reset = stopped_on_limit(&p);
    for happened in [Happened::Log, Happened::Time] {
        assert!(
            limit_plan(&p, happened, reset, true, true).acts.is_empty(),
            "{happened:?}"
        );
    }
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
    let at_stop = |l: &Loaded, _: crate::fault::Fault, _: &AgentName| {
        (l.state.len == stop).then_some(StopReason::NothingLeft)
    };
    let plan = plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        Happened::Log,
        &Looks {
            stopped: &at_stop,
            ..QUIET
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
        plan_of(
            &p,
            Happened::Log,
            false,
            true,
            Some(StopReason::NothingLeft)
        )
        .acts
        .is_empty()
    );
    // Only after a stop it waits after: not a usage limit, a setup
    // fault or a run that ended otherwise.
    for reason in [
        StopReason::UsageLimit,
        StopReason::SetupFault,
        StopReason::NoResult,
        StopReason::Paused,
    ] {
        assert!(
            plan_of(&p, Happened::Log, true, true, Some(reason))
                .acts
                .is_empty(),
            "{reason:?}"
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
    // Each latest run stopped for want of work, and its process alive.
    let ends_now = |p: &Project, wait_for_work: bool| {
        plan_of(
            p,
            Happened::Log,
            wait_for_work,
            true,
            Some(StopReason::NothingLeft),
        )
        .end
    };
    // A seat that never ran waits for nothing: only `ris up` starts it.
    assert!(ends_now(&p, true));
    // A seat brought up and not started keeps it, and so does a run in
    // the log.
    person(&p, up, "rook");
    assert!(!ends_now(&p, false));
    run_start(&p, "rook");
    assert!(!ends_now(&p, false));
    // A seat that stopped for want of work keeps it while it waits.
    run_stop(&p, "rook");
    assert!(!ends_now(&p, true));
    assert!(ends_now(&p, false));
    // Paused after its stop, it waits no more, and a resume does not
    // bring the wait back.
    person(&p, pause, "rook");
    assert!(ends_now(&p, true));
    person(&p, resume, "rook");
    assert!(ends_now(&p, true));
    // A run after the resume begins a wait of its own, which a closed
    // phase ends.
    run_start(&p, "rook");
    run_stop(&p, "rook");
    assert!(!ends_now(&p, true));
    run(&p, &Command::PhaseClose).unwrap();
    assert!(ends_now(&p, true));
}

/// `project`, with rook in its configuration as a builder the
/// supervisor starts, and `[runner] wait_for_work` on as `ris init`
/// writes it.
fn configured(name: &str) -> Project {
    let p = project(name);
    let config = p.root.join(crate::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    crate::project::writes::with_file(
        &p,
        "config.toml",
        &format!(
            "{}\n\n[agents.rook]\nrole = \"builder\"\nrunner = \"claude\"\n",
            text.trim_end()
        ),
    )
}

/// A run of `seat` that starts and finishes normally, with the file its
/// output goes to, as the runner leaves it; `between` is done while it
/// runs.
fn ran(p: &Project, seat: &str, between: impl FnOnce()) {
    run_start(p, seat);
    let started = p.load().unwrap().log.last().unwrap().seq;
    std::fs::create_dir_all(p.runs_dir()).unwrap();
    std::fs::write(
        crate::runner::run_file(&p.runs_dir(), seat, started),
        "{\"type\":\"result\",\"is_error\":false,\"result\":\"done\"}\n",
    )
    .unwrap();
    between();
    run_stop(p, seat);
}

/// Whether `ris status` has rook waiting for work, and whether it says
/// a supervisor is due, with the log as `p` holds it.
fn status_waits(p: &Project) -> (bool, bool) {
    let l = p.load().unwrap();
    (
        crate::status::waits(p, &l, "rook"),
        crate::status::supervisor(p, &l).due,
    )
}

/// The plan for the log as `p` holds it, with every run's process alive
/// and the stop reasons `ris status` reads.
fn status_plan(p: &Project) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        Happened::Log,
        &Looks {
            stopped: &crate::status::stop_reason_in(p),
            ..QUIET
        },
    )
}

#[test]
fn ris_status_reads_a_pause_s_end_of_a_wait_as_the_supervisor_does() {
    // A seat that stopped for want of work, then paused and resumed.
    let p = configured("status-pause");
    ran(&p, "rook", || {});
    assert_eq!(status_waits(&p), (true, true));
    person(&p, pause, "rook");
    person(&p, resume, "rook");
    add_item(&p, "work new to it");
    assert_eq!(status_waits(&p), (false, false));
    let plan = status_plan(&p);
    assert!(plan.acts.is_empty() && plan.end, "{plan:?}");

    // A seat brought up, then paused and resumed before its start.
    let p = configured("status-up-pause");
    person(&p, up, "rook");
    assert_eq!(status_waits(&p), (false, true));
    person(&p, pause, "rook");
    person(&p, resume, "rook");
    assert_eq!(status_waits(&p), (false, false));
    let plan = status_plan(&p);
    assert!(plan.acts.is_empty() && plan.end, "{plan:?}");
}

#[test]
fn a_run_that_stops_while_its_seat_is_paused_waits_for_nothing_after_a_resume() {
    let p = configured("stop-paused");
    ran(&p, "rook", || person(&p, pause, "rook"));
    person(&p, resume, "rook");
    add_item(&p, "work new to it");
    let l = p.load().unwrap();
    let stop = latest_stop(&l.log, &name("rook")).unwrap();
    let at_stop = l.as_at(stop, SpotScope::Off).unwrap();
    assert_eq!(
        crate::status::stop_reason_in(&p)(&at_stop, crate::fault::Fault::Clear, &name("rook")),
        Some(StopReason::Paused)
    );
    assert_eq!(status_waits(&p), (false, false));
    assert!(status_plan(&p).acts.is_empty());
}

#[test]
fn a_seat_is_due_while_it_runs_is_brought_up_or_waits() {
    let p = project("due");
    let due_now =
        |p: &Project, waiting: bool| due(&p.load().unwrap(), &rook(), &|_| waiting, &|_| false);
    assert!(!due_now(&p, false));
    assert!(due_now(&p, true));
    person(&p, up, "rook");
    assert!(due_now(&p, false));
    run_start(&p, "rook");
    assert!(due_now(&p, false));
    run_stop(&p, "rook");
    assert!(!due_now(&p, false));
    assert!(due(&p.load().unwrap(), &rook(), &|_| false, &|_| true));
}

/// rook paused, going as far as `at`.
fn pause_at(p: &Project, at: StopAt) {
    run(
        p,
        &Command::Pause {
            seats: vec![name("rook")],
            at,
            actor: Actor::Person,
        },
    )
    .unwrap();
}

/// The acts of the plan for a time to look again, with rook's run
/// `alive` or not and checks or a merge of its `working` or not.
fn acts_ending(p: &Project, alive: bool, working: bool) -> Vec<Act> {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        Happened::Time,
        &Looks {
            alive: &|_| alive,
            working: &|_| working,
            ..QUIET
        },
    )
    .acts
}

/// A seat brought down at once ends itself (`crate::process`): the
/// supervisor signals nothing, and records the stop of its run once the
/// run's process is gone, however far the seat was brought down.
#[test]
fn a_seat_brought_down_at_once_is_ended_by_no_act_and_its_gone_run_is_recorded() {
    let p = project("down-now");
    run_start(&p, "rook");
    // Its run gone, the stop is recorded, whether or not checks of its
    // still run.
    let stop = vec![Act::RecordStop(name("rook"), Rule::GoneRun)];
    for at in [StopAt::Claim, StopAt::Commit, StopAt::Now] {
        pause_at(&p, at);
        assert_eq!(acts_ending(&p, true, true), vec![], "{at:?}");
        assert_eq!(acts_ending(&p, true, false), vec![], "{at:?}");
        assert_eq!(acts_ending(&p, false, true), stop, "{at:?}");
        assert_eq!(acts_ending(&p, false, false), stop, "{at:?}");
    }
    // Its run stopped: checks of its still running keep the supervisor
    // alive; with none, nothing is left to do.
    run_stop(&p, "rook");
    assert_eq!(acts_ending(&p, false, true), vec![]);
    // The end of work writes nothing to the log, so the supervisor looks
    // again in time, with no run in the log to make it.
    let looks = |working: bool| {
        plan(
            &p.load().unwrap(),
            &rook(),
            true,
            SpotScope::Off,
            Happened::Log,
            &Looks {
                alive: &|_| false,
                working: &|_| working,
                ..QUIET
            },
        )
    };
    assert_eq!(looks(true).look_again, Some(RUN_LOOK));
    assert!(!looks(true).end);
    assert_eq!(looks(false).look_again, None);
}

#[test]
fn a_seat_brought_up_to_finish_is_started_though_it_was_paused() {
    let p = project("finish");
    pause_at(&p, StopAt::Commit);
    run(
        &p,
        &Command::Up {
            seats: vec![name("rook")],
            finish: true,
            actor: Actor::Person,
        },
    )
    .unwrap();
    assert_eq!(acts(&p), start(Rule::BroughtUp));
}

/// I-1, claimed by rook.
fn claim(p: &Project) {
    run(
        p,
        &Command::Claim {
            item: ItemId(1),
            agent: name("rook"),
        },
    )
    .unwrap();
}

/// A message from the person to `to`, about `about`.
fn send(p: &Project, to: &str, about: Option<u32>) {
    let body = p.text("body", "a word").unwrap();
    run(
        p,
        &Command::MessageSend {
            from: Actor::Person,
            to: name(to),
            kind: ris_core::primitives::MessageKind::Handoff,
            about: about.map(ItemId),
            body,
        },
    )
    .unwrap();
}

/// A project where rook ran, claimed I-1 and stopped holding it, and ran
/// once more holding it, so that its item in hand has had its run
/// (`Wake::Once` is spent) and only what it waits for starts it.
fn holding(project_name: &str, finished: bool) -> Project {
    let p = project(project_name);
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    if finished {
        own::finish(&p, ItemId(1), name("rook"));
    }
    run_stop(&p, "rook");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    assert!(acts(&p).is_empty(), "nothing has come yet");
    p
}

fn hand_start(wake: Wake) -> Vec<Act> {
    start(Rule::Hand(wake))
}

/// rook hands I-1 over (`ris done`).
fn hand_over(p: &Project) {
    run(
        p,
        &Command::HandOver {
            item: ItemId(1),
            by: name("rook"),
            commit: ris_core::ids::CommitHash("abc".to_owned()),
        },
    )
    .unwrap();
}

/// A check of I-1 that ran and failed.
fn check_failed(p: &Project) {
    let evidence = p.evidence.put(b"check: test\nexit: 1\n").unwrap();
    run(
        p,
        &Command::CheckRan {
            item: ItemId(1),
            check: ris_core::ids::CheckId("test".to_owned()),
            passed: false,
            evidence,
        },
    )
    .unwrap();
}

/// The plan for a log that moved, with rook's work running or not.
fn plan_working(p: &Project, working: bool) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        Happened::Log,
        &Looks {
            working: &|_| working,
            stopped: &|_, _, _| Some(StopReason::Holding),
            // A hand-over's merge is made by its work.
            merging: &|_| working,
            ..QUIET
        },
    )
}

/// A project where rook claimed I-1 in a run, handed it over and its
/// session ended, `more` items beside it in the queue.
fn handed_over(name: &str, more: usize) -> Project {
    let p = project(name);
    add_item(&p, "the work");
    (0..more).for_each(|_| add_item(&p, "more work"));
    run_start(&p, "rook");
    claim(&p);
    hand_over(&p);
    run_stop(&p, "rook");
    p
}

#[test]
fn a_seat_that_handed_its_item_over_is_not_started_until_what_comes_of_it() {
    let p = handed_over("handed", 0);
    // Nothing starts it at once, nor while its work runs: not the item
    // it took up in that run, which ris carries.
    assert!(plan_working(&p, false).acts.is_empty());
    assert!(plan_working(&p, true).acts.is_empty());
    check_failed(&p);
    assert!(
        plan_working(&p, true).acts.is_empty(),
        "not while its work still runs"
    );
    assert_eq!(plan_working(&p, false).acts, hand_start(Wake::Failed));
}

/// A hand-over whose merge was asked for and then left the line of
/// merges, its process gone, starts the seat: nothing else would come of
/// its work.
#[test]
fn a_hand_over_whose_merge_left_the_line_starts_the_seat() {
    let p = handed_over("left-line", 0);
    own::finish(&p, ItemId(1), name("rook"));
    run(
        &p,
        &Command::MergeAsked {
            item: ItemId(1),
            seat: name("rook"),
        },
    )
    .unwrap();
    assert!(
        plan_working(&p, true).acts.is_empty(),
        "not while its merge goes"
    );
    run(&p, &Command::MergeLeft { item: ItemId(1) }).unwrap();
    assert_eq!(plan_working(&p, false).acts, hand_start(Wake::Left));
}

#[test]
fn a_check_that_failed_before_the_session_ended_starts_the_seat() {
    let p = project("failed-early");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    hand_over(&p);
    check_failed(&p);
    run_stop(&p, "rook");
    assert_eq!(plan_working(&p, false).acts, hand_start(Wake::Failed));
}

#[test]
fn a_merge_that_landed_starts_the_seat_only_where_it_has_more_to_take() {
    let landed = |project_name: &str, more: usize| {
        let p = handed_over(project_name, more);
        own::finish(&p, ItemId(1), name("rook"));
        run(
            &p,
            &Command::Merge {
                item: ItemId(1),
                commit: ris_core::ids::CommitHash("abc".to_owned()),
                lines: None,
            },
        )
        .unwrap();
        plan_working(&p, false).acts
    };
    assert!(landed("landed-alone", 0).is_empty());
    assert_eq!(landed("landed-more", 1), hand_start(Wake::Merged));
}

/// A merge that landed and starts nothing does not hide what comes after
/// it: a message about the item, sent after its merge, starts the seat.
#[test]
fn a_message_after_a_merge_that_starts_nothing_starts_the_seat() {
    let p = handed_over("told-after-merge", 0);
    own::finish(&p, ItemId(1), name("rook"));
    run(
        &p,
        &Command::Merge {
            item: ItemId(1),
            commit: ris_core::ids::CommitHash("abc".to_owned()),
            lines: None,
        },
    )
    .unwrap();
    assert!(plan_working(&p, false).acts.is_empty(), "the merge alone");
    send(&p, "rook", Some(1));
    assert_eq!(plan_working(&p, false).acts, hand_start(Wake::Told));
}

/// The plan after `happened`, with rook's run stopped for `stopped`, its
/// checks or merge `working` or not, and the process of a merge in the
/// line `merging` or not.
fn plan_handed(
    p: &Project,
    happened: Happened,
    stopped: StopReason,
    working: bool,
    merging: bool,
) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        happened,
        &Looks {
            alive: &|_| false,
            working: &|_| working,
            stopped: &|_, _, _| Some(stopped),
            merging: &|_| merging,
            ..QUIET
        },
    )
}

/// The supervisor stays while a hand-over's work is open, its seat
/// stopped: while the item's checks run, and while its merge waits in
/// the line or is made; it ends once that work has ended and nothing new
/// is in a queue. The seat's run ended as one that waits for nothing
/// (`ended`), so that only the work keeps it.
#[test]
fn the_supervisor_does_not_end_while_a_hand_over_s_work_is_open() {
    let p = handed_over("ends-after-work", 0);
    for happened in [Happened::Log, Happened::Time] {
        let checks_run = plan_handed(&p, happened, StopReason::NoResult, true, false);
        assert!(!checks_run.end, "{happened:?}: {checks_run:?}");
        assert_eq!(checks_run.look_again, Some(RUN_LOOK), "{happened:?}");
    }
    own::finish(&p, ItemId(1), name("rook"));
    run(
        &p,
        &Command::MergeAsked {
            item: ItemId(1),
            seat: name("rook"),
        },
    )
    .unwrap();
    for happened in [Happened::Log, Happened::Time] {
        // Seen by the line alone, whether or not the seat's work is read
        // as running.
        let in_line = plan_handed(&p, happened, StopReason::NoResult, false, true);
        assert!(!in_line.end, "{happened:?}: {in_line:?}");
        assert!(in_line.acts.is_empty(), "{happened:?}: {in_line:?}");
    }
    run(
        &p,
        &Command::Merge {
            item: ItemId(1),
            commit: CommitHash("abc".to_owned()),
            lines: None,
        },
    )
    .unwrap();
    assert!(!plan_handed(&p, Happened::Log, StopReason::NoResult, true, false).end);
    let ended = plan_handed(&p, Happened::Log, StopReason::NoResult, false, false);
    assert!(ended.acts.is_empty() && ended.end, "{ended:?}");
    // A seat that stopped as one that waits keeps it, its queue empty.
    assert!(!plan_handed(&p, Happened::Log, StopReason::Holding, false, false).end);
}

/// The seats with something in their queue and no run: a builder with an
/// item ready, and not while it runs or is paused.
#[test]
fn a_seat_with_no_run_is_queued_with_what_its_queue_holds() {
    let p = project("queued");
    let queued = |p: &Project| crate::status::queued(&p.load().unwrap(), &rook());
    assert_eq!(queued(&p), vec![]);
    add_item(&p, "the work");
    let rook_has = vec![crate::status::Queued {
        seat: "rook".to_owned(),
        queue: vec!["I-1".to_owned()],
    }];
    assert_eq!(queued(&p), rook_has);
    run_start(&p, "rook");
    assert_eq!(queued(&p), vec![], "it runs");
    run_stop(&p, "rook");
    assert_eq!(queued(&p), rook_has);
    person(&p, pause, "rook");
    assert_eq!(queued(&p), vec![], "it is paused");
}

#[test]
fn the_look_after_work_that_ran_applies_every_rule() {
    let p = handed_over("look-again", 0);
    let working = plan_working(&p, true);
    assert_eq!(working.look_again, Some(RUN_LOOK));
    assert!(working.every_rule_again && !working.end);
    assert!(!plan_working(&p, false).every_rule_again);
}

#[test]
fn a_seat_whose_finished_item_s_merge_is_refused_is_started() {
    let p = holding("hand-refused", true);
    // A message to another seat about nothing of its is not it.
    send(&p, "wren", None);
    assert!(acts(&p).is_empty());
    run(
        &p,
        &Command::MergeRefused {
            item: ItemId(1),
            reason: ris_core::primitives::MergeReason::Check,
        },
    )
    .unwrap();
    assert_eq!(acts(&p), hand_start(Wake::Refused));
}

/// A substantive decision about I-1, raised by `by`, which sets it aside.
fn raise(p: &Project, by: &str) -> Result<(), crate::project::CliError> {
    let question = p.text("question", "which way?").unwrap();
    let options = vec![
        p.text("option", "this way").unwrap(),
        p.text("option", "that way").unwrap(),
    ];
    let rationale = p.text("rationale", "").unwrap();
    run(
        p,
        &Command::DecisionRaise {
            by: Actor::Agent(name(by)),
            about: Some(ItemId(1)),
            class: ris_core::primitives::DecisionClass::Substantive,
            question,
            options,
            recommended: 0,
            rationale,
        },
    )
}

/// D-1, taken by the person.
fn decide(p: &Project) {
    let rationale = p.text("rationale", "this way").unwrap();
    run(
        p,
        &Command::Decide {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: ris_core::command::Choice::Option(0),
            rationale,
        },
    )
    .unwrap();
}

#[test]
fn a_seat_whose_set_aside_item_s_decision_is_taken_is_started() {
    let p = project("hand-decided");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    raise(&p, "rook").unwrap();
    run_stop(&p, "rook");
    // Set aside, the item is not in hand: nothing starts the seat for it.
    assert!(acts(&p).is_empty());
    decide(&p);
    assert_eq!(acts(&p), hand_start(Wake::Decided));
}

/// `Hand::at` counts an item set aside on a decision as its author's,
/// which holds only while no seat but the one holding an item's claim
/// can set it aside on one. Released, the item cannot be set aside on a
/// decision by another seat; a seat that claims it afterwards is its
/// author, and the one that released it holds nothing of it.
#[test]
fn a_seat_that_released_an_item_holds_nothing_of_it_set_aside_after() {
    let p = project("hand-released");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    run(
        &p,
        &Command::Release {
            item: ItemId(1),
            by: Actor::Agent(name("rook")),
        },
    )
    .unwrap();
    assert!(
        raise(&p, "wren").is_err(),
        "a ready item is not set aside on a decision"
    );
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: name("wren"),
        },
    )
    .unwrap();
    raise(&p, "wren").unwrap();
    run_stop(&p, "rook");
    let l = p.load().unwrap();
    assert_eq!(Hand::at(&l.state, &name("rook")), Hand::default());
    // Taken, the decision makes I-1 ready, which is new work for any
    // seat; rook is not started for it as an item of its hand.
    decide(&p);
    assert_eq!(acts(&p), start(Rule::NewWork));
}

/// A hand-over is of the claim it was made under. wren hands I-1 over, a
/// check of it fails, and wren releases it; rook claims it in a run that
/// did not start holding it, and stops. rook's hand holds I-1 as claimed
/// and not handed over, so it is started for it once.
#[test]
fn a_hand_over_is_cleared_by_a_release_and_not_counted_for_the_next_claim() {
    let p = project("handed-released");
    add_item(&p, "the work");
    run_start(&p, "wren");
    let wren = Actor::Agent(name("wren"));
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: name("wren"),
        },
    )
    .unwrap();
    run(
        &p,
        &Command::HandOver {
            item: ItemId(1),
            by: name("wren"),
            commit: ris_core::ids::CommitHash("abc".to_owned()),
        },
    )
    .unwrap();
    check_failed(&p);
    run(
        &p,
        &Command::Release {
            item: ItemId(1),
            by: wren,
        },
    )
    .unwrap();
    run_stop(&p, "wren");
    assert!(p.load().unwrap().state.handed_over.is_empty());
    run_start(&p, "rook");
    claim(&p);
    run_stop(&p, "rook");
    let hand = Hand::at(&p.load().unwrap().state, &name("rook"));
    assert_eq!(hand.claimed, [ItemId(1)]);
    assert!(hand.handed.is_empty(), "wren's hand-over is not rook's");
    assert_eq!(acts(&p), hand_start(Wake::Once));
}

#[test]
fn an_item_set_aside_in_a_phase_that_closed_is_not_in_hand() {
    let p = project("hand-closed");
    add_item(&p, "the work");
    claim(&p);
    raise(&p, "rook").unwrap();
    let aside = |p: &Project| Hand::at(&p.load().unwrap().state, &name("rook")).aside;
    assert_eq!(aside(&p), [(ItemId(1), AsideOn::Decision(DecisionId(1)))]);
    // The close sends the item, still set aside, to the backlog.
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
    assert!(aside(&p).is_empty());
}

#[test]
fn a_seat_with_an_item_in_hand_is_started_by_a_message_about_it_or_to_it() {
    let p = holding("hand-told", false);
    send(&p, "wren", None);
    assert!(acts(&p).is_empty());
    send(&p, "rook", None);
    assert_eq!(acts(&p), hand_start(Wake::Told));
    let p = holding("hand-told-about", false);
    send(&p, "wren", Some(1));
    assert_eq!(acts(&p), hand_start(Wake::Told));
}

#[test]
fn a_seat_that_stops_with_an_item_in_hand_is_started_once_and_not_again() {
    let p = project("hand-once");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    run_stop(&p, "rook");
    assert_eq!(acts(&p), hand_start(Wake::Once));
    // Started for it, the run holds it from its start, and stops again
    // with it: an unrelated event does not start it again.
    run_start(&p, "rook");
    run_stop(&p, "rook");
    send(&p, "wren", None);
    assert!(acts(&p).is_empty());
    // Nor does a usage limit's stop, after which nothing waits.
    let p = project("hand-once-limit");
    add_item(&p, "the work");
    run_start(&p, "rook");
    claim(&p);
    run_stop(&p, "rook");
    assert!(
        plan_of(&p, Happened::Log, true, true, Some(StopReason::UsageLimit))
            .acts
            .is_empty()
    );
}

#[test]
fn ris_status_names_what_a_waiting_seat_s_items_wait_for() {
    let p = configured("hand-status");
    add_item(&p, "the work");
    ran(&p, "rook", || {
        claim(&p);
        own::finish(&p, ItemId(1), name("rook"));
    });
    let l = p.load().unwrap();
    let rook = &rook()[0];
    let w = waits(
        &l,
        rook,
        true,
        SpotScope::Off,
        &crate::status::stop_reason_in(&p),
    )
    .expect("it waits");
    let shown = crate::status::waiting_stop(&w, &rook.name);
    assert_eq!(
        shown.waits_on,
        ["a refusal of I-1's merge", "a message about I-1 or to rook"]
    );
    assert_eq!(
        crate::status::stop_said(&shown, Role::Builder),
        "waiting for an item to claim, a decision to follow up or one sent back to write again, \
         or a refusal of I-1's merge, or a message about I-1 or to rook"
    );
}

/// The plan with every run's process alive and the process of every
/// merge in the line `merging` or not.
fn plan_merging(p: &Project, happened: Happened, merging: bool) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        happened,
        &Looks {
            merging: &|_| merging,
            ..QUIET
        },
    )
}

/// A merge in the line whose process is gone has its leaving recorded,
/// at any look, since its process's end writes nothing; while a merge is
/// in the line the supervisor looks again and does not end. One whose
/// process is alive is left to end by itself.
#[test]
fn a_merge_in_the_line_whose_process_is_gone_has_its_leaving_recorded() {
    let p = project("gone-merge");
    assert!(plan_merging(&p, Happened::Log, false).end);
    add_item(&p, "an item to merge");
    let item = ItemId(1);
    claim(&p);
    own::finish(&p, ItemId(1), name("rook"));
    assert!(plan_merging(&p, Happened::Log, false).end);
    run(
        &p,
        &Command::MergeAsked {
            item,
            seat: name("rook"),
        },
    )
    .unwrap();
    for happened in [Happened::Log, Happened::Time] {
        let plan = plan_merging(&p, happened, false);
        assert!(
            matches!(
                plan.acts.as_slice(),
                [Act::LeaveLine(asked, Rule::GoneMerge)]
                    if asked.item == item && asked.seat == name("rook")
            ),
            "{happened:?}: {plan:?}"
        );
        assert_eq!(plan.look_again, Some(RUN_LOOK));
        assert!(!plan.end);
    }
    let alive = plan_merging(&p, Happened::Log, true);
    assert!(alive.acts.is_empty(), "{alive:?}");
    assert_eq!(alive.look_again, Some(RUN_LOOK));
    assert!(!alive.end);
    // Its leaving recorded, nothing is left of it.
    run(&p, &Command::MergeLeft { item }).unwrap();
    let after = plan_merging(&p, Happened::Log, false);
    assert!(after.acts.is_empty() && after.end, "{after:?}");
}

/// The plan for a log that moved, for `seats`, with every run alive and
/// no latest run stopped, and the checks that run after merges as given.
fn after_plan(p: &Project, seats: &[Seat], after_merge: AfterMerge) -> Plan {
    plan(
        &p.load().unwrap(),
        seats,
        false,
        SpotScope::Off,
        Happened::Log,
        &Looks {
            after_merge,
            ..QUIET
        },
    )
}

/// A run of e2e, which runs after merges, recorded on `on`.
fn e2e_ran(p: &Project, on: &CommitHash, passed: bool) {
    run(
        p,
        &Command::PhaseCheckRan {
            check: ris_core::ids::CheckId("e2e".to_owned()),
            commit: on.clone(),
            passed,
            evidence: ris_core::ids::EvidenceId(ris_core::ids::Hash([1; 32])),
            since: Vec::new(),
        },
    )
    .unwrap();
}

#[test]
fn a_run_of_the_checks_after_merges_is_started_until_one_has_run_on_the_head() {
    let p = project("after-merge-due");
    let checks = vec!["e2e".to_owned()];
    let tip = CommitHash("c1".to_owned());
    let looks = |running| AfterMerge {
        checks: &checks,
        tip: Some(&tip),
        running,
    };
    let due = after_plan(&p, &[], looks(false));
    assert_eq!(due.acts, vec![Act::RunAfterMerge]);
    assert!(!due.end);
    // While a run goes, none is started, and the supervisor stays to
    // start the next, looking again in case the run's process is killed.
    let going = after_plan(&p, &[], looks(true));
    assert!(going.acts.is_empty());
    assert!(!going.end);
    assert_eq!(going.look_again, Some(RUN_LOOK));
    // Once it has run on the head, nothing is left.
    e2e_ran(&p, &tip, false);
    let ran = after_plan(&p, &[], looks(false));
    assert!(ran.acts.is_empty());
    assert!(ran.end);
    // With no check that runs after merges, nothing is started.
    assert!(after_plan(&p, &[], AfterMerge::NONE).end);
}

#[test]
fn an_auditor_is_started_for_a_failure_after_merges_once() {
    let p = project("after-merge-auditor");
    let wren = vec![Seat {
        name: name("wren"),
        role: Role::Auditor,
    }];
    let tip = CommitHash("c1".to_owned());
    e2e_ran(&p, &tip, true);
    assert!(after_plan(&p, &wren, AfterMerge::NONE).acts.is_empty());
    e2e_ran(&p, &tip, false);
    assert_eq!(
        after_plan(&p, &wren, AfterMerge::NONE).acts,
        vec![Act::Start(name("wren"), Rule::CheckFailed)]
    );
    // A builder is not started for it.
    assert!(after_plan(&p, &rook(), AfterMerge::NONE).acts.is_empty());
    // Its run started after the failure: it has seen it.
    run_start(&p, "wren");
    run_stop(&p, "wren");
    assert!(after_plan(&p, &wren, AfterMerge::NONE).acts.is_empty());
}

/// A start of `seat` that failed before its run, as the supervisor
/// records it (`cmd::supervise::start`).
fn start_failed(p: &Project, seat: &str) {
    let what = p.text("what", "its start failed before its run").unwrap();
    run(
        p,
        &Command::SetupFault {
            seat: name(seat),
            what,
            about: None,
        },
    )
    .unwrap();
}

#[test]
fn a_start_that_failed_after_a_wait_for_work_ends_the_wait_until_ris_up() {
    let p = project("fault-new-work");
    run_start(&p, "rook");
    run_stop(&p, "rook");
    add_item(&p, "work new to it");
    assert_eq!(acts(&p), start(Rule::NewWork));
    start_failed(&p, "rook");
    let after = plan_of(&p, Happened::Log, true, true, Some(StopReason::NothingLeft));
    assert!(after.acts.is_empty(), "{after:?}");
    assert!(after.end, "it no longer waits: {after:?}");
    add_item(&p, "more work new to it");
    assert!(acts(&p).is_empty());
    // The person brings it up again.
    person(&p, up, "rook");
    assert_eq!(acts(&p), start(Rule::BroughtUp));
}

#[test]
fn a_start_that_failed_after_a_hand_over_ends_the_wait_for_what_comes_of_it() {
    let p = handed_over("fault-hand", 0);
    start_failed(&p, "rook");
    check_failed(&p);
    assert!(plan_working(&p, false).acts.is_empty());
}

#[test]
fn a_start_that_failed_after_an_auditor_s_run_ends_its_start_for_a_failure() {
    let p = project("fault-auditor");
    let wren = vec![Seat {
        name: name("wren"),
        role: Role::Auditor,
    }];
    run_start(&p, "wren");
    run_stop(&p, "wren");
    start_failed(&p, "wren");
    e2e_ran(&p, &CommitHash("c1".to_owned()), false);
    assert!(after_plan(&p, &wren, AfterMerge::NONE).acts.is_empty());
    // A fault its own run reported, before it stopped, does not.
    run_start(&p, "wren");
    start_failed(&p, "wren");
    run_stop(&p, "wren");
    e2e_ran(&p, &CommitHash("c2".to_owned()), false);
    assert_eq!(
        after_plan(&p, &wren, AfterMerge::NONE).acts,
        vec![Act::Start(name("wren"), Rule::CheckFailed)]
    );
}

/// A project where rook claimed I-1 in a run, handed it over, reported a
/// setup fault in that run, about I-1 where `about` is set, and its
/// session ended, with I-2 beside it in its queue.
fn faulted_holding(project_name: &str, about: bool) -> Project {
    let p = project(project_name);
    add_item(&p, "the work");
    add_item(&p, "more work");
    run_start(&p, "rook");
    claim(&p);
    hand_over(&p);
    fault(&p, about);
    run_stop(&p, "rook");
    p
}

/// rook reports a setup fault, about I-1 where `about` is set.
fn fault(p: &Project, about: bool) {
    let what = p
        .text("what", "built test programs would not start")
        .unwrap();
    run(
        p,
        &Command::SetupFault {
            seat: name("rook"),
            what,
            about: about.then_some(ItemId(1)),
        },
    )
    .unwrap();
}

/// I-1, which rook holds, merges.
fn merge_one(p: &Project) {
    merge_by(p, "rook");
}

/// I-1, which `seat` holds, merges.
fn merge_by(p: &Project, seat: &str) {
    own::finish(p, ItemId(1), name(seat));
    run(
        p,
        &Command::Merge {
            item: ItemId(1),
            commit: CommitHash("abc".to_owned()),
            lines: None,
        },
    )
    .unwrap();
}

/// The plan for a log that moved, rook's work not running, and its
/// latest run finished holding an item, not paused at its stop, with
/// its faults where the supervisor finds them.
fn plan_faulted(p: &Project) -> Plan {
    plan_faulted_ended(p, &crate::runner::RunEnd::Finished, Happened::Log, 0)
}

/// The plan at `now` for the log as `p` holds it, `happened` as given,
/// rook's work not running, and its latest run ended as `end` holding
/// an item, not paused at its stop, with its faults where the
/// supervisor finds them.
fn plan_faulted_ended(
    p: &Project,
    end: &crate::runner::RunEnd,
    happened: Happened,
    now: u64,
) -> Plan {
    plan(
        &p.load().unwrap(),
        &rook(),
        true,
        SpotScope::Off,
        happened,
        &Looks {
            stopped: &|_, fault, _| {
                Some(crate::status::stopped(end.clone(), fault, false, true, Vec::new()).reason)
            },
            now,
            ..QUIET
        },
    )
}

/// A project where rook claimed I-1 in a run, handed it over, reported a
/// setup fault about it, and its run ended because its agent tool could
/// not reach its service; then I-1 merged. It gives the time of the
/// stop as the log has it.
fn faulted_unreachable(project_name: &str) -> (Project, u64) {
    let p = project(project_name);
    add_item(&p, "the work");
    add_item(&p, "more work");
    run_start(&p, "rook");
    claim(&p);
    hand_over(&p);
    fault(&p, true);
    let stop = run_stop_unreachable(&p, "rook");
    merge_one(&p);
    (p, stop)
}

/// A fault that is over leaves the stop to how the run ended: a run
/// that could not reach its service keeps that reason, and is started
/// by its backoff and not at once for the merge of the fault's item.
#[test]
fn a_fault_over_in_a_run_that_could_not_reach_its_service_keeps_its_backoff() {
    use crate::runner::RunEnd;
    let (p, stop) = faulted_unreachable("fault-over-unreachable");
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Over
    );
    assert_eq!(
        crate::status::stopped(
            RunEnd::Unreachable,
            crate::fault::Fault::Over,
            false,
            false,
            Vec::new()
        )
        .reason,
        StopReason::Unreachable
    );
    let due = stop + millis(REACH_FIRST);
    let before = plan_faulted_ended(&p, &RunEnd::Unreachable, Happened::Log, due - 1000);
    assert!(before.acts.is_empty(), "{before:?}");
    assert_eq!(
        plan_faulted_ended(&p, &RunEnd::Unreachable, Happened::Time, due).acts,
        start(Rule::Reach)
    );
}

/// A fault that is over leaves a run that ended in error, or with no
/// result, to wait for the person, as it would with no fault: neither
/// the merge of the fault's item nor new work starts it.
#[test]
fn a_fault_over_in_a_run_that_ended_in_error_waits_for_the_person() {
    use crate::runner::RunEnd;
    for (end, reason) in [
        (RunEnd::Error, StopReason::Error),
        (RunEnd::NoResult, StopReason::NoResult),
    ] {
        assert_eq!(
            crate::status::stopped(end, crate::fault::Fault::Over, false, false, Vec::new()).reason,
            reason
        );
    }
    let p = faulted_holding("fault-over-error", true);
    merge_one(&p);
    add_item(&p, "work new to it");
    for end in [RunEnd::Error, RunEnd::NoResult] {
        let plan = plan_faulted_ended(&p, &end, Happened::Log, 0);
        assert!(plan.acts.is_empty(), "{end:?}: {plan:?}");
    }
}

/// A fault is over only on a merge of its item from the claim of the
/// seat that raised it. rook raises a fault about I-1 and releases it;
/// wren claims I-1 and it merges as wren's. rook's fault stands, and
/// rook waits for the person.
#[test]
fn a_fault_whose_item_another_seat_merged_after_a_release_still_stands() {
    let p = project("fault-released");
    add_item(&p, "the work");
    add_item(&p, "more work");
    run_start(&p, "rook");
    claim(&p);
    fault(&p, true);
    run(
        &p,
        &Command::Release {
            item: ItemId(1),
            by: Actor::Agent(name("rook")),
        },
    )
    .unwrap();
    run_stop(&p, "rook");
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: name("wren"),
        },
    )
    .unwrap();
    merge_by(&p, "wren");
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Stands
    );
    add_item(&p, "work new to it");
    assert!(plan_faulted(&p).acts.is_empty());
}

#[test]
fn a_seat_whose_fault_was_about_an_item_that_merged_since_is_started_for_its_queue() {
    let p = faulted_holding("fault-over", true);
    assert!(
        plan_faulted(&p).acts.is_empty(),
        "not before its item merges"
    );
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Stands
    );
    merge_one(&p);
    assert_eq!(plan_faulted(&p).acts, hand_start(Wake::Merged));
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Over
    );
}

#[test]
fn a_seat_whose_fault_was_about_an_item_not_merged_waits_for_ris_up() {
    let p = faulted_holding("fault-unmerged", true);
    // Its item's checks fail: what would start a seat with no fault.
    check_failed(&p);
    add_item(&p, "work new to it");
    assert!(plan_faulted(&p).acts.is_empty());
}

#[test]
fn a_seat_whose_fault_was_about_no_item_waits_for_ris_up_after_a_merge() {
    let p = faulted_holding("fault-no-item", false);
    merge_one(&p);
    add_item(&p, "work new to it");
    assert!(plan_faulted(&p).acts.is_empty());
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Stands
    );
    person(&p, up, "rook");
    assert_eq!(plan_faulted(&p).acts, start(Rule::BroughtUp));
}

#[test]
fn a_seat_paused_after_its_fault_is_not_started_when_its_item_merges() {
    let p = faulted_holding("fault-paused", true);
    person(&p, pause, "rook");
    merge_one(&p);
    assert!(plan_faulted(&p).acts.is_empty());
    // Nor once resumed: the pause ended its wait, as it does any wait.
    person(&p, resume, "rook");
    add_item(&p, "work new to it");
    assert!(plan_faulted(&p).acts.is_empty());
}

/// A pause while the run went outranks a fault that is over: the run's
/// stop read as paused, as it would with no fault, so the merge of the
/// fault's item and a resume after it start nothing, and `ris status`
/// says nothing waits.
#[test]
fn a_seat_paused_before_its_faulted_run_stops_is_not_started_after_its_item_merges_and_a_resume() {
    let p = configured("fault-paused-in-run");
    add_item(&p, "the work");
    add_item(&p, "more work");
    ran(&p, "rook", || {
        claim(&p);
        hand_over(&p);
        fault(&p, true);
        person(&p, pause, "rook");
    });
    merge_one(&p);
    person(&p, resume, "rook");
    add_item(&p, "work new to it");
    assert_eq!(
        crate::fault::of(&p.load().unwrap(), &name("rook")),
        crate::fault::Fault::Over
    );
    let plan = status_plan(&p);
    assert!(plan.acts.is_empty(), "{plan:?}");
    assert_eq!(status_waits(&p), (false, false));
}

/// A seat whose faults are each over says so where it would say `setup
/// fault`, and is shown as waiting where the supervisor waits for it.
#[test]
fn a_fault_over_is_said_in_place_of_a_setup_fault() {
    use crate::fault::Fault;
    use crate::runner::RunEnd;
    let said = |fault| {
        crate::status::stop_said(
            &crate::status::stopped(RunEnd::Finished, fault, false, true, Vec::new()),
            Role::Builder,
        )
    };
    assert_eq!(said(Fault::Stands), "stopped: setup fault");
    assert_eq!(
        said(Fault::Over),
        "stopped: its setup fault was raised over an item that has since merged"
    );
    assert!(crate::wait::waits_after(StopReason::FaultOver, true));
    assert!(!crate::wait::waits_after(StopReason::SetupFault, true));
}
