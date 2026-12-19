//! The supervisor's rules: when a seat is started, and when the stop of
//! a run is recorded, by fixed rules over the log with no agent in them
//! (D-238). What is decided here has no effect; the supervisor's process
//! (`cmd::supervise`) reads the log, asks [`plan`] what to do, and does
//! it.
//!
//! The rules read only the log and what the operating system says of
//! the processes that hold the seats' runs: nothing the supervisor
//! remembers. A supervisor started again therefore carries on where the
//! last one stopped, and does what fell due while none lived.
//!
//! Each rule has a name ([`Rule`]):
//!
//! - [`Rule::GoneRun`]: a run the log has as running whose process is
//!   gone (killed, or the machine restarted) has its stop recorded, so
//!   that the seat is not counted as running for good. Its process's end
//!   writes nothing to the log, so while a run is in the log the
//!   supervisor looks again after [`RUN_LOOK`].
//! - [`Rule::DownNow`]: a seat the person brought down at once (`ris down
//!   --now`) has its run, and any checks or merge of its, ended, while
//!   either is still going. The stop of the run is recorded by
//!   [`Rule::GoneRun`], which does not wait for this rule: a run whose
//!   process is gone has its stop recorded though checks or a merge of
//!   the seat's still go, at the look that ends them. An end writes
//!   nothing to the log, so while a seat is to be ended the supervisor
//!   looks again after [`RUN_LOOK`].
//! - [`Rule::BroughtUp`]: a seat the person brought up (`ris up`) is
//!   started, unless it is running or paused.
//! - [`Rule::NewWork`]: a seat whose last run stopped for want of work
//!   (`crate::wait::waits_after`) is started again once its queue holds
//!   something it did not hold at that stop (`crate::wait::next`), where
//!   `[runner] wait_for_work` is on. Not while it is paused or running,
//!   nor once the phase it stopped in has closed, so nothing is started
//!   this way with no phase open. A pause, or a start that failed before
//!   its run (a setup fault), recorded after that stop ends the wait,
//!   for this rule and [`Rule::Hand`], until `ris up`.
//! - [`Rule::Hand`]: a seat that waits as for [`Rule::NewWork`], whose
//!   items at that stop (in hand, or set aside) wait for something that
//!   has come since: its merge refused, the decision or the item it was
//!   set aside on taken or merged, a message about it or to the seat; or
//!   that stopped with an item in hand its run did not start with, once
//!   (`crate::hand`).
//! - [`Rule::GoneMerge`]: a merge in the line of merges
//!   (`crate::merge_line`) whose process is gone has its leaving
//!   recorded, so that the merges behind it are made. Its process's end
//!   writes nothing to the log, so while a merge is in the line the
//!   supervisor looks again after [`RUN_LOOK`], and does not end.
//! - [`Rule::CheckFailed`]: an auditor seat is started where a check
//!   that runs after merges failed on the open phase's work after its
//!   latest run started, and the check's latest run is that failure
//!   (`crate::after_merge::failed_after`): it reads the failure and
//!   takes it to the merge at fault. Not while it runs or is paused, nor
//!   where a start of it failed since its latest run stopped.
//!
//! A seat is started only by one of these, and only where the
//! configuration says `ris up` starts it (`start`, true unless the seat
//! is attended).
//!
//! Beside the seats, the supervisor starts a run of the checks that run
//! after merges (`ris after-merge`, [`Act::RunAfterMerge`]) where one of
//! them has not run on the head of the open phase's work and no run is
//! going. Since a run takes the head as it starts, the merges that land
//! during one share the next.

use std::time::Duration;

use ris_core::event::{Event, Structure};
use ris_core::ids::{AgentName, CommitHash, ItemId};
use ris_core::primitives::StopAt;

use crate::config::{Role, SpotScope};
use crate::hand::{Hand, Wake};
use crate::project::Loaded;
use crate::wait::{Next, Since};

/// How long the supervisor goes, while a run is in the log, before it
/// looks again whether the run's process is still there.
pub const RUN_LOOK: Duration = Duration::from_secs(2);

/// What has just happened, that the supervisor looks again at the seats
/// for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Happened {
    /// The log moved, or the supervisor has just started: every rule is
    /// applied.
    Log,
    /// The time to look again ([`Plan::look_again`]) came with the log
    /// as it was: only [`Rule::GoneRun`] and [`Rule::GoneMerge`] can
    /// give anything new.
    Time,
}

/// A rule of the supervisor's, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    GoneRun,
    DownNow,
    BroughtUp,
    NewWork,
    /// One of the rules of an item in hand, each named by what came.
    Hand(Wake),
    GoneMerge,
    CheckFailed,
}

impl Rule {
    /// The rule as the supervisor's output names it.
    pub fn said(self) -> &'static str {
        match self {
            Self::GoneRun => "its run's process is gone",
            Self::DownNow => "brought down at once by the person",
            Self::BroughtUp => "brought up by the person",
            Self::NewWork => "there is new work for it",
            Self::CheckFailed => "a check that runs after merges failed",
            Self::Hand(wake) => wake.said(),
            Self::GoneMerge => "its merge's process is gone",
        }
    }
}

/// One thing the supervisor is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Record the stop of the seat's run, whose process is gone.
    RecordStop(AgentName, Rule),
    /// End the seat's run, and any checks or merge of its.
    End(AgentName, Rule),
    /// Start the seat.
    Start(AgentName, Rule),
    /// Record that this merge, whose process is gone, left the line of
    /// merges.
    LeaveLine(crate::merge_line::Asked, Rule),
    /// Start a run of the checks that run after merges, on the head of
    /// the open phase's work.
    RunAfterMerge,
}

/// What the supervisor asks the outside about the checks that run after
/// merges: their names, the head of the open phase's work (`None` where
/// it cannot be read, or there is no such check, so it was not read),
/// and whether a run of them is going.
pub struct AfterMerge<'a> {
    pub checks: &'a [String],
    pub tip: Option<&'a CommitHash>,
    pub running: bool,
}

impl AfterMerge<'_> {
    /// No check runs after merges.
    pub const NONE: AfterMerge<'static> = AfterMerge {
        checks: &[],
        tip: None,
        running: false,
    };
}

/// What the supervisor does at one look: the acts, a run of the checks
/// after merges first, then the seats' in the order of the
/// configuration's seats and then the line of merges'; when to look
/// again if the log has not moved by then; and whether it ends, there
/// being nothing left that it could do without the person, who brings it
/// back with `ris up`: no act, no seat [`due`], where a seat waits for
/// work only as [`waits`] says, no merge in the line, and no run of the
/// checks after merges going. A run in the log keeps it, to record the
/// run's stop if its process goes, and a merge in the line likewise; a
/// run of the checks after merges, to start the next once it ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub acts: Vec<Act>,
    pub look_again: Option<Duration>,
    pub end: bool,
    /// Whether the look again, when its time comes with the log as it
    /// was, applies every rule ([`Happened::Log`]) and not only
    /// [`Rule::GoneRun`]: a seat's work runs, whose end writes nothing to
    /// the log and may leave the seat to be started.
    pub every_rule_again: bool,
}

/// A seat the supervisor starts: one the configuration has `ris up`
/// start, with its role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub name: AgentName,
    pub role: Role,
}

/// What the supervisor asks the outside about a seat, given to [`plan`]
/// so that the rules have no effect: whether the process holding its
/// run is alive; whether checks or a merge of its run apart from their
/// command (`crate::work`); and why its latest run stopped with the log
/// as the [`Loaded`] given held it (a reason of `crate::status::Stopped`;
/// `None` when it has none). Each is asked only of a seat a rule needs
/// it for. And of an item whose merge is in the line: whether the
/// process of its merge is alive (`merging`).
pub struct Looks<'a> {
    pub alive: &'a dyn Fn(&AgentName) -> bool,
    pub working: &'a dyn Fn(&AgentName) -> bool,
    pub stopped: &'a Stopped<'a>,
    pub merging: &'a dyn Fn(ris_core::ids::ItemId) -> bool,
    pub after_merge: AfterMerge<'a>,
}

/// Why `seat`'s latest run stopped, with the log as the [`Loaded`] given
/// held it.
pub type Stopped<'a> = dyn Fn(&Loaded, &AgentName) -> Option<&'static str> + 'a;

/// What the supervisor does, with the log as `l` holds it, for `seats`
/// after `happened`: for each seat the act of [`Rule::GoneRun`], and
/// that of the first of its other rules that gives one
/// ([`Rule::DownNow`], then [`Rule::BroughtUp`], then
/// [`Rule::CheckFailed`], then [`Rule::Hand`] and [`Rule::NewWork`],
/// these two only where `wait_for_work`), which while its run is in the
/// log only [`Rule::DownNow`] does. Each seat is read once ([`Reading`]), and the
/// acts, the look again and the end all come of that one reading.
/// `scope` is the project's spot-check scope, which the log as at a
/// stop is read with.
pub fn plan(
    l: &Loaded,
    seats: &[Seat],
    wait_for_work: bool,
    scope: SpotScope,
    happened: Happened,
    looks: &Looks,
) -> Plan {
    let line = crate::merge_line::line(&l.log);
    let after = &looks.after_merge;
    let run_after = after_merge_due(l, after);
    let in_line = !line.asked.is_empty();
    let first: Vec<Reading> = seats
        .iter()
        .map(|seat| Reading::first(l, seat, happened, looks))
        .collect();
    // When only the time came, no wait gives an act, and a wait is read
    // only to tell whether the supervisor ends: not where something else
    // keeps it.
    let read_waits = match happened {
        Happened::Log => true,
        Happened::Time => {
            !(run_after
                || in_line
                || after.running
                || due(l, seats, &|_| false, &|s| busy_in(&first, s)))
        }
    };
    let readings: Vec<Reading> = first
        .into_iter()
        .map(|r| {
            let wait = (read_waits && !r.reads_no_wait())
                .then(|| waits(l, r.seat, wait_for_work, scope, looks.stopped))
                .flatten();
            Reading { wait, ..r }
        })
        .collect();
    let acts: Vec<Act> = run_after
        .then_some(Act::RunAfterMerge)
        .into_iter()
        .chain(readings.iter().flat_map(|r| r.acts(l, happened)))
        .chain(gone_merges(&line, looks))
        .collect();
    // An end writes nothing to the log, nor does a process that goes, a
    // run's, a merge's or a run's of the checks after merges, nor the end
    // of a seat's work, so each is looked for again in time; after work
    // that ran, with every rule.
    let busy = |s: &Seat| busy_in(&readings, s);
    let waiting = |s: &Seat| of(&readings, s).is_some_and(|r| r.wait.is_some());
    let look_again = (in_line
        || after.running
        || seats
            .iter()
            .any(|s| l.state.running.contains_key(&s.name) || busy(s)))
    .then_some(RUN_LOOK);
    Plan {
        end: acts.is_empty() && !in_line && !after.running && !due(l, seats, &waiting, &busy),
        acts,
        look_again,
        every_rule_again: readings.iter().any(|r| r.working),
    }
}

/// What one look reads of a seat, each thing once: whether it is to be
/// ended ([`to_end`]), whether its work runs, the record of its run's
/// stop where the run's process is gone ([`Rule::GoneRun`]), the act the
/// first of the other rules that read no wait gives, and its wait
/// ([`waits`]) where the look reads it.
struct Reading<'a> {
    seat: &'a Seat,
    ending: bool,
    working: bool,
    gone: Option<Act>,
    act: Option<Act>,
    wait: Option<Waiting>,
}

impl<'a> Reading<'a> {
    /// The reading of `seat` before its wait is read: [`Rule::GoneRun`]
    /// (`gone`), and the first act of [`Rule::DownNow`], then, where the
    /// log moved, the seat's run is not gone and no work of the seat
    /// runs, [`Rule::BroughtUp`] and [`Rule::CheckFailed`]. A run whose
    /// process is gone has its stop recorded whether or not the seat is
    /// to be ended: work of the seat that cannot be stopped keeps it to
    /// be ended, and must not keep its run in the log as running.
    fn first(l: &Loaded, seat: &'a Seat, happened: Happened, looks: &Looks) -> Self {
        let working = (looks.working)(&seat.name);
        let ending = to_end(l, &seat.name, looks.alive, &|_| working);
        let gone = gone_run(l, &seat.name, looks);
        let act = ending
            .then(|| Act::End(seat.name.clone(), Rule::DownNow))
            .or_else(|| match happened {
                // No seat is started while its work runs: its item is
                // handed over, and what comes of it starts the seat.
                Happened::Time => None,
                Happened::Log if working || gone.is_some() => None,
                Happened::Log => brought_up(l, &seat.name).or_else(|| check_failed(l, seat)),
            });
        Reading {
            seat,
            ending,
            working,
            gone,
            act,
            wait: None,
        }
    }

    /// Whether the look reads no wait of the seat: a rule that reads
    /// none gave an act, or its work runs.
    fn reads_no_wait(&self) -> bool {
        self.gone.is_some() || self.act.is_some() || self.working
    }

    /// The seat's acts after `happened`: the record of its gone run's
    /// stop, and then the first rule's act, or, where the log moved,
    /// what its wait gives ([`Rule::Hand`], then [`Rule::NewWork`]).
    fn acts(&self, l: &Loaded, happened: Happened) -> impl Iterator<Item = Act> {
        let act = self.act.clone().or_else(|| match happened {
            Happened::Time => None,
            Happened::Log => self
                .wait
                .as_ref()
                .and_then(|w| hand(l, self.seat, w).or_else(|| new_work(self.seat, w))),
        });
        self.gone.clone().into_iter().chain(act)
    }
}

/// The reading of `seat` among `readings`.
fn of<'r, 'a>(readings: &'r [Reading<'a>], seat: &Seat) -> Option<&'r Reading<'a>> {
    readings.iter().find(|r| r.seat.name == seat.name)
}

/// Whether `seat` is to be ended ([`Rule::DownNow`]) or its work runs,
/// as `readings` have it.
fn busy_in(readings: &[Reading], seat: &Seat) -> bool {
    of(readings, seat).is_some_and(|r| r.ending || r.working)
}

/// Whether `seat` is to be ended, with the log as `l` holds it: the
/// person brought it down at once, and its run's process is `alive`, or
/// it is `working` (checks or a merge of its run).
pub fn to_end(
    l: &Loaded,
    seat: &AgentName,
    alive: &dyn Fn(&AgentName) -> bool,
    working: &dyn Fn(&AgentName) -> bool,
) -> bool {
    l.state.stop_at(seat) == Some(StopAt::Now)
        && ((l.state.running.contains_key(seat) && alive(seat)) || working(seat))
}

/// [`Rule::GoneMerge`]: each merge in `line` whose process is gone
/// (`crate::merge_line::gone`).
fn gone_merges(line: &crate::merge_line::Line, looks: &Looks) -> Vec<Act> {
    crate::merge_line::gone(line, looks.merging)
        .into_iter()
        .map(|asked| Act::LeaveLine(asked, Rule::GoneMerge))
        .collect()
}

/// Whether a run of the checks that run after merges is to be started:
/// a phase is open, no run goes, and one of them has not run on the
/// head of its work.
fn after_merge_due(l: &Loaded, after: &AfterMerge) -> bool {
    !after.running
        && l.state
            .open_phase()
            .zip(after.tip)
            .is_some_and(|(phase, tip)| {
                !crate::after_merge::due(l, phase.id, after.checks, tip).is_empty()
            })
}

/// [`Rule::CheckFailed`]: the seat is an auditor, neither running nor
/// paused, no start of it has failed since its latest run stopped (a
/// setup fault, which leaves it to `ris up`), and a check that runs
/// after merges failed on the open phase's work after its latest run
/// started.
fn check_failed(l: &Loaded, seat: &Seat) -> Option<Act> {
    let phase = l.state.open_phase()?.id;
    (seat.role == Role::Auditor
        && idle(l, &seat.name)
        && !recorded_after(&l.log, latest_stop(&l.log, &seat.name), |s| {
            faulted(s, &seat.name)
        })
        && !crate::after_merge::failed_after(
            l,
            phase,
            latest_start(&l.log, &seat.name).unwrap_or(0),
        )
        .is_empty())
    .then(|| Act::Start(seat.name.clone(), Rule::CheckFailed))
}

/// [`Rule::GoneRun`]: the seat's run is in the log and its process is
/// gone.
fn gone_run(l: &Loaded, seat: &AgentName, looks: &Looks) -> Option<Act> {
    (l.state.running.contains_key(seat) && !(looks.alive)(seat))
        .then(|| Act::RecordStop(seat.clone(), Rule::GoneRun))
}

/// [`Rule::BroughtUp`]: the person brought the seat up, and its run has
/// not started since; not while it runs or is paused.
fn brought_up(l: &Loaded, seat: &AgentName) -> Option<Act> {
    (l.state.brought_up.contains(seat) && idle(l, seat))
        .then(|| Act::Start(seat.clone(), Rule::BroughtUp))
}

/// [`Rule::NewWork`]: the seat waits for more work (`w`) and its queue
/// holds something new.
fn new_work(seat: &Seat, w: &Waiting) -> Option<Act> {
    (w.next == Next::Start).then(|| Act::Start(seat.name.clone(), Rule::NewWork))
}

/// [`Rule::Hand`]: the seat waits (`w`), and what its items at that
/// stop wait for has come since, or it holds an item that the run which
/// stopped did not start with (`crate::hand::wakes`).
fn hand(l: &Loaded, seat: &Seat, w: &Waiting) -> Option<Act> {
    let (start, holding) = started_holding(&l.log, &seat.name, w.stop);
    let after = l
        .log
        .iter()
        .position(|e| e.seq > start)
        .map_or(&[][..], |i| &l.log[i..]);
    let hand = hand_at_stop(w, &seat.name);
    crate::hand::wakes(&hand, &seat.name, after, w.stop, &holding)
        // A merge that landed starts the seat only where it has more to
        // take; where it starts nothing, what came after it is looked at.
        .find(|wake| {
            *wake != Wake::Merged || !crate::wait::queue(l, &seat.name, seat.role).is_empty()
        })
        .map(|wake| Act::Start(seat.name.clone(), Rule::Hand(wake)))
}

/// `seat`'s hand as the log stood at the stop it waits from (`w`).
pub fn hand_at_stop(w: &Waiting, seat: &AgentName) -> Hand {
    Hand::at(&w.at.state, seat)
}

/// The start of `seat`'s run that ended at event `stop`, and the items
/// it started holding, as its `RunStarted` records them; the start of
/// the log and nothing, where none is found.
fn started_holding(log: &[Event], seat: &AgentName, stop: u64) -> (u64, Vec<ItemId>) {
    log.iter()
        .rev()
        .filter(|e| e.seq < stop)
        .find_map(|e| match &e.structure {
            Structure::RunStarted {
                seat: s, holding, ..
            } if s == seat => Some((e.seq, holding.clone())),
            _ => None,
        })
        .unwrap_or_default()
}

/// Whether the seat is neither running nor paused.
fn idle(l: &Loaded, seat: &AgentName) -> bool {
    !l.state.running.contains_key(seat) && !l.state.paused.contains(seat)
}

/// A seat's wait since its latest run stopped: the stop, the log as it
/// stood then, and what `crate::wait::next` says of it now.
pub struct Waiting {
    pub stop: u64,
    pub at: Loaded,
    pub next: Next,
}

/// Where `seat` waits, with the log as `l` holds it: what
/// `crate::wait::next` says from where its wait started, the phase open
/// and its queue as the log stood at its latest stop
/// (`crate::wait::since`), where its latest run stopped for want of work
/// as the log stood then (`stopped`, asked only once the rest holds).
/// `None` where it does not wait: it has not run, it runs or is paused,
/// or after that stop it was paused or a start of it failed (a setup
/// fault), either of which ends the wait until `ris up` starts it again. Reading the stop as it stood then means that work
/// that came while the stop was recorded, or while no supervisor lived,
/// still starts it, and that a resume does not undo a pause's end of it.
pub fn waiting(l: &Loaded, seat: &Seat, scope: SpotScope, stopped: &Stopped) -> Option<Waiting> {
    if !idle(l, &seat.name) {
        return None;
    }
    let stop = latest_stop(&l.log, &seat.name)?;
    if recorded_after(&l.log, Some(stop), |s| {
        paused(s, &seat.name) || faulted(s, &seat.name)
    }) {
        return None;
    }
    let at = l.as_at(stop, scope).ok()?;
    let since: Since = crate::wait::since(&at, &seat.name, seat.role)?;
    let next = crate::wait::next(l, &seat.name, seat.role, &since);
    let waits = !matches!(next, Next::End(_))
        && stopped(&at, &seat.name).is_some_and(|reason| crate::wait::waits_after(reason, true));
    waits.then_some(Waiting { stop, at, next })
}

/// `seat`'s wait for the supervisor to start it again, with the log as
/// `l` holds it: where `wait_for_work` is on and it waits
/// ([`waiting`]); `None` otherwise.
pub fn waits(
    l: &Loaded,
    seat: &Seat,
    wait_for_work: bool,
    scope: SpotScope,
    stopped: &Stopped,
) -> Option<Waiting> {
    wait_for_work
        .then(|| waiting(l, seat, scope, stopped))
        .flatten()
}

/// Whether `log` records an event that `is` holds of after event
/// `since`, or anywhere in it where `since` is `None`.
fn recorded_after(log: &[Event], since: Option<u64>, is: impl Fn(&Structure) -> bool) -> bool {
    log.iter()
        .any(|e| since.is_none_or(|since| e.seq > since) && is(&e.structure))
}

/// Whether `structure` is a pause of `seat`.
fn paused(structure: &Structure, seat: &AgentName) -> bool {
    matches!(structure, Structure::SeatPaused { seat: s, .. } if s == seat)
}

/// Whether `structure` is a setup fault of `seat`. One recorded while
/// the seat does not run is a start that failed before its run
/// (`cmd::supervise::start`), which leaves the seat to the person.
fn faulted(structure: &Structure, seat: &AgentName) -> bool {
    matches!(structure, Structure::SetupFault { seat: s } if s == seat)
}

/// The number of `seat`'s latest `RunStarted` in `log`.
pub fn latest_start(log: &[Event], seat: &AgentName) -> Option<u64> {
    log.iter()
        .rev()
        .find(|e| matches!(&e.structure, Structure::RunStarted { seat: s, .. } if s == seat))
        .map(|e| e.seq)
}

/// The number of `seat`'s latest `RunStopped` in `log`.
pub fn latest_stop(log: &[Event], seat: &AgentName) -> Option<u64> {
    log.iter()
        .rev()
        .find(|e| matches!(&e.structure, Structure::RunStopped { seat: s, .. } if s == seat))
        .map(|e| e.seq)
}

/// Whether any of `seats` is due to be started, ended or to have its
/// stop recorded, or waits for more work, with the log as `l` holds it:
/// what a supervisor would act on, so that its absence is worth saying.
/// `waiting` says whether a seat waits for more work, and `busy`
/// whether it is to be ended ([`Rule::DownNow`]) or its work runs.
pub fn due(
    l: &Loaded,
    seats: &[Seat],
    waiting: &dyn Fn(&Seat) -> bool,
    busy: &dyn Fn(&Seat) -> bool,
) -> bool {
    seats.iter().any(|s| {
        l.state.running.contains_key(&s.name)
            || (l.state.brought_up.contains(&s.name) && idle(l, &s.name))
            || waiting(s)
            || busy(s)
    })
}

#[cfg(test)]
#[path = "tests/supervise.rs"]
mod tests;
