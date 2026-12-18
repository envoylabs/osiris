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
//! - [`Rule::BroughtUp`]: a seat the person brought up (`ris up`) is
//!   started, unless it is running or paused.
//! - [`Rule::NewWork`]: a seat whose last run stopped for want of work
//!   (`crate::wait::waits_after`) is started again once its queue holds
//!   something it did not hold at that stop (`crate::wait::next`), where
//!   `[runner] wait_for_work` is on. Not while it is paused or running,
//!   nor once the phase it stopped in has closed, so nothing is started
//!   this way with no phase open.
//!
//! A seat is started only by one of these, and only where the
//! configuration says `ris up` starts it (`start`, true unless the seat
//! is attended).

use std::time::Duration;

use ris_core::event::{Event, Structure};
use ris_core::ids::AgentName;

use crate::config::{Role, SpotScope};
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
    /// as it was: only [`Rule::GoneRun`] can give anything new.
    Time,
}

/// A rule of the supervisor's, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    GoneRun,
    BroughtUp,
    NewWork,
}

impl Rule {
    /// The rule as the supervisor's output names it.
    pub fn said(self) -> &'static str {
        match self {
            Self::GoneRun => "its run's process is gone",
            Self::BroughtUp => "brought up by the person",
            Self::NewWork => "there is new work for it",
        }
    }
}

/// One thing the supervisor is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Record the stop of the seat's run, whose process is gone.
    RecordStop(AgentName, Rule),
    /// Start the seat.
    Start(AgentName, Rule),
}

/// What the supervisor does at one look: the acts, in the order of the
/// configuration's seats; when to look again if the log has not moved
/// by then; and whether it ends, there being nothing left that it could
/// do without the person ([`ends`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub acts: Vec<Act>,
    pub look_again: Option<Duration>,
    pub end: bool,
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
/// run is alive, and why its latest run stopped with the log as the
/// [`Loaded`] given held it (a reason of `crate::status::Stopped`;
/// `None` when it has none). Each is asked only of a seat a rule needs
/// it for.
pub struct Looks<'a> {
    pub alive: &'a dyn Fn(&AgentName) -> bool,
    pub stopped: &'a Stopped<'a>,
}

/// Why `seat`'s latest run stopped, with the log as the [`Loaded`] given
/// held it.
pub type Stopped<'a> = dyn Fn(&Loaded, &AgentName) -> Option<&'static str> + 'a;

/// What the supervisor does, with the log as `l` holds it, for `seats`
/// after `happened`: for each seat the first of its rules that gives an
/// act ([`Rule::GoneRun`], then [`Rule::BroughtUp`], then
/// [`Rule::NewWork`], this last only where `wait_for_work`). `scope` is
/// the project's spot-check scope, which the log as at a stop is read
/// with.
pub fn plan(
    l: &Loaded,
    seats: &[Seat],
    wait_for_work: bool,
    scope: SpotScope,
    happened: Happened,
    looks: &Looks,
) -> Plan {
    let acts = seats
        .iter()
        .filter_map(|seat| {
            gone_run(l, &seat.name, looks).or_else(|| match happened {
                Happened::Time => None,
                Happened::Log => brought_up(l, &seat.name).or_else(|| {
                    wait_for_work
                        .then(|| new_work(l, seat, scope, looks))
                        .flatten()
                }),
            })
        })
        .collect();
    let look_again = seats
        .iter()
        .any(|s| l.state.running.contains_key(&s.name))
        .then_some(RUN_LOOK);
    Plan {
        end: ends(l, seats, wait_for_work),
        acts,
        look_again,
    }
}

/// Whether nothing is left that the supervisor could do without the
/// person, who brings it back with `ris up`: no run of `seats` is in the
/// log, none is brought up and not started, and none can wait for more
/// work, since `wait_for_work` is off, no phase is open, or every one is
/// paused. A run of a seat in the log keeps it, to record the run's stop
/// if its process goes.
pub fn ends(l: &Loaded, seats: &[Seat], wait_for_work: bool) -> bool {
    let running = seats.iter().any(|s| l.state.running.contains_key(&s.name));
    let brought_up = seats
        .iter()
        .any(|s| l.state.brought_up.contains(&s.name) && idle(l, &s.name));
    let can_wait = wait_for_work
        && l.state.open_phase().is_some()
        && seats.iter().any(|s| !l.state.paused.contains(&s.name));
    !running && !brought_up && !can_wait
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

/// [`Rule::NewWork`]: the seat waits for more work ([`wait_next`]) and
/// its queue holds something new.
fn new_work(l: &Loaded, seat: &Seat, scope: SpotScope, looks: &Looks) -> Option<Act> {
    (wait_next(l, seat, scope, looks.stopped) == Some(Next::Start))
        .then(|| Act::Start(seat.name.clone(), Rule::NewWork))
}

/// Whether the seat is neither running nor paused.
fn idle(l: &Loaded, seat: &AgentName) -> bool {
    !l.state.running.contains_key(seat) && !l.state.paused.contains(seat)
}

/// Where `seat` waits for more work, with the log as `l` holds it: what
/// `crate::wait::next` says from where its wait started, the phase open
/// and its queue as the log stood at its latest stop
/// (`crate::wait::since`), where its latest run stopped for want of work
/// as the log stood then (`stopped`, asked only once the rest holds).
/// `None` where it does not wait: it has not run, it runs or is paused,
/// or it was paused after that stop, which ends the wait until `ris up`
/// starts it again. Reading the stop as it stood then means that work
/// that came while the stop was recorded, or while no supervisor lived,
/// still starts it, and that a resume does not undo a pause's end of it.
pub fn wait_next(l: &Loaded, seat: &Seat, scope: SpotScope, stopped: &Stopped) -> Option<Next> {
    if !idle(l, &seat.name) {
        return None;
    }
    let stop = latest_stop(&l.log, &seat.name)?;
    if paused_after(&l.log, &seat.name, stop) {
        return None;
    }
    let at = l.as_at(stop, scope).ok()?;
    let since: Since = crate::wait::since(&at, &seat.name, seat.role)?;
    let next = crate::wait::next(l, &seat.name, seat.role, &since);
    let waits = !matches!(next, Next::End(_))
        && stopped(&at, &seat.name).is_some_and(|reason| crate::wait::waits_after(reason, true));
    waits.then_some(next)
}

/// Whether `log` records a pause of `seat` after event `stop`.
fn paused_after(log: &[Event], seat: &AgentName, stop: u64) -> bool {
    log.iter().any(|e| {
        e.seq > stop && matches!(&e.structure, Structure::SeatPaused { seat: s } if s == seat)
    })
}

/// The number of `seat`'s latest `RunStopped` in `log`.
pub fn latest_stop(log: &[Event], seat: &AgentName) -> Option<u64> {
    log.iter()
        .rev()
        .find(|e| matches!(&e.structure, Structure::RunStopped { seat: s, .. } if s == seat))
        .map(|e| e.seq)
}

/// Whether any of `seats` is due to be started or to have its stop
/// recorded, or waits for more work, with the log as `l` holds it: what
/// a supervisor would act on, so that its absence is worth saying.
/// `waiting` says whether a seat waits for more work.
pub fn due(l: &Loaded, seats: &[Seat], waiting: &dyn Fn(&Seat) -> bool) -> bool {
    seats.iter().any(|s| {
        l.state.running.contains_key(&s.name)
            || (l.state.brought_up.contains(&s.name) && idle(l, &s.name))
            || waiting(s)
    })
}

#[cfg(test)]
#[path = "tests/supervise.rs"]
mod tests;
