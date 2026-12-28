//! `ris status`: where each seat is. Its role, its worktree and branch,
//! the item it holds, how far its branch is ahead of and behind the
//! phase branch, and whether it has uncommitted changes. Read from the
//! configuration, the log and git; nothing is recorded. For a running
//! seat, also what it last did and how long ago, from its run's output
//! file, and whether it has been quiet long enough to be stuck.
//!
//! A writing seat's worktree is the one git has registered at the path
//! the configuration gives for the seat (`seat_worktree`), where `ris
//! worktree` makes it, on a branch named after the seat. What it has
//! checked out is reported and decides nothing about whose it is. An
//! auditor reads the main checkout, and a lead with no worktree of its
//! own works there at width one.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use itertools::Itertools;
use serde::Serialize;

use ris_core::event::Structure;
use ris_core::ids::AgentName;
use ris_core::primitives::{ItemState, StopAt, SupervisorEnd};

use crate::adapter::Adapter;
use crate::config::Role;
use crate::project::{CliError, Loaded, Project};
use crate::render::Output;

/// Git's answer in `dir` (`crate::git::git`), or `None` where it failed.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    crate::git::git(dir, args).ok()
}

/// Where a seat works: its worktree, and the words it is shown by.
#[derive(Clone, Debug, Serialize)]
#[serde(into = "String")]
pub struct Place {
    pub path: PathBuf,
    /// The path as `ris status` gives it, in text and in JSON: relative
    /// to the main checkout, or `main checkout` for the checkout itself.
    pub shown: String,
}

impl From<Place> for String {
    fn from(place: Place) -> String {
        place.shown
    }
}

// One seat's position, which is also its row in the JSON of `ris
// status`. A doc comment here is a description in the committed schema
// (`docs/json.schema.json`), so the type, and each field the schema
// gives no description, carries a plain comment; a field that is no
// part of the JSON is skipped.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "SeatStatus")]
pub struct Seat {
    pub seat: String,
    pub role: Role,
    // The worktree it works in; `None` when it has none yet.
    #[schemars(with = "Option<String>")]
    pub worktree: Option<Place>,
    // The branch its worktree has checked out; `None` when its head is
    // detached, as it is while a rebase is unfinished there.
    pub branch: Option<String>,
    /// A rebase left unfinished in the seat's worktree: the branch it
    /// is of and what it is onto; null when none is. While one is,
    /// `branch` is null, since git leaves the head detached for it.
    pub rebase: Option<Rebase>,
    /// The item it has in hand: one it claimed, or one it finished
    /// (done) that has not merged; null when it is idle.
    pub claim: Option<String>,
    /// That item's state, `claimed` or `done`; null when it is idle.
    pub claim_state: Option<&'static str>,
    // Commits on its branch not on the phase branch, and the reverse.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    // Files with uncommitted changes in its worktree.
    pub uncommitted: Option<u32>,
    // Paused by the person: takes nothing new until resumed.
    pub paused: bool,
    /// How far a paused seat goes before it stops, as `ris down` was
    /// given it: `claim`, `commit` or `now`; null where it is not paused.
    pub stop_at: Option<StopAt>,
    /// Brought up by `ris up --finish` to finish what it holds and take
    /// nothing new, its run not yet stopped.
    pub finishing: bool,
    // Started by the runner and not yet seen to stop.
    pub running: bool,
    // For a running seat: what its latest run last did, and how long
    // ago its output last changed.
    pub activity: Option<Activity>,
    // Faults in its setup it reported (`ris seat fault`) since its
    // latest run started, oldest first: what the person fixes in the
    // configuration before the next `ris up`.
    pub faults: Vec<String>,
    /// What its items in hand and set aside wait on (`crate::held`);
    /// empty where nothing waits.
    pub waits: Vec<crate::schema::SeatWait>,
    /// For a seat not running that has run: why it stopped. Null while
    /// it runs and before its first run.
    pub stopped: Option<Stopped>,
    /// What the seat's latest run that has stopped used and how long it
    /// ran, as the log records it when a run stops. Null before a run
    /// has stopped, and for a run whose output reported no use.
    pub last_run: Option<RunUse>,
    /// How much of each usage window the seat's account had used, as
    /// its agent tool last reported it in a run, with when that was:
    /// the tool's figures at that time, not a reading taken now. Each
    /// window is under the tool's own name for it, and seats may report
    /// different windows. Null where the seat's tool has reported none.
    pub usage: Option<crate::usage_windows::Report>,
    /// Where the seat's tool is asked for its usage apart from a run
    /// (`crate::usage_ask`) and its latest asking gave no report: the
    /// tool's words, or what went wrong in asking. Then `usage` is null
    /// and nothing holds the seat back. Null otherwise.
    pub usage_unread: Option<String>,
    /// The usage windows at which the seat holds back
    /// (`crate::hold_back`), each by its agent tool's name with the
    /// share as a percentage (`"90%"`); empty where nothing holds it back.
    pub hold_back: std::collections::BTreeMap<String, crate::hold_back::Percent>,
    /// The windows `hold_back` lists that `usage` does not give, in name
    /// order: thresholds with nothing to be compared with, which hold
    /// nothing back.
    pub hold_back_unmatched: Vec<String>,
    /// The command that starts a seat that is not running, as `ris
    /// summary` gives it; `None` while it runs and for an attended seat,
    /// which `ris up` does not start.
    #[serde(skip)]
    pub next: Option<String>,
    /// The runner adapter the seat's next run uses, by name.
    pub runner: String,
    /// The model the seat's binding asks for, in the agent tool's own
    /// naming; null where the binding gives none and the seat runs on
    /// the tool's default.
    pub model: Option<String>,
    /// Whether that tool's output gives the model a run used
    /// (`Adapter::names_model`), so that a default is known after a run.
    #[serde(skip)]
    pub runs_name_model: bool,
    /// The reasoning level the seat's next run is given, in the agent
    /// tool's own naming: its binding's, or `medium` where the binding
    /// gives none.
    pub reasoning: String,
    /// Whether the seat's next run loads the person's own setup for its
    /// agent tool: as its binding says, else as `[runner] person_setup`
    /// says, else true.
    pub person_setup: bool,
    /// What holds the seat on that agent tool, a line each, where that
    /// is not the per-role list of commands; empty where it is.
    pub held_by: Vec<String>,
    /// The work of `ris done` or `ris merge` that the seat's commands
    /// left running apart from them; empty where none runs.
    pub work: Vec<crate::schema::SeatWork>,
    /// The checkpoints that stand for the items it has in hand: work a
    /// run left unfinished when it ended on a usage limit, which ris
    /// committed to a branch named for the item. Empty where none does.
    pub checkpoints: Vec<crate::schema::Checkpoint>,
    /// The items it has in hand of which the latest attempt at a
    /// checkpoint made none, each with why; empty where there is none.
    pub checkpoints_refused: Vec<crate::schema::CheckpointRefused>,
}

/// What a running seat last did, read from its run's output file.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Activity {
    /// The tool it last ran or what it last said, on one line; `None`
    /// before it has said anything.
    pub last: Option<String>,
    /// Seconds since its output last changed.
    pub quiet_seconds: u64,
    /// Quiet for longer than `[runner] quiet_after_seconds`.
    pub stuck: bool,
}

/// What one run of a seat used, as the log records it when the run
/// stops (the `run_used` event), with how long it ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RunUse {
    /// The run, by the sequence number of the event that recorded its
    /// start, which its output file under `.osiris/runs` carries.
    pub run: u64,
    /// Milliseconds from the run's start to the record of its use, from
    /// the two events' times; null where either time is unknown.
    pub length_ms: Option<u64>,
    /// The run ended without its tool's closing report of its use: its
    /// numbers are summed from its messages, with no output tokens or
    /// spend.
    pub partial: bool,
    /// The tokens by model.
    pub models: Vec<ModelUse>,
    /// The turns the tool reports; null where it reports none.
    pub turns: Option<u64>,
    /// The model's messages, each counted once.
    pub messages: u64,
    pub tool_calls: u64,
    /// The largest prompt of one message: its input, cache read and
    /// cache write tokens together; null where the tool does not report
    /// a message's use.
    pub largest_prompt: Option<u64>,
}

/// The tokens one model used in a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ModelUse {
    /// The model, in the agent tool's own naming; null where the run's
    /// output gives none, or where `left_out` is true.
    pub model: Option<String>,
    /// The run's output gave the model, and the name was left out of
    /// the log because the text checks (the confidentiality scan, a
    /// length limit) refused it.
    pub left_out: bool,
    pub tokens: ris_core::primitives::ModelTokens,
}

/// What the latest run of `seat` that has stopped used, as its
/// `run_used` event records it; `None` where the seat has stopped no
/// run, or its latest stopped run recorded no use.
pub fn last_run_use(l: &Loaded, seat: &str) -> Option<RunUse> {
    let name = AgentName(seat.to_owned());
    let running = l.state.running.get(&name).copied();
    let started = l.log.iter().rev().find(|e| {
        Some(e.seq) != running
            && matches!(&e.structure, Structure::RunStarted { seat: s, .. } if *s == name)
    })?;
    run_use(l, seat, started.seq)
}

/// What the run of `seat` whose start the event at `run` recorded used,
/// as its `run_used` event records it; `None` where none does.
pub fn run_use(l: &Loaded, seat: &str, run: u64) -> Option<RunUse> {
    let (event, usage, left_out) = l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::RunUsed {
            seat: s,
            run: r,
            usage,
            left_out,
        } if s.0 == seat && *r == run => Some((e, usage, left_out)),
        _ => None,
    })?;
    let started = l.event(run).map_or(0, |e| e.at);
    Some(RunUse {
        run,
        length_ms: (started != 0 && event.at != 0).then(|| event.at.saturating_sub(started)),
        partial: usage.partial,
        models: usage
            .models
            .iter()
            .enumerate()
            .map(|(n, tokens)| ModelUse {
                model: crate::render::used_model(l, event.seq, n).map(str::to_owned),
                left_out: u32::try_from(n).is_ok_and(|n| left_out.contains(&n)),
                tokens: tokens.clone(),
            })
            .collect(),
        turns: usage.turns,
        messages: usage.messages,
        tool_calls: usage.tool_calls,
        largest_prompt: usage.largest_prompt,
    })
}

/// Why a seat that is not running stopped, read from how its latest
/// run ended and from the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Stopped {
    /// `usage_limit`, `setup_fault`, `paused`, `fault_over` (each setup
    /// fault it reported is about an item that has merged since), `work_ready`,
    /// `nothing_left`, `holding` (it finished with an item in hand: one
    /// it claimed, or one it finished that has not merged), `no_result`
    /// (its run was cut off before the agent tool reported a result:
    /// killed, or the tool did not start), `unreachable` (the agent tool
    /// could not reach its service), `error` (the agent tool reported an
    /// error of another kind), `waiting` while the supervisor, which is
    /// alive, will start it again once there is more for its role, or
    /// `held_back` while a usage window is at the share the person set
    /// for the seat (`held_back` gives the windows).
    #[schemars(with = "String")]
    pub reason: StopReason,
    /// The reason in words, as `ris status`, `ris summary` and the
    /// Progress view say it after `stopped: `, or, for `waiting`, in
    /// place of it.
    pub words: String,
    /// For `usage_limit`: when the limit resets, in the agent tool's
    /// own words; null when it did not say, and for any other reason.
    pub resets: Option<String>,
    /// For `usage_limit`: when its run stopped on the limit, in
    /// milliseconds since the Unix epoch, as the log's `run_stopped` of
    /// that run records it (`stopped_at`): its `ended_at` for a stop
    /// recorded after the run's process was gone, which is the last
    /// change of the run's output, and otherwise the event's time, at
    /// which the run ended. `resets` is the tool's words at that time,
    /// not a reading taken now. Null where the log records no stop of
    /// that run, and for any other reason.
    pub said_at: Option<u64>,
    /// For `usage_limit`, `held_back` and `unreachable`: when the
    /// supervisor, which is alive, starts the seat again, in milliseconds
    /// since the Unix epoch (`crate::supervise::restart`): for a usage
    /// limit or a seat held back, when the limit resets, and for a
    /// service not reached, when the seat's next run tries it again; null
    /// where nothing starts it again by itself, and for any other reason.
    pub restarts_at: Option<u64>,
    /// For `work_ready`: the open phase's items the seat could claim
    /// now, in id order; empty for any other reason.
    pub ready: Vec<String>,
    /// For `waiting`: what the items the seat had when its run stopped,
    /// in hand or set aside, wait for, each in a few words, any of which
    /// has the supervisor start it again; empty where it had none, and
    /// for any other reason.
    pub waits_on: Vec<String>,
    /// For `held_back`: the usage windows that hold the seat back, each
    /// with the share used, the threshold it reached and its reset, and
    /// when the last of them resets (`crate::hold_back::Held`); null for
    /// any other reason.
    pub held_back: Option<crate::hold_back::Held>,
    /// The last line of its latest run, leaving out the record that
    /// ended it (`crate::runner::last_line`); null where the run said
    /// and did nothing, or its file cannot be read.
    pub last: Option<crate::runner::LastLine>,
}

impl Stopped {
    /// A stop for `reason`, its words worked out from the rest.
    pub fn new(
        reason: StopReason,
        resets: Option<String>,
        ready: Vec<String>,
        waits_on: Vec<String>,
        last: Option<crate::runner::LastLine>,
    ) -> Stopped {
        Stopped {
            words: reason_words(reason, resets.as_deref(), None, &ready),
            reason,
            resets,
            said_at: None,
            restarts_at: None,
            ready,
            waits_on,
            held_back: None,
            last,
        }
    }

    /// This stop with when its tool said it (`at`), its words said
    /// again with that time: kept for a usage limit, and for any other
    /// reason the stop as it is, since only a limit is the tool's words.
    pub fn said_at(self, at: Option<u64>) -> Stopped {
        let said_at = at.filter(|_| self.reason == StopReason::UsageLimit);
        Stopped {
            words: reason_words(self.reason, self.resets.as_deref(), said_at, &self.ready),
            said_at,
            ..self
        }
    }

    /// The stop of a seat that holds back near its usage limit (`held`),
    /// in place of `self`: where its run stopped on its usage limit, on a
    /// setup fault or paused, that stands, as what the person has to see
    /// to first, and otherwise its holding back is why it is stopped,
    /// with the last line of its run kept.
    pub fn held_back(self, held: crate::hold_back::Held) -> Stopped {
        let stands = matches!(
            self.reason,
            StopReason::UsageLimit | StopReason::SetupFault | StopReason::Paused
        );
        if stands {
            return self;
        }
        Stopped {
            words: crate::hold_back::said(&held),
            reason: StopReason::HeldBack,
            resets: None,
            said_at: None,
            ready: Vec::new(),
            waits_on: Vec::new(),
            held_back: Some(held),
            ..self
        }
    }
}

/// Why a seat's run stopped. In JSON it is written as its variant's
/// name in snake case (`usage_limit`, `work_ready`); a reason is matched
/// by its variant, never by that word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The agent tool's usage limit was reached.
    UsageLimit,
    /// The seat reported a setup fault in its run.
    SetupFault,
    /// The seat reported setup faults in a run that finished normally,
    /// each about an item it held that has merged since from its claim
    /// (`crate::fault`): it is treated as a seat whose run stopped for
    /// want of work.
    FaultOver,
    /// The person paused the seat.
    Paused,
    /// It finished holding no item, with items it could claim.
    WorkReady,
    /// It finished holding no item, with none it could claim.
    NothingLeft,
    /// It finished with an item in hand.
    Holding,
    /// Its run was cut off before the agent tool reported a result:
    /// killed, or the tool did not start.
    NoResult,
    /// The agent tool could not reach its service.
    Unreachable,
    /// The agent tool reported an error of another kind.
    Error,
    /// The supervisor, which is alive, will start it again.
    Waiting,
    /// It holds back near its usage limit (`crate::hold_back`): a usage
    /// window is at the share the person set for the seat, and it takes
    /// nothing new until that window resets.
    HeldBack,
}

/// Why a seat stopped, the first that holds: the agent tool's usage
/// limit, which its last result says; a setup fault the seat reported
/// in that run (`fault`), which stands; a pause by the person; a run
/// that finished normally after faults the seat reported in it each of
/// which is over, since an over fault leaves the stop to how the run
/// ended and a run that ended in failure keeps its failure; a run that
/// finished normally holding no item while the open phase has items it could claim
/// (`claimable`), which is `work_ready`, since a seat is to stop for
/// want of work only when there is none; the same with none, which is
/// how a seat stops once nothing is left for it; a run that finished
/// normally with an item in hand (`State::in_hand`), which is `holding`,
/// since that item is the seat's to carry to its merge; and otherwise
/// as the run ended: `no_result` where the tool reported no result,
/// `unreachable` where it could not reach its service, `error` where it
/// reported an error of another kind. The stop has no last line;
/// [`stop_of`] gives it one from the run's file.
pub fn stopped(
    end: crate::runner::RunEnd,
    fault: crate::fault::Fault,
    paused: bool,
    holds: bool,
    claimable: Vec<String>,
) -> Stopped {
    use crate::fault::Fault;
    use crate::runner::RunEnd;
    let (reason, resets) = match end {
        RunEnd::UsageLimit { resets, .. } => (StopReason::UsageLimit, resets),
        _ if fault == Fault::Stands => (StopReason::SetupFault, None),
        _ if paused => (StopReason::Paused, None),
        RunEnd::Finished if fault == Fault::Over => (StopReason::FaultOver, None),
        RunEnd::Finished if holds => (StopReason::Holding, None),
        RunEnd::Finished if !claimable.is_empty() => (StopReason::WorkReady, None),
        RunEnd::Finished => (StopReason::NothingLeft, None),
        RunEnd::NoResult => (StopReason::NoResult, None),
        RunEnd::Unreachable => (StopReason::Unreachable, None),
        RunEnd::Error => (StopReason::Error, None),
    };
    let ready = if reason == StopReason::WorkReady {
        claimable
    } else {
        Vec::new()
    };
    Stopped::new(reason, resets, ready, Vec::new(), None)
}

/// The open phase's items a seat in `role` could claim now, in id
/// order: what `ris ready` lists for it, which is the items that are
/// ready with every dependency merged, for a role that takes items.
pub fn claimable(l: &Loaded, role: Role) -> Vec<String> {
    let Some(open) = l.state.open_phase().map(|p| p.id) else {
        return Vec::new();
    };
    if !role.writes() {
        return Vec::new();
    }
    l.state
        .ready()
        .filter(|i| i.phase == Some(open))
        .map(|i| i.id.to_string())
        .collect()
}

/// A stop's reason in a few words, as every view says it: `resets`,
/// `said_at` and `ready` as the stop has them. A usage limit is said as
/// the tool's words at the time it said them, where that is known.
fn reason_words(
    reason: StopReason,
    resets: Option<&str>,
    said_at: Option<u64>,
    ready: &[String],
) -> String {
    match reason {
        StopReason::UsageLimit => limit_words(resets, said_at),
        StopReason::SetupFault => "setup fault".into(),
        StopReason::FaultOver => {
            "its setup fault was raised over an item that has since merged".into()
        }
        StopReason::Paused => "paused by the person".into(),
        StopReason::WorkReady => format!("work ready for it: {}", ready.join(", ")),
        StopReason::NothingLeft => "nothing left to claim".into(),
        StopReason::Holding => "finished with an item in hand".into(),
        StopReason::NoResult => "cut off before its agent tool reported a result".into(),
        StopReason::Unreachable => "its agent tool could not reach its service".into(),
        StopReason::Error => "its agent tool reported an error".into(),
        StopReason::Waiting => "waiting for more".into(),
        // Its words are worked out from the windows that hold it
        // (`Stopped::held_back`), which a reason alone does not carry.
        StopReason::HeldBack => "held back near its usage limit".into(),
    }
}

/// A usage limit's stop in words: when its tool said so (`said_at`),
/// where that is known, so that the words are read as the tool's at
/// that time, then when the limit resets in the tool's words (`resets`).
fn limit_words(resets: Option<&str>, said_at: Option<u64>) -> String {
    let said = said_at.map(|at| format!("as its tool said at {}", clock(at)));
    match (said, resets) {
        (Some(said), Some(at)) => format!("usage limit, {said}: resets {at}"),
        (Some(said), None) => format!("usage limit, {said}"),
        (None, Some(at)) => format!("usage limit, resets {at}"),
        (None, None) => "usage limit".into(),
    }
}

/// A seat's stop, from its latest run file in `runs` as `reads` reads
/// it; `None` when it has never run or the file cannot be read.
fn stop_of(
    runs: &Path,
    seat: &str,
    reads: &dyn Adapter,
    fault: crate::fault::Fault,
    paused: bool,
    holds: bool,
    claimable: Vec<String>,
) -> Option<Stopped> {
    let path = crate::runner::latest_run(runs, seat)?;
    let text = std::fs::read_to_string(path).ok()?;
    Some(Stopped {
        last: crate::runner::last_line(reads, &text, ACTIVITY_WIDTH),
        ..stopped(reads.run_end(&text), fault, paused, holds, claimable)
    })
}

/// The adapter that reads `seat`'s latest run in `runs`: the one its
/// `run_started` event gives, whose sequence number the run's file
/// carries, and the seat's own (`cfg`) when it has not run or the
/// record cannot be read. A seat moved to another tool since its last
/// run still has that run read as the tool that wrote it.
pub fn reads_latest(
    l: &Loaded,
    runs: &Path,
    seat: &str,
    cfg: &crate::config::AgentConfig,
) -> &'static dyn Adapter {
    let recorded = crate::runner::latest_run(runs, seat)
        .and_then(|file| crate::runner::run_number(&file, seat))
        .and_then(|n| l.log_text(n, "runner"));
    crate::adapter::reading(cfg, recorded)
}

/// The model the run of `seat` kept in `file` was started with, as its
/// `run_started` event records it: `Some(None)` for a run started on
/// the tool's default, and `None` when the record cannot be read.
pub fn run_asked(l: &Loaded, file: &Path, seat: &str) -> Option<Option<String>> {
    let n = crate::runner::run_number(file, seat)?;
    // Every `run_started` event gives its runner, so a record without
    // one is no run's record.
    l.log_text(n, "runner")?;
    Some(l.log_text(n, "model").map(str::to_owned))
}

/// How long a seat's last activity line may be on screen.
const ACTIVITY_WIDTH: usize = 60;

/// A running seat's activity, from its latest run file as `reads` reads
/// it: the file's last modification is when its output last changed.
/// `None` when it has no run file or the file cannot be read.
pub fn activity(
    runs: &Path,
    seat: &str,
    reads: &dyn Adapter,
    quiet_after: u64,
    now: SystemTime,
) -> Option<Activity> {
    let path = crate::runner::latest_run(runs, seat)?;
    let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let quiet = now.duration_since(modified).unwrap_or(Duration::ZERO);
    Some(Activity {
        last: crate::runner::last_activity(reads, &text, ACTIVITY_WIDTH),
        quiet_seconds: quiet.as_secs(),
        stuck: quiet > Duration::from_secs(quiet_after),
    })
}

/// A time in milliseconds since the Unix epoch as people read it, in
/// UTC to the minute: `2026-12-24 15:30 UTC`. Its milliseconds as they
/// are where the time is past what a date can hold.
pub fn clock(millis: u64) -> String {
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute] UTC");
    i128::from(millis)
        .checked_mul(1_000_000)
        .and_then(|nanos| time::OffsetDateTime::from_unix_timestamp_nanos(nanos).ok())
        .and_then(|at| at.format(&format).ok())
        .unwrap_or_else(|| format!("{millis} ms after the epoch"))
}

/// A span of seconds as people say it: `45s`, `12m`, `3h`, `2d`.
pub fn ago(seconds: u64) -> String {
    match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// A worktree git has registered for the repository: where it is, and
/// the branch it has checked out, `None` when its head is detached (as
/// it is while a rebase is unfinished there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

/// Every worktree of the repository at `root`, as `git worktree list
/// --porcelain` gives them.
pub fn worktrees(root: &Path) -> Vec<Worktree> {
    git(root, &["worktree", "list", "--porcelain"])
        .map(|list| worktrees_listed(&list))
        .unwrap_or_default()
}

/// The worktrees in `list`, the output of `git worktree list
/// --porcelain`: a stanza per worktree, its first line `worktree
/// <path>`, with a `branch refs/heads/<name>` line when it is on a
/// branch.
pub fn worktrees_listed(list: &str) -> Vec<Worktree> {
    list.split("\n\n")
        .filter_map(|stanza| {
            let path = stanza.lines().find_map(|l| l.strip_prefix("worktree "))?;
            let branch = stanza
                .lines()
                .find_map(|l| l.strip_prefix("branch refs/heads/"));
            Some(Worktree {
                path: PathBuf::from(path),
                branch: branch.map(str::to_owned),
            })
        })
        .collect()
}

/// `seat`'s worktree, among `trees`: the one git has registered at the
/// path the configuration gives for the seat (`Config::worktree_path`),
/// whatever it has checked out. This is the one statement of where a
/// seat's worktree is; `None` when git has no worktree there.
pub fn seat_worktree<'a>(p: &Project, trees: &'a [Worktree], seat: &str) -> Option<&'a Worktree> {
    let place = real(&p.config.worktree_path(&p.root, seat));
    trees.iter().find(|t| real(&t.path) == place)
}

/// `path` with its links resolved, where it exists; as given otherwise.
/// Git and the configuration may give one directory by two paths (a
/// temporary directory behind a link, say).
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

/// A rebase left unfinished in a worktree: the branch being rebased,
/// and what onto, as git records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Rebase {
    /// The branch the rebase is of.
    pub branch: String,
    /// What it is onto: a branch whose tip is that commit, or the
    /// commit's short hash where no branch is there.
    pub onto: String,
}

/// The rebase unfinished in the worktree at `dir`, if any
/// (`crate::git::unfinished_rebase`), with what it is onto named.
pub fn rebase_in(dir: &Path) -> Option<Rebase> {
    let state = crate::git::unfinished_rebase(dir)?;
    let onto = state.onto.as_str();
    let named = git(
        dir,
        &[
            "for-each-ref",
            "--points-at",
            onto,
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )
    .and_then(|b| b.lines().next().map(str::to_owned));
    Some(Rebase {
        branch: state.head_name.trim_start_matches("refs/heads/").to_owned(),
        onto: named
            .or_else(|| git(dir, &["rev-parse", "--short", onto]))
            .unwrap_or_else(|| onto.to_owned()),
    })
}

/// The open phase's branch, when phase branches are on and it exists.
/// Merges land there. It is checked out in no worktree, and a merge
/// moves it by a compare-and-swap ref update, which needs only the git
/// directory; a project whose main checkout still has it checked out
/// is moved there by a fast-forward instead.
pub fn phase_branch(p: &Project, l: &Loaded) -> Option<String> {
    if !p.config.phase_branches {
        return None;
    }
    let name = l.phase_branch(l.state.open_phase()?);
    crate::git::branch_exists(&p.root, &name).then_some(name)
}

/// The branch a merge from a worktree lands on: the phase's branch,
/// or with none whatever the main checkout is on, which must then be a
/// branch.
pub fn landing_branch(p: &Project, l: &Loaded) -> Result<String, CliError> {
    if let Some(phase) = phase_branch(p, l) {
        return Ok(phase);
    }
    let here = crate::git::current_branch(&p.root).map_err(CliError::Other)?;
    if here == "HEAD" {
        return Err(CliError::Other(
            "refused: the main checkout is on no branch, so there is none for the merge to land \
             on\n  next: the person checks out there the branch merges land on, and the merge is \
             asked for again"
                .into(),
        ));
    }
    Ok(here)
}

/// The worktree that has `branch` checked out, if any.
pub fn checked_out(root: &Path, branch: &str) -> Option<PathBuf> {
    worktrees(root)
        .into_iter()
        .find(|t| t.branch.as_deref() == Some(branch))
        .map(|t| t.path)
}

pub fn seats(p: &Project, l: &Loaded) -> Vec<Seat> {
    let trees = worktrees(&p.root);
    let here = crate::git::current_branch(&p.root).ok();
    let phase_branch = phase_branch(p, l).or_else(|| here.clone());
    let beside = beside(p, l);
    p.config
        .agents
        .iter()
        .map(|(name, cfg)| {
            let Position {
                claim,
                claim_state,
                running,
                activity,
                stopped,
                next,
                work,
            } = position(p, l, &beside, name, cfg);
            let adapter = crate::adapter::named(cfg.runner.as_deref());
            // Its own worktree if it writes and has one, whatever that
            // has checked out. Otherwise an auditor, an advisor, and a
            // lead working at width one, use the main checkout; a
            // builder without one has nowhere to work yet.
            let (path, branch, rebase) = match seat_worktree(p, &trees, name) {
                Some(t) if cfg.role.writes() => {
                    (Some(t.path.clone()), t.branch.clone(), rebase_in(&t.path))
                }
                _ if cfg.role != Role::Builder => (Some(p.root.clone()), here.clone(), None),
                _ => (None, None, None),
            };
            let worktree = path.map(|path| Place {
                shown: shown(p, &path),
                path,
            });
            // While a rebase is unfinished, its branch is the seat's
            // work, measured against the phase branch as any other.
            let measured = branch
                .clone()
                .or_else(|| rebase.as_ref().map(|r| r.branch.clone()));
            let (ahead, behind) = match (&measured, &phase_branch) {
                (Some(b), Some(ph)) if b != ph => git(
                    &p.root,
                    &[
                        "rev-list",
                        "--left-right",
                        "--count",
                        &format!("{b}...{ph}"),
                    ],
                )
                .and_then(|s| {
                    let counts: Vec<Option<u32>> = s
                        .split_whitespace()
                        .take(2)
                        .map(|n| n.parse::<u32>().ok())
                        .collect();
                    match counts[..] {
                        [Some(a), Some(b)] => Some((a, b)),
                        _ => None,
                    }
                })
                .map_or((None, None), |(a, b)| (Some(a), Some(b))),
                (Some(_), Some(_)) => (Some(0), Some(0)),
                _ => (None, None),
            };
            let uncommitted = worktree.as_ref().and_then(|w| {
                crate::git::status(&w.path, &[])
                    .ok()
                    .map(|s| s.lines().count() as u32)
            });
            let paused = l.state.paused.contains(&AgentName(name.clone()));
            let usage = crate::usage_windows::latest(&p.root, name);
            let hold_back_unmatched = crate::hold_back::unmatched(&cfg.hold_back, usage.as_ref())
                .into_iter()
                .map(str::to_owned)
                .collect();
            Seat {
                seat: name.clone(),
                role: cfg.role,
                worktree,
                branch,
                rebase,
                claim,
                claim_state,
                ahead,
                behind,
                uncommitted,
                paused,
                stop_at: l.state.stop_at(&AgentName(name.clone())),
                finishing: l.state.finishing.contains(&AgentName(name.clone())),
                running,
                activity,
                faults: faults_of(l, name),
                waits: crate::held::waits(l, &AgentName(name.clone())),
                stopped,
                last_run: last_run_use(l, name),
                usage,
                usage_unread: crate::usage_ask::note(&p.root, name).and_then(|n| n.unread),
                hold_back: cfg.hold_back.clone(),
                hold_back_unmatched,
                next,
                runner: adapter
                    .map(|a| a.name().to_owned())
                    .or_else(|| cfg.runner.clone())
                    .unwrap_or_default(),
                model: cfg.model.clone(),
                runs_name_model: adapter.is_some_and(|a| a.names_model()),
                reasoning: cfg.reasoning_level().to_owned(),
                person_setup: p.config.runner.loads_person_setup(cfg),
                held_by: adapter
                    .into_iter()
                    .flat_map(|a| a.held_by())
                    .map(|line| (*line).to_owned())
                    .collect(),
                work,
                checkpoints: crate::checkpoint::standing_for(l, &AgentName(name.clone())),
                checkpoints_refused: crate::checkpoint::refused_for(l, &AgentName(name.clone())),
            }
        })
        .collect()
}

/// What a seat's position is read from beside the log and the
/// configuration, read once for every seat of a view.
struct Beside {
    /// Where the seats' run files are kept.
    runs: PathBuf,
    now: SystemTime,
    /// The same moment in milliseconds since the Unix epoch, as the log
    /// keeps its times.
    now_millis: u64,
    /// Whether the supervisor is alive, and so starts a waiting seat.
    supervised: bool,
    line: crate::merge_line::Line,
    work: Vec<crate::work::Running>,
    holder: Option<crate::merge_lock::Holder>,
    clock: crate::check_clock::Clock,
}

fn beside(p: &Project, l: &Loaded) -> Beside {
    let work = crate::work::running(&p.root);
    Beside {
        runs: p.runs_dir(),
        now: SystemTime::now(),
        now_millis: crate::project::now_millis(),
        supervised: supervisor_alive(p),
        line: crate::merge_line::line(&l.log),
        holder: crate::merge_lock::holder(&p.root),
        clock: clock_of(p, l, &work),
        work,
    }
}

/// What a seat is doing, as `ris status` and `ris summary` both give
/// it: what it holds, whether its agent runs and what that last did,
/// why it stopped where it does not, the command that starts it, and
/// the work its commands left running apart from them.
struct Position {
    claim: Option<String>,
    claim_state: Option<&'static str>,
    running: bool,
    activity: Option<Activity>,
    stopped: Option<Stopped>,
    next: Option<String>,
    work: Vec<crate::schema::SeatWork>,
}

/// The position of the seat `name`, bound as `cfg` says. It is running
/// where the log has a run of its started and not stopped and that run
/// still has its process ([`run_alive`]). A run whose process is gone
/// stays in the log as running until a supervisor records its stop, and
/// a machine cut off may have none; here it is a seat that stopped, with
/// the reason its run file gives.
fn position(
    p: &Project,
    l: &Loaded,
    beside: &Beside,
    name: &str,
    cfg: &crate::config::AgentConfig,
) -> Position {
    let (claim, claim_state) = in_hand_of(l, name).unzip();
    let running = l.state.running.contains_key(&AgentName(name.to_owned())) && run_alive(p, name);
    let activity = running
        .then(|| {
            activity(
                &beside.runs,
                name,
                reads_latest(l, &beside.runs, name, cfg),
                p.config.runner.quiet_after_seconds,
                beside.now,
            )
        })
        .flatten();
    let stopped = if running {
        None
    } else {
        let fault = crate::fault::of(l, &AgentName(name.to_owned()));
        let stop = run_stop(l, fault, &beside.runs, name, cfg);
        shown_stop(p, l, name, beside.supervised, stop)
    };
    Position {
        claim,
        claim_state,
        running,
        activity,
        stopped,
        next: next_of(name, running, started(p, name)),
        work: work_of(
            &beside.work,
            beside.holder.as_ref(),
            &beside.line,
            &beside.clock,
            beside.now_millis,
            &l.state,
            name,
        ),
    }
}

/// The checks the running `work` is on, as the log in `l` has them, with
/// the open phase's runs (none with no phase open) and the project's
/// `[runner] check_stuck_multiple`.
fn clock_of(p: &Project, l: &Loaded, work: &[crate::work::Running]) -> crate::check_clock::Clock {
    let since = l.state.open_phase().map_or(u64::MAX, |phase| phase.at);
    crate::check_clock::clock(&l.log, work, since, p.config.runner.check_stuck_multiple)
}

/// Why a seat's line marks it possibly stuck, in words; none where it
/// does not. Where handed-over work of the seat runs, from the check it
/// runs, since its agent then waits on the command and says nothing:
/// once that check has run past its multiple of its usual time, and
/// never with no usual time to go by. Where none runs, from its
/// output's quiet, as `activity` has it.
pub fn stuck_said(activity: Option<&Activity>, work: &[crate::schema::SeatWork]) -> Option<String> {
    if work.is_empty() {
        return activity
            .filter(|a| a.stuck)
            .map(|a| format!("possibly stuck: quiet {}", ago(a.quiet_seconds)));
    }
    work.iter()
        .filter_map(|w| w.check.as_ref())
        .find(|c| c.stuck)
        .map(|c| {
            format!(
                "possibly stuck: check {} has run {}, usually {}",
                c.check,
                ago(c.seconds),
                ago(c.usual_seconds.unwrap_or_default())
            )
        })
}

/// Of the work running apart from its command, `seat`'s, with where each
/// merge stands with the merge lock that `holder` holds and in the
/// `line` of merges at `now` (milliseconds since the Unix epoch), where
/// each item stands, `state` being the log's, and the check each runs
/// as `clock` has it.
pub fn work_of(
    work: &[crate::work::Running],
    holder: Option<&crate::merge_lock::Holder>,
    line: &crate::merge_line::Line,
    clock: &crate::check_clock::Clock,
    now: u64,
    state: &ris_core::state::State,
    seat: &str,
) -> Vec<crate::schema::SeatWork> {
    work.iter()
        .filter(|w| w.seat == seat)
        .map(|w| {
            let stage = stage_of(w, holder, state);
            // The work of `ris done` is at its merge once its checks have
            // passed, as the work of `ris merge` is from its start.
            let merges = stage != crate::schema::WorkStage::Checks;
            let merge_lock = holder
                .filter(|_| merges)
                .map(|h| crate::schema::SeatMergeLock {
                    holds: h.of == w.item.to_string(),
                    holder: h.of.clone(),
                    holder_seat: h.seat.clone(),
                });
            let merge_line = merges.then(|| waits_in(line, w.item, now)).flatten();
            crate::schema::SeatWork {
                item: w.item,
                command: w.kind.word().to_owned(),
                waited: w.waited,
                said: stage_said(stage, merge_line.as_ref(), merge_lock.as_ref()),
                merge_lock,
                stage,
                merge_line,
                check: crate::check_clock::of_work(clock, seat, w.item, now),
            }
        })
        .collect()
}

/// What the merge of `item` waits for in `line` at `now`: nothing where
/// it is first, or not in the line.
pub fn waits_in(
    line: &crate::merge_line::Line,
    item: ris_core::ids::ItemId,
    now: u64,
) -> Option<crate::schema::SeatMergeLine> {
    let ahead = crate::merge_line::place(line, item).filter(|ahead| *ahead > 0)?;
    let merging = line.asked.first()?;
    Some(crate::schema::SeatMergeLine {
        ahead,
        merging: merging.item,
        merging_seat: merging.seat.to_string(),
        merging_seconds: now.saturating_sub(line.turn_since) / 1000,
    })
}

/// What the merge `seat` asked for waits for in `line` at `now`, where
/// its process runs in the project at `root`: nothing where the seat has
/// no merge in the line, where its merge is first, and where its process
/// is gone, since that merge leaves the line.
fn merge_waits(
    root: &Path,
    line: &crate::merge_line::Line,
    seat: &str,
    now: u64,
) -> Option<crate::schema::SeatMergeLine> {
    line.asked
        .iter()
        .find(|asked| asked.seat.0 == seat)
        .filter(|asked| crate::work::merging(root, asked.item))
        .and_then(|asked| waits_in(line, asked.item, now))
}

/// Where work `w` stands, `holder` holding the merge lock and `state`
/// being the log's ([`work_stage`]).
fn stage_of(
    w: &crate::work::Running,
    holder: Option<&crate::merge_lock::Holder>,
    state: &ris_core::state::State,
) -> crate::schema::WorkStage {
    work_stage(
        w.kind,
        matches!(
            state.items.get(&w.item).map(|i| &i.state),
            Some(ItemState::Done { .. })
        ),
        holder.is_some_and(|h| h.of == w.item.to_string()),
    )
}

/// Where work of `kind` stands, on an item `done` or not, whose merge
/// `holds` the merge lock or not: the work of `ris done` runs its
/// checks until the item is done, and then its merge.
pub fn work_stage(kind: crate::work::Kind, done: bool, holds: bool) -> crate::schema::WorkStage {
    use crate::schema::WorkStage;
    match (kind, done, holds) {
        (crate::work::Kind::Done, false, _) => WorkStage::Checks,
        (_, _, true) => WorkStage::Merging,
        (_, _, false) => WorkStage::MergeLine,
    }
}

/// The lock a seat's live run holds, which also gives its process.
pub fn run_lock_file(p: &Project, seat: &str) -> PathBuf {
    p.runs_dir().join(format!("{seat}.lock"))
}

/// The lock the project's supervisor (`crate::supervise`) holds for as
/// long as it lives, which also gives its process.
pub fn supervisor_lock_file(p: &Project) -> PathBuf {
    p.runs_dir().join("supervisor.lock")
}

/// The lock a run of the checks that run after merges holds for as long
/// as it goes (`ris after-merge`), so that one goes at a time.
pub fn after_merge_lock_file(p: &Project) -> PathBuf {
    p.runs_dir().join("after-merge.lock")
}

/// The worktree the checks that run after merges run in, kept from one
/// run to the next so that what git ignores there (a build cache) is
/// kept. It is in the main checkout at `root`, and the person's run
/// works in it outside any sandbox, so no seat may write it
/// (`crate::runner::protected`).
pub fn after_merge_dir(root: &Path) -> PathBuf {
    root.join(crate::project::DIR).join("after-merge")
}

/// The file ris writes in the worktree at [`after_merge_dir`] each time
/// it has checked a commit out there, which marks the worktree as made
/// by a ris that denies it to seats. A worktree without it may have been
/// written by a seat before that deny, in what git ignores and so keeps,
/// and is removed and made again before the checks run in it.
pub fn after_merge_mark(root: &Path) -> PathBuf {
    made_mark(&after_merge_dir(root))
}

/// The cargo home the builds the person's process runs on its own build
/// with, in the main checkout at `root`
/// (`crate::checks::persons_environment` lists them: the checks after
/// merges, the closing checks and the `[install]` build). The
/// person's runs build outside any sandbox, and cargo compiles and runs
/// the build scripts of the dependency sources it has unpacked in its
/// home, so no seat may write it (`crate::runner::protected`), and the
/// seats' own cargo home, which they may write as a build cache, is not
/// the one those runs use.
pub fn after_merge_cargo_home(root: &Path) -> PathBuf {
    root.join(crate::project::DIR).join("after-merge-cargo")
}

/// The file ris writes in the cargo home at [`after_merge_cargo_home`]
/// when it makes it, which marks the home as made by a ris that denies it
/// to seats; a home without it is removed and made again, as the
/// worktree without its mark is.
pub fn after_merge_cargo_mark(root: &Path) -> PathBuf {
    made_mark(&after_merge_cargo_home(root))
}

/// The mark ris writes in a directory of the checks after merges that it
/// made itself, once seats were denied it.
fn made_mark(dir: &Path) -> PathBuf {
    dir.join(".ris-made-fresh")
}

/// Whether a run of the checks that run after merges is going: whether
/// its lock is owned.
pub fn after_merge_running(p: &Project) -> bool {
    crate::lock::owned(&after_merge_lock_file(p)) == Some(true)
}

/// Where each check that runs after merges stands on the head of the
/// open phase's work, as `ris phase close` reads it; none with no phase
/// open.
pub fn after_merge(p: &Project, l: &Loaded) -> Vec<crate::schema::AfterMergeCheck> {
    let checks = p.checks.after_merge();
    match l.state.open_phase() {
        Some(phase) if !checks.is_empty() => {
            crate::after_merge::standing(l, phase.id, &checks, crate::review::tip(p, l).as_ref())
        }
        _ => Vec::new(),
    }
}

/// Whether the project's supervisor is alive: whether its lock is
/// owned. No lock file, or one that is free, is no supervisor.
pub fn supervisor_alive(p: &Project) -> bool {
    crate::lock::owned(&supervisor_lock_file(p)) == Some(true)
}

/// The seats the supervisor starts: those the configuration has `ris
/// up` start, with their roles, in its order.
pub fn supervised(p: &Project) -> Vec<crate::supervise::Seat> {
    p.config
        .agents
        .keys()
        .filter_map(|name| supervised_seat(p, name))
        .collect()
}

/// `seat` as the supervisor starts it, where the configuration has
/// `ris up` start it (`crate::config::started`).
fn supervised_seat(p: &Project, seat: &str) -> Option<crate::supervise::Seat> {
    crate::config::started(&p.config.agents, seat).map(|cfg| crate::supervise::Seat {
        name: AgentName(seat.to_owned()),
        role: cfg.role,
    })
}

/// Whether `seat` waits for the supervisor to start it again, with the
/// log as `l` holds it ([`wait_of`]).
pub fn waits(p: &Project, l: &Loaded, seat: &str) -> bool {
    wait_of(p, l, seat).is_some()
}

/// `seat`'s wait for the supervisor to start it again, with the log as
/// `l` holds it: where the seat is one the supervisor starts, by the
/// supervisor's rule (`crate::supervise::waits`) under the project's
/// configuration.
fn wait_of(p: &Project, l: &Loaded, seat: &str) -> Option<crate::supervise::Waiting> {
    let seat = supervised_seat(p, seat)?;
    crate::supervise::waits(
        l,
        &seat,
        p.config.runner.wait_for_work,
        p.config.spot_check.scope,
        &stop_reason_in(p),
    )
}

/// Why a seat's latest run stopped, with the log and the seat's faults
/// as given, as the supervisor's rules ask it
/// (`crate::supervise::Stopped`).
pub fn stop_reason_in(
    p: &Project,
) -> impl Fn(&Loaded, crate::fault::Fault, &AgentName) -> Option<StopReason> + '_ {
    move |l, fault, seat| stop_reason(p, l, fault, &seat.0).map(|st| st.reason)
}

/// Where the project's supervisor stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Supervisor {
    /// The supervisor is alive: it starts the seats when their rules say
    /// (`crate::supervise`).
    pub alive: bool,
    /// A seat is due to run or waits to be started again, which no one
    /// does while the supervisor is not alive: one is running, brought
    /// up and not started yet, waits for more work, or has checks or a
    /// merge running.
    pub due: bool,
    /// Latest recorded exit when the supervisor is down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_end: Option<SupervisorEnd>,
    /// Latest recorded lock owner while down, with its own exit if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_run: Option<SupervisorRun>,
    /// The seats the supervisor starts that neither run nor are paused
    /// and have something in their queue, in the configuration's order:
    /// work that waits for a seat to be started, which `ris up` starts.
    pub queued: Vec<Queued>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SupervisorRun {
    /// Sequence of the owner's start event.
    pub started: u64,
    /// The matching exit, or null if none was recorded.
    pub end: Option<SupervisorEnd>,
    /// Where no exit was recorded, the last lines this supervisor printed,
    /// oldest first, as its output file holds them
    /// (`crate::supervisor_out::said`); empty where an exit was recorded
    /// or the file holds none.
    pub said: Vec<String>,
}

/// A seat with something in its queue and no run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Queued {
    pub seat: String,
    /// What is in its queue, by id or review kind, as
    /// `crate::wait::queue` lists it.
    pub queue: Vec<String>,
}

/// Where the project's supervisor stands, with the log as `l` holds it.
pub fn supervisor(p: &Project, l: &Loaded) -> Supervisor {
    let seats = supervised(p);
    let waiting = |s: &crate::supervise::Seat| {
        waits(p, l, &s.name.0) || restart_of(p, l, &s.name.0).is_some()
    };
    let busy = |s: &crate::supervise::Seat| working(p, &s.name.0);
    let alive = supervisor_alive(p);
    Supervisor {
        due: crate::supervise::due(l, &seats, &waiting, &busy),
        queued: queued(l, &seats),
        alive,
        latest_run: if alive {
            None
        } else {
            latest_run(l).map(|run| SupervisorRun {
                said: match run.end {
                    None => crate::supervisor_out::said_in(p, run.started),
                    Some(_) => Vec::new(),
                },
                ..run
            })
        },
        last_end: if alive {
            None
        } else {
            l.log.iter().rev().find_map(|event| match event.structure {
                Structure::SupervisorEnded { reason, .. } => Some(reason),
                _ => None,
            })
        },
    }
}

fn latest_run(l: &Loaded) -> Option<SupervisorRun> {
    let started = l
        .log
        .iter()
        .rev()
        .find(|event| matches!(event.structure, Structure::SupervisorStarted))?
        .seq;
    let end = l
        .log
        .iter()
        .rev()
        .take_while(|event| event.seq > started)
        .find_map(|event| match event.structure {
            Structure::SupervisorEnded {
                started: Some(seq),
                reason,
            } if seq == started => Some(reason),
            _ => None,
        });
    Some(SupervisorRun {
        started,
        end,
        said: Vec::new(),
    })
}

/// Each of `seats` that neither runs nor is paused, with what its queue
/// holds, where that is anything.
pub fn queued(l: &Loaded, seats: &[crate::supervise::Seat]) -> Vec<Queued> {
    seats
        .iter()
        .filter(|s| crate::supervise::idle(l, &s.name))
        .map(|s| Queued {
            seat: s.name.0.clone(),
            queue: crate::wait::queue(l, &s.name, s.role),
        })
        .filter(|q| !q.queue.is_empty())
        .collect()
}

/// What is said of the supervisor: that it is running; or, where it is
/// not while a seat has something in its queue, that nothing will be
/// started, what waits, and the command that starts it; where it is not
/// while a seat is due to run, that nothing will be started and the
/// command that brings it back; or that it is not running.
pub fn supervisor_line(s: &Supervisor) -> String {
    const UNSTARTED: &str = "supervisor: not running, so no seat will be started or started again";
    let line = match (s.alive, s.due, s.queued.as_slice()) {
        (true, _, _) => "supervisor: running; it starts the seats".to_owned(),
        (false, _, [_, ..]) => {
            let waits: String = s
                .queued
                .iter()
                .map(|q| format!("\n  {} has in its queue: {}", q.seat, q.queue.join(", ")))
                .collect();
            format!("{UNSTARTED}{waits}\n  next: `ris up` brings it back, and it starts them")
        }
        (false, true, []) => format!("{UNSTARTED}\n  next: `ris up` brings it back"),
        (false, false, []) => "supervisor: not running; `ris up` starts it".to_owned(),
    };
    match ending(s) {
        Ending::None => line,
        Ending::Unrecorded(said) => {
            let printed: String = said.iter().map(|l| format!("\n    {l}")).collect();
            let heading = if said.is_empty() {
                ""
            } else {
                "; it printed last:"
            };
            format!("{line}\n  supervisor ended with no record{heading}{printed}")
        }
        Ending::Recorded(reason) => {
            let why = match reason {
                SupervisorEnd::NothingLeft => "nothing left to do".to_owned(),
                SupervisorEnd::AnotherAlive => "another supervisor was alive".to_owned(),
                SupervisorEnd::HandedOver => "handed over to the installed ris".to_owned(),
                SupervisorEnd::Error(kind) => {
                    let name =
                        serde_json::to_value(kind).expect("error kinds serialize as strings");
                    format!("error ({})", name.as_str().expect("unit variant"))
                }
            };
            format!("{line}\n  last recorded exit: {why}")
        }
    }
}

/// How a supervisor that is down last ended, as [`Supervisor`] holds it.
enum Ending<'a> {
    /// The log records no supervisor's start and none's end.
    None,
    /// The latest supervisor to hold the lock ended with no record: the
    /// lines it printed last (`SupervisorRun::said`).
    Unrecorded(&'a [String]),
    /// The end recorded: the latest lock owner's own, or, where the log
    /// records no start, the latest recorded.
    Recorded(SupervisorEnd),
}

/// How the supervisor `s`, which is down, last ended. One that is alive
/// has no end (`Ending::None`), as [`supervisor`] fills it.
fn ending(s: &Supervisor) -> Ending<'_> {
    match &s.latest_run {
        Some(SupervisorRun {
            end: None, said, ..
        }) => Ending::Unrecorded(said),
        Some(SupervisorRun { end: Some(end), .. }) => Ending::Recorded(*end),
        None => s.last_end.map_or(Ending::None, Ending::Recorded),
    }
}

/// The supervisor's state as one of three, which the window's bar marks
/// (`crates/ris/assets/work.html`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupervisorState {
    /// It is alive, and starts the seats.
    Up,
    /// It is not alive and nothing waits for it: no seat is due or has
    /// anything in its queue, and it did not end in a failure.
    Down,
    /// It is not alive, and either work waits for it (a seat is due, or
    /// has something in its queue) or it ended in a failure: with no
    /// record, or with an error recorded.
    Fault,
}

/// Which of the three states the supervisor `s` is in: the one place
/// that decides it, from the fields of `s` alone. One that is down with
/// nothing waiting for it is [`SupervisorState::Down`] however its end
/// was recorded, an error apart (nothing left, another alive, a
/// hand-over, or no supervisor ever started): it leaves nothing undone.
pub fn supervisor_state(s: &Supervisor) -> SupervisorState {
    if s.alive {
        return SupervisorState::Up;
    }
    let waits = s.due || !s.queued.is_empty();
    match ending(s) {
        _ if waits => SupervisorState::Fault,
        Ending::Unrecorded(_) | Ending::Recorded(SupervisorEnd::Error(_)) => SupervisorState::Fault,
        Ending::None | Ending::Recorded(_) => SupervisorState::Down,
    }
}

/// The supervisor `s` as a page marks it: its state
/// ([`supervisor_state`]) and what `ris status` says of it
/// ([`supervisor_line`]).
pub fn supervisor_mark(s: &Supervisor) -> crate::schema::SupervisorMark {
    crate::schema::SupervisorMark {
        state: supervisor_state(s),
        line: supervisor_line(s),
    }
}

/// A stopped seat's stop as shown: `waiting` while the supervisor is
/// alive (`supervised`) and will start it again ([`wait_of`]), with the
/// last line of the run that stopped, and otherwise as its run ended,
/// with when the supervisor starts it again by what its stop records
/// ([`restart_of`]); either way `held_back` in its place while the seat
/// holds back near its usage limit (`Stopped::held_back`) with no item in
/// hand that waits for it, with when the supervisor starts it once the
/// hold ends ([`held_restart`]): one with such an item is started to
/// finish it as any seat (`crate::hold_back::finishes`), so what that
/// item waits for is shown.
fn shown_stop(
    p: &Project,
    l: &Loaded,
    seat: &str,
    supervised: bool,
    stopped: Option<Stopped>,
) -> Option<Stopped> {
    let restarts_at = || supervised.then(|| restart_of(p, l, seat)).flatten();
    stopped.map(|st| {
        let shown = match supervised.then(|| wait_of(p, l, seat)).flatten() {
            Some(w) => Stopped {
                last: st.last,
                ..waiting_stop(&w, &AgentName(seat.to_owned()))
            },
            None => Stopped {
                restarts_at: restarts_at(),
                ..st
            },
        };
        let finishes = crate::hold_back::finishes(l, &AgentName(seat.to_owned()));
        match crate::hold_back::now(p, seat).filter(|_| !finishes) {
            Some(held) => Stopped {
                restarts_at: supervised
                    .then(|| {
                        let seat = supervised_seat(p, seat)?;
                        held_restart(l, &seat, p.config.runner.wait_for_work, held.until)
                    })
                    .flatten(),
                ..shown
            }
            .held_back(held),
            None => shown,
        }
    })
}

/// When the supervisor starts `seat`, one it starts that holds back
/// near its usage limit until `until` with no item in hand that waits
/// for it, again, with the log as `l` holds it: while the hold lasts it
/// starts the seat only to finish such an item
/// (`crate::supervise::plan`). The look after the hold ends reads the
/// log, and on such a look the supervisor asks first whether the person
/// brought the seat up (`crate::supervise::brought_up`), so such a seat
/// starts at `until` whatever its latest stop records; otherwise a start
/// that stop records (`crate::supervise::restart`) comes at the later
/// of its time and `until`. `None` where neither starts it, as for a
/// seat that waits only for more work, which a hold's end does not
/// bring.
fn held_restart(
    l: &Loaded,
    seat: &crate::supervise::Seat,
    wait_for_work: bool,
    until: u64,
) -> Option<u64> {
    crate::supervise::brought_up(l, &seat.name)
        .map(|_| until)
        .or_else(|| {
            crate::supervise::restart(l, &seat.name, wait_for_work).map(|r| r.at.max(until))
        })
}

/// When the supervisor starts `seat` again by what its latest stop
/// records (its usage limit's reset, or that its service was not
/// reached), with the log as `l` holds it: where the seat is one the
/// supervisor starts, by the supervisor's rules
/// (`crate::supervise::restart`) under the project's configuration.
fn restart_of(p: &Project, l: &Loaded, seat: &str) -> Option<u64> {
    let seat = supervised_seat(p, seat)?;
    crate::supervise::restart(l, &seat.name, p.config.runner.wait_for_work).map(|r| r.at)
}

/// The stop shown for `seat` while it waits (`w`): `waiting`, with what
/// the items it had at its stop wait for (`crate::hand::waits_on`).
pub fn waiting_stop(w: &crate::supervise::Waiting, seat: &AgentName) -> Stopped {
    Stopped::new(
        StopReason::Waiting,
        None,
        Vec::new(),
        crate::hand::waits_on(&crate::supervise::hand_at_stop(w, seat), seat),
        None,
    )
}

/// Why `seat`'s latest run stopped, as its run file and the log `l` say,
/// with its setup faults where `fault` leaves them, before any wait is
/// shown in its place: `None` where it has not run.
pub fn stop_reason(
    p: &Project,
    l: &Loaded,
    fault: crate::fault::Fault,
    seat: &str,
) -> Option<Stopped> {
    let cfg = p.config.agents.get(seat)?;
    run_stop(l, fault, &p.runs_dir(), seat, cfg)
}

/// A seat's stop from its latest run in `runs` and the log `l`, with its
/// setup faults where `fault` leaves them, its configuration `cfg`
/// giving its role and the tool that reads it.
fn run_stop(
    l: &Loaded,
    fault: crate::fault::Fault,
    runs: &Path,
    seat: &str,
    cfg: &crate::config::AgentConfig,
) -> Option<Stopped> {
    let name = AgentName(seat.to_owned());
    stop_of(
        runs,
        seat,
        reads_latest(l, runs, seat, cfg),
        fault,
        l.state.paused.contains(&name),
        l.state.in_hand(&name).next().is_some(),
        claimable(l, cfg.role),
    )
    .map(|st| st.said_at(stopped_at(l, &name)))
}

/// When `seat`'s latest run stopped, in milliseconds since the Unix
/// epoch, as its `run_stopped` in the log `l` records it: the run's end
/// (`ended_at`) for a stop recorded after the run's process was gone,
/// and otherwise the event's own time, which for a stop recorded as the
/// run ended is that end. `None` where the log records no stop since the
/// seat's latest `run_started`, as for a run whose stop is not recorded
/// yet, since an older stop is another run's.
pub fn stopped_at(l: &Loaded, seat: &AgentName) -> Option<u64> {
    let stop = crate::supervise::latest_stop(&l.log, seat)?;
    let start = crate::supervise::latest_start(&l.log, seat);
    let e = (start.is_none_or(|start| stop > start))
        .then(|| l.event(stop))
        .flatten()?;
    e.run_ended().map(|(_, ended)| ended)
}

/// A stopped seat's state in words, for a seat in `role`: what it waits
/// for, its role's work and then what its items wait for, or why it
/// stopped. A summary seat carries these words as its `stop_said`, for
/// the Progress view.
pub fn stop_said(st: &Stopped, role: Role) -> String {
    if st.reason == StopReason::Waiting {
        let all: Vec<String> = std::iter::once(crate::wait::waits_for(role).to_owned())
            .chain(st.waits_on.iter().cloned())
            .collect();
        format!("waiting for {}", all.join(", or "))
    } else {
        format!("stopped: {}", st.words)
    }
}

/// Whether the process holding a seat's run is alive: whether its run
/// lock is still held. In doubt (no lock file, as for a run started
/// before run locks were kept, or a lock that cannot be tried), alive:
/// a live run must never be cleared.
pub fn run_alive(p: &Project, seat: &str) -> bool {
    crate::lock::owned(&run_lock_file(p, seat)) != Some(false)
}

/// Whether checks or a merge that `seat`'s commands started apart from
/// themselves (`crate::work`) are running now.
pub fn working(p: &Project, seat: &str) -> bool {
    crate::work::running(&p.root).iter().any(|w| w.seat == seat)
}

/// Whether a seat that follows decisions up (`Role::follows_up`) is
/// running now: one whose run still has its process.
pub fn follower_running(p: &Project, l: &Loaded) -> bool {
    l.state.running.keys().any(|seat| {
        p.config
            .agents
            .get(&seat.0)
            .is_some_and(|c| c.role.follows_up())
            && run_alive(p, &seat.0)
    })
}

/// What a picture of the work reads beside the log, as `ris summary`
/// and the progress page both take it.
pub struct Reads {
    /// The seats whose agent is running now.
    pub running: Vec<AgentName>,
    /// Every seat, as the summary shows it.
    pub seats: Vec<crate::schema::SummarySeat>,
    /// Whether the person's review stands at the tip of the phase's
    /// work now.
    pub reviewed: bool,
    /// Where the supervisor stands.
    pub supervisor: Supervisor,
    /// Where each check that runs after merges stands on the head of the
    /// open phase's work ([`after_merge`]).
    pub after_merge: Vec<crate::schema::AfterMergeCheck>,
}

/// Read the seats' runs, the review and the supervisor, for the work as
/// `l` holds it.
pub fn reads(p: &Project, l: &Loaded) -> Reads {
    // A run whose process is gone stays in the log as running until the
    // supervisor records its stop; it is not counted here.
    let running: Vec<AgentName> = l
        .state
        .running
        .keys()
        .filter(|seat| run_alive(p, &seat.0))
        .cloned()
        .collect();
    let seats = summary_seats(p, l);
    // As the close reads it: the review stands at the tip now.
    let reviewed = crate::review::stands(l, crate::review::tip(p, l).as_ref());
    Reads {
        running,
        seats,
        reviewed,
        supervisor: supervisor(p, l),
        after_merge: after_merge(p, l),
    }
}

/// The first item `seat` has in hand (`State::in_hand`), if any, with
/// its state: `claimed`, or `done` for one finished and not merged.
pub fn in_hand_of(l: &Loaded, seat: &str) -> Option<(String, &'static str)> {
    let seat = AgentName(seat.to_owned());
    l.state.in_hand(&seat).next().map(|i| {
        let state = match i.state {
            ItemState::Done { .. } => "done",
            _ => "claimed",
        };
        (i.id.to_string(), state)
    })
}

/// Every seat as `ris summary` shows it: whether its agent is running,
/// what it holds, and for one that is not running why it stopped and
/// the command that brings it back, and the work its commands left
/// running apart from them. Read from the configuration, the log, the
/// seats' run files and the workers' records under `.osiris`, with no
/// call to git. A seat is running as [`position`] says.
pub fn summary_seats(p: &Project, l: &Loaded) -> Vec<crate::schema::SummarySeat> {
    let beside = beside(p, l);
    p.config
        .agents
        .iter()
        .map(|(name, cfg)| {
            let Position {
                claim,
                claim_state,
                running,
                activity,
                stopped,
                next,
                work,
            } = position(p, l, &beside, name, cfg);
            let seat = AgentName(name.clone());
            crate::schema::SummarySeat {
                in_hand: l.state.in_hand(&seat).map(|i| i.id).collect(),
                waits: crate::held::waits(l, &seat),
                faults: faults_of(l, name),
                run: run_of(l, &beside.runs, name, cfg, running),
                seat: name.clone(),
                role: cfg.role,
                running,
                activity,
                next_said: back_said(name, stopped.as_ref(), next.as_deref()),
                stop_said: stopped.as_ref().map(|st| stop_said(st, cfg.role)),
                stopped,
                attended: !started(p, name),
                next,
                merge_line: merge_waits(&p.root, &beside.line, name, beside.now_millis),
                claim,
                claim_state,
                work,
            }
        })
        .collect()
}

/// The setup faults `seat` reported (`ris seat fault`) since its latest
/// run started, oldest first.
fn faults_of(l: &Loaded, seat: &str) -> Vec<String> {
    l.state
        .faults
        .get(&AgentName(seat.to_owned()))
        .into_iter()
        .flatten()
        .map(|at| l.text(*at, "what").to_owned())
        .collect()
}

/// `seat`'s latest run, as its `run_started` and `run_stopped` in the
/// log `l` record it, with its closing message read from its latest run
/// file in `runs` by the tool `cfg` binds it to where it is not
/// `running`. `None` where the log records no run of it.
fn run_of(
    l: &Loaded,
    runs: &Path,
    seat: &str,
    cfg: &crate::config::AgentConfig,
    running: bool,
) -> Option<crate::schema::SeatRun> {
    let name = AgentName(seat.to_owned());
    let started_at = l.event(crate::supervise::latest_start(&l.log, &name)?)?.at;
    let closing = (!running)
        .then(|| crate::runner::latest_run(runs, seat))
        .flatten()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| crate::runner::last_said(reads_latest(l, runs, seat, cfg), &text));
    Some(crate::schema::SeatRun {
        started_at,
        ended_at: stopped_at(l, &name).filter(|_| !running),
        closing,
    })
}

/// An item a seat has in hand, as its line gives it: the id, and for
/// one finished and not merged, that it waits for its merge.
fn in_hand_words(item: &str, state: Option<&str>) -> String {
    match state {
        Some("done") => format!("{item} (done, not merged)"),
        _ => item.to_owned(),
    }
}

/// Whether `ris up` starts the seat `name`, as `config::started` says.
fn started(p: &Project, name: &str) -> bool {
    crate::config::started(&p.config.agents, name).is_some()
}

/// The command that starts the seat `name` when it is not running;
/// `None` while it runs, and for an attended seat (`started` false),
/// since `ris up` starts none: the person runs it.
fn next_of(name: &str, running: bool, started: bool) -> Option<String> {
    (!running && started).then(|| format!("ris up {name}"))
}

/// What to do for `seat`, stopped with work ready for it, `next` being
/// the command that starts it: a seat stops so when it took what it was
/// shown for an empty list, and its run says why.
fn work_ready_next(seat: &str, next: &str) -> String {
    format!("`ris logs {seat}` shows why it stopped, `{next}` starts it again")
}

/// A seat's line in `ris summary`: its name, whether it is running,
/// what it holds and what its items wait on (`crate::held`), and for a
/// seat that is not running why it stopped
/// and the command that brings it back, with what comes before that
/// command when something does.
pub fn summary_line(s: &crate::schema::SummarySeat) -> String {
    let holds = match &s.claim {
        Some(item) => format!("on {}", in_hand_words(item, s.claim_state)),
        None => "idle".to_owned(),
    };
    let merging = match &s.merge_line {
        Some(waits) => format!("{holds}; {}", crate::render::merge_line::seat_waits(waits)),
        None => holds,
    };
    let doing = std::iter::once(merging)
        .chain(s.waits.iter().map(|w| w.said.clone()))
        .join("; ");
    let name = format!("{:<10} ", s.seat);
    if s.running {
        let stuck = stuck_said(s.activity.as_ref(), &s.work).map_or(String::new(), |stuck| {
            format!("; {stuck}, `ris logs {}` shows its output", s.seat)
        });
        return format!("{name}running, {doing}{stuck}");
    }
    let state = match &s.stopped {
        Some(st) => format!("{}, {doing}", stop_said(st, s.role)),
        None if s.attended => format!("attended, {doing}"),
        None => format!("not started, {doing}"),
    };
    let then = back_said(&s.seat, s.stopped.as_ref(), s.next.as_deref())
        .map_or(String::new(), |said| format!("; {said}"));
    format!("{name}{state}{then}")
}

/// What brings `seat` back, in words, `next` being the command that
/// starts it and `stopped` why it stopped where it has run: what
/// [`next_said`] says for a seat that stopped, and the command alone
/// for one that has not run. `None` where there is no command. A
/// summary seat carries these words as its `next_said`, for the
/// Progress view, and `ris summary` says the same.
pub(crate) fn back_said(
    seat: &str,
    stopped: Option<&Stopped>,
    next: Option<&str>,
) -> Option<String> {
    next.map(|next| match stopped {
        Some(st) => next_said(seat, st, next),
        None => format!("`{next}`"),
    })
}

/// What starts `seat` again, stopped as `st` says, `next` being the
/// command that starts it: for a seat that waits, that it starts again
/// by itself, and for one stopped on its usage limit or for a service
/// not reached that the supervisor starts again, when; for any other
/// stop, that nothing does, since no
/// process waits for it (`crate::wait::waits_after` and [`shown_stop`]),
/// and what to do before `next` where something comes first.
fn next_said(seat: &str, st: &Stopped, next: &str) -> String {
    let then = match (st.reason, st.restarts_at) {
        (StopReason::Waiting, _) => {
            return format!("it starts again by itself, or `{next}` starts it now");
        }
        (StopReason::UsageLimit, Some(at)) => {
            return format!(
                "it starts again by itself once its limit resets, at {}, or `{next}` starts it now",
                clock(at)
            );
        }
        (StopReason::UsageLimit, None) => format!("`{next}` once the limit resets"),
        (StopReason::HeldBack, Some(at)) => {
            return format!(
                "it starts again by itself once the window resets, at {}; its threshold is \
                 changed with `ris seat set {seat} --hold-back` or `--clear-hold-back`",
                clock(at)
            );
        }
        (StopReason::HeldBack, None) => format!(
            "it takes nothing new until the window resets; its threshold is changed with \
             `ris seat set {seat} --hold-back` or `--clear-hold-back`, then `{next}`"
        ),
        (StopReason::SetupFault, _) => {
            format!("`ris status` says what is missing: allow it in [runner], then `{next}`")
        }
        (StopReason::WorkReady, _) => work_ready_next(seat, next),
        (StopReason::NothingLeft | StopReason::FaultOver, _) => {
            format!("`{next}` once there is more for it")
        }
        (StopReason::Holding, _) => format!("`{next}` starts it again to finish what it holds"),
        (StopReason::NoResult, _) => {
            format!("`ris logs {seat}` shows where it was cut off, `{next}` starts it again")
        }
        (StopReason::Unreachable, Some(at)) => {
            return format!(
                "it starts again by itself at {}, to try its service again, or `{next}` starts \
                 it now",
                clock(at)
            );
        }
        (StopReason::Unreachable, None) => {
            format!("`{next}` once its agent tool's service can be reached")
        }
        (StopReason::Error, _) => {
            format!("`ris logs {seat}` shows the error, `{next}` starts it again")
        }
        (StopReason::Paused, _) => format!("`{next}`"),
    };
    format!("nothing starts it again by itself: {then}")
}

fn role_word(r: Role) -> &'static str {
    r.as_str()
}

/// Paths are shown relative to the main checkout, wherever `worktrees`
/// puts them, so no absolute path reaches the screen.
fn shown(p: &Project, path: &Path) -> String {
    if path == p.root {
        return "main checkout".into();
    }
    crate::config::relative(&p.root, path).display().to_string()
}

/// Which agent tool runs a seat, whether with the person's own setup
/// for it, at which reasoning level and on which model: the model its
/// binding asks for, or that it runs on the tool's own default, which
/// is known after a run only where the tool's output gives it.
fn runs_on(s: &Seat) -> String {
    let setup = if s.person_setup { "with" } else { "without" };
    let on = format!(
        "on {} {setup} the person's setup, reasoning {}",
        s.runner, s.reasoning
    );
    match (&s.model, s.runs_name_model) {
        (Some(model), _) => format!("{on}, model {model}"),
        (None, true) => format!(
            "{on}, model: the tool's default; `ris logs {}` gives the one a run used",
            s.seat
        ),
        (None, false) => format!(
            "{on}, model: the tool's default, which its runs do not record; \
             give one in the seat's binding to know it"
        ),
    }
}

/// What a seat's worktree has checked out, as its status line says it:
/// the branch; or the rebase unfinished there, of which branch onto
/// what; or, for a worktree on neither, that its head is detached.
/// Nothing for a seat with no worktree.
fn checkout_said(s: &Seat) -> String {
    match (&s.branch, &s.rebase, &s.worktree) {
        (Some(b), _, _) => format!("  [{b}]"),
        (None, Some(r), _) => format!("  [rebase of {} onto {} unfinished]", r.branch, r.onto),
        (None, None, Some(_)) => "  [detached head]".to_owned(),
        (None, None, None) => String::new(),
    }
}

/// Where an item handed over stands, in words, at `stage` with its
/// merge waiting as `line` says and the merge lock as `lock` says: its
/// checks, or its merge in the line, with what it waits for where that
/// is known (its turn in the line of merges, then the merge lock), or
/// merging. A seat's work carries these words as its `said`, which
/// the Progress view shows, and `ris status` says the same.
pub(crate) fn stage_said(
    stage: crate::schema::WorkStage,
    line: Option<&crate::schema::SeatMergeLine>,
    lock: Option<&crate::schema::SeatMergeLock>,
) -> String {
    use crate::schema::WorkStage;
    match (stage, line, lock) {
        (WorkStage::Checks, _, _) => "its checks run".to_owned(),
        (WorkStage::Merging, _, _) => "it is merging, and holds the merge lock".to_owned(),
        // A merge that waits its turn says what it waits for in the
        // line; the lock is then the one ahead's.
        (WorkStage::MergeLine, Some(line), _) => format!(
            "its merge is in the line; {}",
            crate::render::merge_line::seat_waits(line)
        ),
        (WorkStage::MergeLine, None, Some(m)) => format!(
            "its merge is in the line; it waits for the merge lock, which {} ({}) holds",
            m.holder, m.holder_seat
        ),
        (WorkStage::MergeLine, None, None) => "its merge is in the line".to_owned(),
    }
}

/// The check a seat's handed-over work runs, in words: which, for which
/// command, for how long, how long it usually takes and from how many
/// runs, and the other seats running the same check at once.
pub fn check_said(c: &crate::schema::RunningCheck) -> String {
    let usual = match c.usual_seconds {
        Some(usual) => format!(
            "usually {} (the median of {} passing run{})",
            ago(usual),
            c.usual_runs,
            if c.usual_runs == 1 { "" } else { "s" }
        ),
        None => "no passing run in this phase to go by".to_owned(),
    };
    let alongside = if c.alongside.is_empty() {
        String::new()
    } else {
        format!(
            "; {} also run{} {} now, and they slow each other",
            c.alongside.join(", "),
            if c.alongside.len() == 1 { "s" } else { "" },
            c.check
        )
    };
    let of = match c.stage {
        ris_core::primitives::CheckStage::Done => "of ris done",
        ris_core::primitives::CheckStage::Merge => "of its merge",
    };
    format!(
        "check {} {of} running for {}, {usual}{alongside}",
        c.check,
        ago(c.seconds)
    )
}

/// What a seat's line says of the person's pause, where its pause is
/// `stop_at` and it was brought up to `finishing`: a running seat under
/// a pause is finishing, and says how far it goes.
fn pause_said(stop_at: Option<StopAt>, finishing: bool, running: bool) -> &'static str {
    match (stop_at, finishing, running) {
        (Some(StopAt::Claim), _, true) => "  paused: finishing, stops at its next claim",
        (Some(StopAt::Commit), _, true) => "  paused: finishing, stops at its commit",
        (Some(StopAt::Now), _, true) => "  paused: being ended now",
        (Some(StopAt::Commit), _, false) => "  paused at its commit: its merge waits for ris up",
        (Some(_), _, false) => "  paused",
        (None, true, _) => "  finishing: takes nothing new, then is paused",
        (None, false, _) => "",
    }
}

/// A seat as text, `place` being its worktree as shown: everything
/// about the seat on its first line; for a running seat its last
/// activity beneath it; for one that stopped, the last line of its run
/// and what starts it again; what its items wait on; its setup faults;
/// then the agent tool that runs it and
/// the model, its account's usage windows as the tool last reported
/// them, and what holds it on that tool.
fn seat_lines(s: &Seat, place: &str) -> String {
    let first = format!("{:<10} {:<8} {}", s.seat, role_word(s.role), place);
    let apart = match (s.ahead, s.behind) {
        (Some(a), Some(b)) if (a, b) != (0, 0) => Some(format!("  +{a} -{b}")),
        _ => None,
    };
    let uncommitted = s
        .uncommitted
        .filter(|n| *n > 0)
        .map(|n| format!("  {n} uncommitted"));
    let holds = match &s.claim {
        Some(c) => format!("  holds {}", in_hand_words(c, s.claim_state)),
        None => "  idle".into(),
    };
    let running = s.running.then(|| "  running".to_owned());
    let waits = s.waits.iter().map(|w| format!("\n{:<10} {}", "", w.said));
    let stopped = s
        .stopped
        .as_ref()
        .map(|st| format!("  {}", stop_said(st, s.role)));
    let stuck = stuck_said(s.activity.as_ref(), &s.work).map(|stuck| format!("  {stuck}"));
    let activity = s.activity.as_ref().map(|a| {
        format!(
            "\n{:<10} last {} ago: {}",
            "",
            ago(a.quiet_seconds),
            a.last.as_deref().unwrap_or("(nothing said yet)")
        )
    });
    let last = s
        .stopped
        .as_ref()
        .and_then(|st| st.last.as_ref())
        .map(|last| format!("\n{:<10} {}", "", last_said(last)));
    let next = match (&s.stopped, &s.next) {
        (Some(st), Some(next)) => Some(format!(
            "\n{:<10} next: {}",
            "",
            next_said(&s.seat, st, next)
        )),
        _ => None,
    };
    let work = s.work.iter().flat_map(|w| {
        let handed = format!("\n{:<10} {} handed over: {}", "", w.item, w.said);
        let check = w
            .check
            .as_ref()
            .map(|c| format!("\n{:<10} {}", "", check_said(c)));
        std::iter::once(handed).chain(check)
    });
    let faults = s
        .faults
        .iter()
        .map(|f| format!("\n{:<10} setup fault: {f}", ""));
    let checkpoints = s.checkpoints.iter().map(|c| {
        format!(
            "\n{:<10} checkpoint of {}: {}",
            "",
            c.item,
            crate::checkpoint::said(c)
        )
    });
    let no_checkpoints = s.checkpoints_refused.iter().map(|r| {
        format!(
            "\n{:<10} no checkpoint of {} was made: {}",
            "", r.item, r.why
        )
    });
    let runs = format!("\n{:<10} {}", "", runs_on(s));
    let usage = s
        .usage
        .as_ref()
        .map(|report| format!("\n{:<10} {}", "", crate::usage_windows::said(report)))
        .or_else(|| {
            s.usage_unread.as_ref().map(|words| {
                format!(
                    "\n{:<10} usage could not be read from its tool: {words}",
                    ""
                )
            })
        });
    let holds_back = crate::hold_back::thresholds_said(&s.hold_back, s.usage.as_ref())
        .map(|said| format!("\n{:<10} {said}", ""));
    let held = s
        .held_by
        .iter()
        .map(|held| format!("\n{:<10} on {}: {held}", "", s.runner));
    [first, checkout_said(s)]
        .into_iter()
        .chain(apart)
        .chain(uncommitted)
        .chain([holds])
        .chain(running)
        .chain([pause_said(s.stop_at, s.finishing, s.running).to_owned()])
        .chain(stopped)
        .chain(stuck)
        .chain(activity)
        .chain(last)
        .chain(next)
        .chain(waits)
        .chain(work)
        .chain(faults)
        .chain(checkpoints)
        .chain(no_checkpoints)
        .chain([runs])
        .chain(usage)
        .chain(holds_back)
        .chain(held)
        .collect()
}

/// The last line of a stopped seat's run, as its status says it: what
/// it said, in quotes and marked as its own words, or what it did.
fn last_said(last: &crate::runner::LastLine) -> String {
    if last.own_words {
        format!("last it said: \"{}\"", last.text)
    } else {
        format!("last before it stopped: {}", last.text)
    }
}

/// Where `seat` works, as its line in `ris status` gives it: its
/// worktree as `shown` gives it, or the command that makes one.
fn place(shown: Option<String>, seat: &str) -> String {
    shown.unwrap_or_else(|| format!("no worktree (ris worktree {seat})"))
}

pub fn render(p: &Project, l: &Loaded) -> Output {
    let seats = seats(p, l);
    let seat_text = seats.iter().map(|s| {
        let place = place(s.worktree.as_ref().map(|w| w.shown.clone()), &s.seat);
        format!("{}\n", seat_lines(s, &place))
    });
    let none = seats
        .is_empty()
        .then(|| "no seats\n  next: ris seat add <name> --role lead\n".to_owned());
    let faults = seats.iter().any(|s| !s.faults.is_empty()).then(|| {
        "a setup fault is something a seat's sandbox or permissions do not allow\n  \
         next: allow it in [runner] in .osiris/config.toml, then `ris up <seat>`\n"
            .to_owned()
    });
    let follow_ups = l.state.follow_ups().len();
    let waiting = follow_ups_line(
        follow_ups,
        seats.iter().any(|s| s.running && s.role.follows_up()),
    );
    let reviews = l
        .state
        .open_phase()
        .map_or(Vec::new(), |phase| crate::reviews::standing(l, phase.id));
    let spot_check = l
        .state
        .open_phase()
        .map(|phase| crate::spot::standing(l, phase.id));
    let spot = spot_check.as_ref().map(|spot| format!("{}\n", spot.line()));
    let reviewed = (!reviews.is_empty()).then(|| format!("{}\n", crate::reviews::line(&reviews)));
    let after_merge = after_merge(p, l);
    let after_merge_lines = crate::render::after_merge::lines(&after_merge)
        .into_iter()
        .map(|line| format!("{line}\n"));
    let supervisor = supervisor(p, l);
    let retire_requests = crate::render::retire::open(l);
    let text: String = seat_text
        .chain(none)
        .chain(faults)
        .chain([waiting, crate::render::retire::lines(&retire_requests)])
        .chain(spot)
        .chain(reviewed)
        .chain(after_merge_lines)
        .chain([
            format!("{}\n", supervisor_line(&supervisor)),
            "--\n+n -n: commits ahead of and behind the phase branch".to_owned(),
        ])
        .collect();
    Output::of(
        text,
        &crate::schema::Status {
            seats,
            follow_ups,
            retire_requests,
            spot_check,
            reviews,
            supervisor,
            after_merge,
        },
    )
}

/// The line `ris status` gives the follow-up queue: how many taken
/// decisions wait in it and who takes them up (`follower`: whether a
/// seat that follows decisions up is running). Nothing when none wait.
pub fn follow_ups_line(waiting: usize, follower: bool) -> String {
    if waiting == 0 {
        return String::new();
    }
    format!(
        "{}: {}\n",
        crate::render::follow_ups_waiting(waiting),
        crate::render::follow_up_taker(follower, "them")
    )
}

#[cfg(test)]
#[path = "tests/status.rs"]
mod tests;
