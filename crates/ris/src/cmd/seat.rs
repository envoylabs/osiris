//! Seats and their runs: `ris seat add`, `start`, `stopped`, `pause`,
//! `resume` and `fault`, and whether a seat's run is alive.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ris::adapter::{Adapter, Inputs};
use ris::config::{AgentConfig, Change, ChecksConfig, ListChange, RunnerConfig};
use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::{Command, ModelName, RunUsed};
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::ConfigCommand;

use super::agent_only;
use super::git::git;

/// Write the configuration `after` to `path` where it differs from
/// `before`, what the file held, and record that the person's `command`
/// changed it, by the command's name alone, so the person's steps can be
/// counted. A command that changes nothing writes and records nothing.
fn change_config(
    p: &mut Project,
    actor: &Actor,
    path: &Path,
    (before, after): (&str, &str),
    command: ConfigCommand,
) -> Result<(), CliError> {
    if before == after {
        return Ok(());
    }
    std::fs::write(path, after)?;
    p.run(&Command::ConfigChange {
        command,
        actor: actor.clone(),
    })?;
    Ok(())
}

/// What a seat's commands on the configuration are refused with: seats
/// and their bindings are the person's.
fn person_only(actor: &Actor, command: &str) -> Result<(), CliError> {
    if *actor == Actor::Person {
        return Ok(());
    }
    Err(CliError::Other(format!(
        "seats are the person's to add and bind; run ris seat {command} with RIS_AGENT=person"
    )))
}

/// `ris seat add`: write a new seat into `.osiris/config.toml`, naming
/// its runner (Claude Code's where `given` names none), and its model,
/// reasoning level and whether it loads the person's setup where
/// `given` names them. The person's.
pub(crate) fn add(
    p: &mut Project,
    actor: &Actor,
    name: &str,
    role: &str,
    given: &Change,
) -> Result<Output, CliError> {
    person_only(actor, "add")?;
    let role = ris::config::Role::parse(role).expect("clap admits only role names");
    let l = p.load()?;
    let retired = names_in_log(&l.state);
    let path = p.root.join(ris::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&path)?;
    let binding = ris::config::Binding {
        role,
        runner: given.runner.unwrap_or(ris::adapter::names()[0]),
        model: given.model.flatten(),
        reasoning: given.reasoning,
        person_setup: given.person_setup,
    };
    let out = ris::config::Config::with_seat(&text, name, &binding, &retired)
        .map_err(|e| CliError::Other(format!("refused: {e}")))?;
    change_config(p, actor, &path, (&text, &out), ConfigCommand::SeatAdd)?;
    let next = if !role.writes() {
        format!("start it in the main checkout with RIS_AGENT={name}")
    } else {
        format!("`ris worktree {name}`, then start it there with RIS_AGENT={name}")
    };
    let b = bound(&out, name)?;
    let mut said = format!("seat {name} added, {}\n  next: {next}", b.words());
    if let Some(note) = &b.reads_nothing {
        said.push_str(&format!("\n{note}"));
    }
    Ok(Output::of(
        said,
        &schema::SeatAdded {
            seat: name.to_owned(),
            role,
            runner: b.runner,
            model: b.model,
            reasoning: b.reasoning,
            person_setup: b.person_setup,
        },
    ))
}

/// `ris seat set`: change the runner, the model, the reasoning level,
/// whether it loads the person's setup, or its own read and write lists,
/// of a seat already in `.osiris/config.toml`, its lines alone. The
/// person's.
pub(crate) fn set(
    p: &mut Project,
    actor: &Actor,
    seat: &str,
    change: &Change,
) -> Result<Output, CliError> {
    person_only(actor, "set")?;
    if change.is_empty() {
        return Err(CliError::Other(format!(
            "nothing to set\n  next: `ris seat set {seat}` with --runner, --model, \
             --default-model, --reasoning, --person-setup, --add-read, --remove-read, \
             --add-write or --remove-write"
        )));
    }
    let path = p.root.join(ris::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&path)?;
    let out = ris::config::Config::with_binding(&text, seat, change)
        .map_err(|e| CliError::Other(format!("refused: {e}")))?;
    change_config(p, actor, &path, (&text, &out), ConfigCommand::SeatSet)?;
    let b = bound(&out, seat)?;
    let mut said = format!(
        "seat {seat} is {}\n  next: it holds from the seat's next run, which `ris up {seat}` starts",
        b.words()
    );
    for (name, list) in [("read", &b.allow_read), ("write", &b.allow_write)] {
        if !list.is_empty() {
            said.push_str(&format!(
                "\n{seat} alone may {name} with: {}",
                list.join(", ")
            ));
        }
    }
    if let Some(note) = &b.reads_nothing {
        said.push_str(&format!("\n{note}"));
    }
    Ok(Output::of(
        said,
        &schema::SeatBound {
            seat: seat.to_owned(),
            runner: b.runner,
            model: b.model,
            reasoning: b.reasoning,
            person_setup: b.person_setup,
            allow_read: b.allow_read,
            allow_write: b.allow_write,
        },
    ))
}

/// `ris seat allow`: change the project-wide allow lists in
/// `.osiris/config.toml` (`[runner.allow]` `read`, for every seat, and
/// `write`, for every writing seat), those keys alone. Says which seats
/// on a tool that reads by shell command still have nothing to read
/// with. The person's.
pub(crate) fn allow(
    p: &mut Project,
    actor: &Actor,
    read: &ListChange,
    write: &ListChange,
) -> Result<Output, CliError> {
    person_only(actor, "allow")?;
    if read.is_empty() && write.is_empty() {
        return Err(CliError::Other(
            "nothing to change\n  next: `ris seat allow` with --add-read, --remove-read, \
             --add-write or --remove-write"
                .into(),
        ));
    }
    let path = p.root.join(ris::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&path)?;
    let out = ris::config::Config::with_allowed(&text, read, write)
        .map_err(|e| CliError::Other(format!("refused: {e}")))?;
    change_config(p, actor, &path, (&text, &out), ConfigCommand::SeatAllow)?;
    let config = ris::config::Config::parse(&out).map_err(CliError::Config)?;
    let list = |key: &str| config.runner.allow.get(key).cloned().unwrap_or_default();
    let (read, write) = (
        list(ris::config::ALLOW_READ),
        list(ris::config::ALLOW_WRITE),
    );
    let shown = |l: &[String]| {
        if l.is_empty() {
            "nothing".to_owned()
        } else {
            l.join(", ")
        }
    };
    let mut said = format!(
        "every seat may read with: {}\nevery writing seat may write with: {}",
        shown(&read),
        shown(&write)
    );
    for seat in config.agents.keys() {
        if let Some(note) = reads_nothing(&config, seat) {
            said.push_str(&format!("\n{note}"));
        }
    }
    Ok(Output::of(said, &schema::Allowed { read, write }))
}

/// What is said of `seat` when it is on a tool that reads by shell
/// command and nothing it may read with is a command
/// (`ris::adapter::reads_nothing`); `None` otherwise.
fn reads_nothing(config: &ris::config::Config, seat: &str) -> Option<String> {
    let cfg = &config.agents[seat];
    let adapter = ris::adapter::named(cfg.runner.as_deref())?;
    ris::adapter::reads_nothing(adapter, &config.runner.read_entries(cfg))
        .then(|| ris::adapter::reads_nothing_said(seat, adapter.name()))
}

/// A seat's binding as the configuration `text` now holds it, with
/// what is unset read as a run reads it: the runner, the model, the
/// reasoning level and whether it loads the person's setup; its own
/// allow lists; and what is said of it when it has nothing to read
/// with.
struct Bound {
    runner: String,
    model: Option<String>,
    reasoning: String,
    person_setup: bool,
    allow_read: Vec<String>,
    allow_write: Vec<String>,
    reads_nothing: Option<String>,
}

impl Bound {
    /// The binding in a few words, as `ris seat add` and `ris seat set`
    /// say it.
    fn words(&self) -> String {
        ris::render::binding_words(
            &self.runner,
            self.person_setup,
            &self.reasoning,
            self.model.as_deref(),
        )
    }
}

/// `seat`'s binding in the configuration `text`.
fn bound(text: &str, seat: &str) -> Result<Bound, CliError> {
    let config = ris::config::Config::parse(text).map_err(CliError::Config)?;
    let cfg = &config.agents[seat];
    Ok(Bound {
        runner: cfg
            .runner
            .clone()
            .unwrap_or_else(|| ris::adapter::names()[0].to_owned()),
        model: cfg.model.clone(),
        reasoning: cfg.reasoning_level().to_owned(),
        person_setup: config.runner.loads_person_setup(cfg),
        allow_read: cfg.allow_read.clone(),
        allow_write: cfg.allow_write.clone(),
        reads_nothing: reads_nothing(&config, seat),
    })
}

/// `ris seat name-runners`: write `runner = "claude"` into every seat's
/// binding in `.osiris/config.toml` that names no runner, which is how
/// such a binding is read, and change nothing else. The person's.
pub(crate) fn name_runners(p: &mut Project, actor: &Actor) -> Result<Output, CliError> {
    person_only(actor, "name-runners")?;
    let path = p.root.join(ris::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&path)?;
    let (out, seats) = ris::config::Config::with_runners_named(&text)
        .map_err(|e| CliError::Other(format!("refused: {e}")))?;
    let runner = ris::adapter::names()[0];
    let said = if seats.is_empty() {
        "every seat's binding names its runner; nothing changed".to_owned()
    } else {
        change_config(
            p,
            actor,
            &path,
            (&text, &out),
            ConfigCommand::SeatNameRunners,
        )?;
        format!(
            "runner = \"{runner}\" written for {}; no other line changed",
            seats.join(", ")
        )
    };
    Ok(Output::of(
        said,
        &schema::RunnersNamed {
            seats,
            runner: runner.to_owned(),
        },
    ))
}

/// `ris seat stopped`: record that a seat's agent stopped when its
/// process is gone without ris seeing it end.
pub(crate) fn stopped(p: &mut Project, actor: &Actor, seat: &str) -> Result<Output, CliError> {
    let usage = gone_run_used(p, &p.load()?, seat);
    p.run(&Command::RunStop {
        seat: AgentName(seat.to_owned()),
        actor: actor.clone(),
        status: None,
        usage,
    })?;
    Ok(Output::of(
        format!("{seat} recorded as stopped"),
        &schema::SeatRef {
            seat: seat.to_owned(),
        },
    ))
}

/// `ris seat pause` and `ris seat resume`: one seat, or with none
/// named every seat in the configuration. `pause` says which of the
/// two it is.
pub(crate) fn set_paused(
    p: &mut Project,
    actor: &Actor,
    seat: Option<&str>,
    pause: bool,
) -> Result<Output, CliError> {
    let seats: Vec<AgentName> = match seat {
        Some(name) if p.config.agents.contains_key(name) => vec![AgentName(name.to_owned())],
        Some(name) => return Err(CliError::UnknownAgent(name.to_owned())),
        None => p.config.agents.keys().cloned().map(AgentName).collect(),
    };
    let (l, _) = p.run(&if pause {
        Command::Pause {
            seats: seats.clone(),
            actor: actor.clone(),
        }
    } else {
        Command::Resume {
            seats: seats.clone(),
            actor: actor.clone(),
        }
    })?;
    let names: Vec<String> = seats.iter().map(ToString::to_string).collect();
    let holding: Vec<String> = seats
        .iter()
        .filter(|_| pause)
        .flat_map(|s| {
            l.state
                .in_hand(s)
                .map(move |i| format!("{s} finishes {}", i.id))
        })
        .collect();
    let verb = if pause { "paused" } else { "resumed" };
    let mut text = format!("{verb}: {}", names.join(", "));
    if !holding.is_empty() {
        text.push_str(&format!("\n  {}", holding.join("; ")));
    }
    Ok(Output::of(
        text,
        &schema::SeatsSet {
            paused: pause.then(|| names.clone()),
            resumed: (!pause).then(|| names.clone()),
            finishing: holding,
        },
    ))
}

/// `ris seat fault`: a seat reports what its setup does not let it do.
pub(crate) fn fault(p: &mut Project, actor: &Actor, what: &str) -> Result<Output, CliError> {
    let seat = agent_only(actor)?;
    let what = p.text("what", what)?;
    p.run(&Command::SetupFault {
        seat: seat.clone(),
        what,
    })?;
    Ok(Output::of(
        format!(
            "{seat}: setup fault recorded; `ris status` shows it to the person\n  \
             next: take another item that does not need it, or stop if none can be done"
        ),
        &schema::SeatRef { seat: seat.0 },
    ))
}

/// Every agent name the log has seen: claimants, authors, auditors,
/// deciders and message parties. A name in the log is never reused.
pub(crate) fn names_in_log(state: &ris_core::state::State) -> Vec<String> {
    use ris_core::primitives::{DecisionState, ItemState};
    let mut actors: Vec<&Actor> = Vec::new();
    for d in state.decisions.values() {
        actors.push(&d.by);
        if let DecisionState::Taken { by, .. } = &d.state {
            actors.push(by);
        }
    }
    actors.extend(state.messages.iter().map(|m| &m.from));
    let mut names: std::collections::BTreeSet<String> = actors
        .into_iter()
        .filter_map(|a| match a {
            Actor::Agent(n) => Some(n.0.clone()),
            Actor::Person => None,
        })
        .collect();
    names.extend(state.messages.iter().map(|m| m.to.0.clone()));
    for i in state.items.values() {
        names.extend(i.author.iter().map(|a| a.0.clone()));
        names.extend(i.audited_by.iter().map(|a| a.0.clone()));
        if let ItemState::Claimed { agent } = &i.state {
            names.insert(agent.0.clone());
        }
    }
    names.into_iter().collect()
}

/// Refused, before anything runs, when a seat that loads the person's
/// own setup for its tool would load something there (`undone`) that
/// undoes the limits osiris gives it (D-191), with the two ways out.
fn refuse_setup_undoing_limits(
    seat: &str,
    runner: &str,
    undone: &[String],
) -> Result<(), CliError> {
    if undone.is_empty() {
        return Ok(());
    }
    Err(CliError::Config(format!(
        "seat {seat} loads the person's own setup for {runner}, which would undo the limits \
         that hold it: {}\n  \
         next: `ris seat set {seat} --person-setup false`, or take {} out of that setup",
        undone.join("; "),
        if undone.len() == 1 { "it" } else { "them" }
    )))
}

/// `ris seat start`: run a seat's agent through the runner and record
/// its start and stop around it; one run, and one line for it. With
/// `wait` (`--wait`, which `ris up` passes where `[runner]
/// wait_for_work` is on), a run that ends holding nothing is followed by
/// a wait while the phase is open, and the seat is run again once there
/// is something for its role (`ris::wait`); one line for each run, and
/// one for how the wait ended.
///
/// With `after_run`, the process is one an older ris handed over
/// (`ris::newer`) once the run it was watching had ended, with the exit
/// status it saw: that run takes the place of the first start, its stop
/// recorded here where the older ris could not record it. Where this
/// process in turn meets an event of a kind it does not know after a run
/// has begun, it hands itself over the same way.
pub(crate) fn start(
    p: &mut Project,
    actor: &Actor,
    seat: &str,
    quiet: bool,
    wait: bool,
    after_run: Option<Option<i32>>,
) -> Result<Output, CliError> {
    let role = p
        .config
        .agents
        .get(seat)
        .map(|c| c.role)
        .ok_or_else(|| CliError::UnknownAgent(seat.to_owned()))?;
    let mut said = Vec::new();
    let mut last: Option<Ran> = None;
    let mut taken = after_run;
    loop {
        let begun = match taken.take() {
            Some(status) => taken_over(p, actor, seat, status),
            None => start_once(p, actor, seat, quiet, wait),
        };
        let ran = match begun {
            Ok(ran) => ran,
            // Started again from a wait, and another run of the seat (the
            // person's `ris up`) was recorded first: it is running.
            Err(CliError::Refused(ris_core::Refusal::AlreadyRunning { .. })) if last.is_some() => {
                said.push(format!(
                    "{seat}: another run of it started; not started again"
                ));
                let last = last.expect("a start from a wait follows a run");
                return Ok(stopped_output(seat, last, said));
            }
            // A start from a wait that could not read the log carries on
            // from the run before it, as the wait itself does.
            Err(e) => {
                return Err(match &last {
                    Some(before) => handed_on(e, seat, quiet, wait, before.status),
                    None => e,
                });
            }
        };
        said.push(ran.line(seat));
        let waited = if wait {
            wait_for_work(p, seat, role).map_err(|e| handed_on(e, seat, quiet, wait, ran.status))?
        } else {
            Waited::Not
        };
        match waited {
            Waited::Not => return Ok(stopped_output(seat, ran, said)),
            Waited::Again => said.push(format!("{seat}: there is more for it; started again")),
            Waited::Ended(why) => {
                said.push(format!("{seat}: stopped waiting: {why}"));
                return Ok(stopped_output(seat, ran, said));
            }
        }
        last = Some(ran);
    }
}

/// One run of a seat's agent: its status (`None` when ended by a
/// signal) and its output file as shown.
struct Ran {
    status: Option<i32>,
    log: String,
}

impl Ran {
    /// The line that says the run stopped.
    fn line(&self, seat: &str) -> String {
        format!(
            "{seat} stopped ({}); its output is in {}",
            self.status
                .map_or("ended by a signal".to_owned(), |c| format!("exit {c}")),
            self.log
        )
    }
}

/// What `ris seat start` says at its end: the lines `said`, and in JSON
/// its last run, `ran`.
fn stopped_output(seat: &str, ran: Ran, said: Vec<String>) -> Output {
    Output::of(
        said.join("\n"),
        &schema::SeatStopped {
            seat: seat.to_owned(),
            status: ran.status,
            log: ran.log,
        },
    )
}

/// How a wait for more work ended.
enum Waited {
    /// The run that ended is not one a seat waits after.
    Not,
    /// There is more for the seat: start it again.
    Again,
    /// The wait ended without a start, for the reason given.
    Ended(&'static str),
}

/// After a run of `seat`, in `role`, has ended and its stop is recorded:
/// when the run is one a seat waits after (`ris::wait::waits_after`),
/// hold the seat's wait lock, so `ris status` says it is waiting, and
/// look again each time the log moves (`ris::log_wait`) until
/// `ris::wait::next` says to start it again or to stop. Every reason to
/// start or stop is an event, so nothing is looked at between moves.
/// A log this build cannot read because a newer one wrote it is the
/// error, for the process to hand itself over; any other ends the wait.
fn wait_for_work(p: &Project, seat: &str, role: ris::config::Role) -> Result<Waited, CliError> {
    let name = AgentName(seat.to_owned());
    let Some((stop, since)) = waits_from(p, &name, role)? else {
        return Ok(Waited::Not);
    };
    let Some(_held) = hold_wait_lock(p, seat)? else {
        return Ok(Waited::Ended("another process is waiting for it"));
    };
    // From the stop, so what the log gained since is looked at at once.
    let mut seen = stop;
    loop {
        seen = match ris::log_wait::until_past(p, seen) {
            Ok(head) => head,
            Err(e) => return unread(e),
        };
        let l = match p.load() {
            Ok(l) => l,
            Err(e) => return unread(e),
        };
        match ris::wait::next(&l, &name, role, &since) {
            ris::wait::Next::Start => return Ok(Waited::Again),
            ris::wait::Next::Wait => {}
            ris::wait::Next::End(why) => return Ok(Waited::Ended(why)),
        }
    }
}

/// How a wait ends on failing to read the log with `e`: on the error
/// where a newer ris wrote what it could not read, so the process hands
/// itself over; otherwise as a wait that ends.
fn unread(e: CliError) -> Result<Waited, CliError> {
    match e.newer_log() {
        Some(_) => Err(e),
        None => Ok(Waited::Ended("the log could not be read")),
    }
}

/// Where `seat`'s wait, in `role`, starts, when the run that just ended
/// is one a seat waits after: the number of the run's stop in the log,
/// from which to follow it, and the phase and queue to compare each look
/// with (`ris::wait::Since`), as they stood at that stop, so that work
/// that came while the stop was recorded, or before a newer ris took the
/// process over, still starts it. `None` when the run is not one a seat
/// waits after.
fn waits_from(
    p: &Project,
    seat: &AgentName,
    role: ris::config::Role,
) -> Result<Option<(u64, ris::wait::Since)>, CliError> {
    let l = at_stop(p, p.load()?, seat)?;
    let reason = ris::status::summary_seats(p, &l, &|_| true)
        .into_iter()
        .find(|s| s.seat == seat.0)
        .and_then(|s| s.stopped)
        .map(|st| st.reason);
    let open = l.state.open_phase().is_some();
    Ok(reason
        .is_some_and(|r| ris::wait::waits_after(r, open))
        .then(|| ris::wait::since(&l, seat, role))
        .flatten()
        .map(|since| (l.state.len, since)))
}

/// The log `now` as it stood at `seat`'s latest stop, that stop its
/// last event; `now` itself where the seat has none recorded.
fn at_stop(
    p: &Project,
    now: ris::project::Loaded,
    seat: &AgentName,
) -> Result<ris::project::Loaded, CliError> {
    match latest_stop(&now.log, seat) {
        Some(stop) => Ok(now.as_at(stop, p.config.spot_check.scope)?),
        None => Ok(now),
    }
}

/// The number of `seat`'s latest `RunStopped` in `log`.
fn latest_stop(log: &[ris_core::event::Event], seat: &AgentName) -> Option<u64> {
    log.iter()
        .rev()
        .find(|e| matches!(&e.structure, Structure::RunStopped { seat: s, .. } if s == seat))
        .map(|e| e.seq)
}

/// The run of `seat` that an older ris was watching when it handed the
/// seat's process over, having seen it end with `status`: its stop is
/// recorded here where the log still has it running and no process
/// holds it, as the older ris could not record it; a run that another
/// process now holds is left to that process.
fn taken_over(
    p: &mut Project,
    actor: &Actor,
    seat: &str,
    status: Option<i32>,
) -> Result<Ran, CliError> {
    let l = p.load()?;
    let name = AgentName(seat.to_owned());
    let at = l.state.running.get(&name).copied();
    if at.is_some() && !ris::status::run_alive(p, seat) {
        let usage = gone_run_used(p, &l, seat);
        p.run(&Command::RunStop {
            seat: name.clone(),
            actor: actor.clone(),
            status,
            usage,
        })?;
    }
    let started = at
        .or_else(|| latest_start(&l.log, &name))
        .unwrap_or_default();
    Ok(Ran {
        status,
        log: shown_run_file(p, seat, started),
    })
}

/// The number of `seat`'s latest `RunStarted` in `log`.
fn latest_start(log: &[ris_core::event::Event], seat: &AgentName) -> Option<u64> {
    log.iter()
        .rev()
        .find(|e| matches!(&e.structure, Structure::RunStarted { seat: s, .. } if s == seat))
        .map(|e| e.seq)
}

/// A run of a seat's process failed with `e` once its agent had run, to
/// the exit status `status`: where a newer ris wrote what this one could
/// not read, the process is handed over (`ris::newer`) to carry on from
/// that run, with the arguments it was started with; any other failure
/// is `e`, and so is one already made a hand-over. The process has
/// appended by then, its run's start at the least, and is handed over
/// all the same (D-236): the arguments it carries on with start no run
/// and record nothing it has recorded.
fn handed_on(e: CliError, seat: &str, quiet: bool, wait: bool, status: Option<i32>) -> CliError {
    if matches!(e, CliError::HandOver { .. }) {
        return e;
    }
    let Some(met) = e.newer_log() else {
        return e;
    };
    CliError::HandOver {
        kind: met.kind.to_owned(),
        seq: met.seq,
        args: carry_on_args(seat, quiet, wait, status),
    }
}

/// The arguments of the `ris seat start` that carries on from a run of
/// `seat` that ended with `status`, started with `quiet` and `wait`.
fn carry_on_args(seat: &str, quiet: bool, wait: bool, status: Option<i32>) -> Vec<String> {
    let mut args: Vec<String> = ["seat", "start", seat, "--after-run"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    args.extend(status.map(|s| format!("--status={s}")));
    args.extend(quiet.then(|| "--quiet".to_owned()));
    args.extend(wait.then(|| "--wait".to_owned()));
    args
}

/// Take `seat`'s wait lock and write this process's id into it, so
/// `ris status` says the seat is waiting for as long as the file
/// returned is held; `None` when another process holds it.
fn hold_wait_lock(p: &Project, seat: &str) -> Result<Option<std::fs::File>, CliError> {
    Ok(ris::lock::own(&ris::status::wait_lock_file(p, seat))?)
}

/// One run of a seat's agent through the runner, its start and stop
/// recorded around it.
fn start_once(
    p: &mut Project,
    actor: &Actor,
    seat: &str,
    quiet: bool,
    wait: bool,
) -> Result<Ran, CliError> {
    let cfg = p
        .config
        .agents
        .get(seat)
        .cloned()
        .ok_or_else(|| CliError::UnknownAgent(seat.to_owned()))?;
    let adapter = ris::adapter::named(cfg.runner.as_deref()).ok_or_else(|| {
        CliError::Config(format!(
            "seat {seat} names runner `{}`; the runner adapters are: {}",
            cfg.runner.as_deref().unwrap_or_default(),
            ris::adapter::names().join(", ")
        ))
    })?;
    if p.config.runner.loads_person_setup(&cfg) {
        refuse_setup_undoing_limits(seat, adapter.name(), &adapter.setup_undoes_limits())?;
    }
    let l = p.load()?;
    let place = ris::status::seats(p, &l)
        .into_iter()
        .find(|s| s.seat == seat);
    let rebase = place.as_ref().and_then(|s| s.rebase.clone());
    let dir = place.and_then(|s| s.worktree).ok_or_else(|| {
        CliError::Other(format!(
            "{seat} has nowhere to work yet\n  next: `ris worktree {seat}`"
        ))
    })?;
    let abs = |dir: &std::path::Path, what: &str| {
        git(dir, &["rev-parse", "--path-format=absolute", what])
            .ok()
            .map(PathBuf::from)
    };
    let git_dirs = abs(&dir, "--git-common-dir").map(|common| {
        // The seat's own entry under worktrees/, when its directory is
        // a linked worktree rather than the main checkout.
        let own = abs(&dir, "--git-dir").filter(|g| *g != common);
        ris::runner::GitDirs { common, own }
    });
    let args = agent_args(
        adapter,
        seat,
        &cfg,
        &p.config.runner,
        &p.checks,
        &Places {
            root: &p.root,
            rules: &p.rules_path(),
            dir: &dir,
            git: git_dirs.as_ref(),
            rebase: rebase.as_ref(),
        },
    );

    let name = AgentName(seat.to_owned());
    let (l, _) = p.run(&Command::RunStart {
        seat: name.clone(),
        actor: actor.clone(),
        runner: p.text("runner", adapter.name())?,
        model: cfg
            .model
            .as_deref()
            .map(|m| p.text("model", m))
            .transpose()?,
        reasoning: Some(p.text("reasoning", cfg.reasoning_level())?),
    })?;
    let at = l.state.running[&name];
    let log = ris::runner::run_file(&p.runs_dir(), seat, at);
    let shown_log = shown_run_file(p, seat, at);
    let program = adapter.program(&p.config.runner);
    // The run holds a lock for as long as this process lives, so `ris
    // up` can tell a run whose process is gone (killed, or the machine
    // restarted) from a live one: the operating system releases the
    // lock however the process ends. The file names the process.
    let lock_path = ris::status::run_lock_file(p, seat);
    if let Some(runs) = lock_path.parent() {
        std::fs::create_dir_all(runs)?;
    }
    let Some(held) = ris::lock::own(&lock_path)? else {
        return Err(CliError::Other(format!(
            "{seat}'s run lock is held by another process"
        )));
    };
    let result = ris::runner::run(&program, &args, &dir, seat, &p.root, &log, quiet);
    let status = result.as_ref().ok().copied().flatten();
    let usage = run_used(p, adapter, &log, &held_at_start(&l, at));
    p.run(&Command::RunStop {
        seat: name,
        actor: actor.clone(),
        status,
        usage,
    })
    .map_err(|e| handed_on(e, seat, quiet, wait, status))?;
    drop(held);
    let status = result.map_err(|e| {
        // `[runner] program` is read only by an adapter that takes its
        // program from it.
        let or_set = if program == p.config.runner.program {
            ", or set [runner] program in .osiris/config.toml"
        } else {
            ""
        };
        CliError::Other(format!(
            "could not run `{program}` for {seat}: {e}\n  next: install it{or_set}"
        ))
    })?;
    Ok(Ran {
        status,
        log: shown_log,
    })
}

/// Where a seat's agent runs and what stands around it: the main
/// checkout (`root`), the rules file in force, the seat's own directory
/// and, in a git repository, its git directories and a rebase left
/// unfinished in its directory.
struct Places<'a> {
    root: &'a Path,
    rules: &'a Path,
    dir: &'a Path,
    git: Option<&'a ris::runner::GitDirs>,
    rebase: Option<&'a ris::status::Rebase>,
}

/// The arguments a seat's agent tool is started with, worked out from
/// the configuration and the `places` alone and put into the tool's
/// terms by its `adapter`: its prompt, the commands its role and the
/// project's checks allow it (with the project's own additions for the
/// role), the edits it is denied, its sandbox (where it may write, with
/// the project's additions, what it may never write, and the hosts it
/// may reach), and its model.
fn agent_args(
    adapter: &dyn Adapter,
    seat: &str,
    cfg: &AgentConfig,
    runner: &RunnerConfig,
    checks: &ChecksConfig,
    places: &Places,
) -> Vec<String> {
    let mut write: Vec<String> = ris::runner::writable(places.root, cfg.role, places.git)
        .iter()
        .map(|w| w.display().to_string())
        .collect();
    write.extend(runner.write.iter().cloned());
    let allowed = runner.allowed(cfg);
    let mut protected = ris::runner::protected(places.root, places.rules, places.dir);
    if let Some(g) = places.git {
        protected.extend(ris::runner::git_protected(g, places.dir));
    }
    let prompt = match places.rebase {
        Some(r) => format!(
            "{} {}",
            ris::runner::prompt(seat, cfg.role),
            ris::runner::rebase_unfinished(&r.branch, &r.onto)
        ),
        None => ris::runner::prompt(seat, cfg.role),
    };
    adapter.args(&Inputs {
        prompt: &prompt,
        role: cfg.role,
        checks,
        allow: &allowed,
        write: &write,
        protected: &protected,
        network: &runner.network,
        model: cfg.model.as_deref(),
        reasoning: cfg.reasoning_level(),
        person_setup: runner.loads_person_setup(cfg),
    })
}

/// How long `ris up` watches the seats it started before saying they
/// started: a start that fails (no agent tool, nowhere to work) fails
/// well within it.
const START_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

/// The line that says a seat's agent started and is running.
pub(crate) fn started_line(seat: &str) -> String {
    format!("{seat}: started; `ris logs {seat}` follows it")
}

/// How a seat's start went, as `ris up` watched it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Its agent was still running when the watch ended.
    Running,
    /// It started and had already stopped.
    Stopped,
    /// It failed to start.
    Failed,
}

/// A seat's start: the seat, how it went, and the line that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Start {
    pub(crate) seat: String,
    pub(crate) outcome: Outcome,
    pub(crate) line: String,
}

/// Watch the `ris seat start` processes just spawned for `START_GRACE`,
/// or until all have exited, and say for each whether it started,
/// failed (with the first line of what it printed), or already ended.
pub(crate) fn settle_starts(
    mut starting: Vec<(String, std::process::Child, PathBuf)>,
) -> Vec<Start> {
    let deadline = std::time::Instant::now() + START_GRACE;
    let mut exited: Vec<Option<std::process::ExitStatus>> = vec![None; starting.len()];
    while std::time::Instant::now() < deadline && exited.iter().any(Option::is_none) {
        for (i, (_, child, _)) in starting.iter_mut().enumerate() {
            if exited[i].is_none() {
                exited[i] = child.try_wait().ok().flatten();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    starting
        .iter()
        .zip(exited)
        .map(|((seat, _, out_file), status)| {
            let printed = status
                .map(|_| std::fs::read_to_string(out_file).unwrap_or_default())
                .unwrap_or_default();
            start_of(seat, status.map(|s| s.success()), &printed)
        })
        .collect()
}

/// How `seat`'s start went, from whether its `ris seat start` had
/// exited when the watch ended (`None` while it runs) and with success,
/// and what it `printed`, of which the first line is said.
pub(crate) fn start_of(seat: &str, exited_ok: Option<bool>, printed: &str) -> Start {
    let first = printed.lines().next().unwrap_or("").trim();
    let (outcome, line) = match exited_ok {
        None => (Outcome::Running, started_line(seat)),
        Some(true) => (
            Outcome::Stopped,
            format!("{seat}: started and already stopped: {first}"),
        ),
        Some(false) => (Outcome::Failed, format!("{seat}: failed to start: {first}")),
    };
    Start {
        seat: seat.to_owned(),
        outcome,
        line,
    }
}

/// Clear each named seat's run whose process is gone: the log says it
/// is running, but no `ris seat start` holds it, so it would stay
/// running for good and never be started again. One line per seat.
pub(crate) fn clear_gone_runs(
    p: &mut Project,
    actor: &Actor,
    l: &ris::project::Loaded,
    named: &[String],
) -> Result<Vec<String>, CliError> {
    let mut lines = Vec::new();
    for seat in named {
        let name = AgentName(seat.clone());
        if !l.state.running.contains_key(&name) || ris::status::run_alive(p, seat) {
            continue;
        }
        let usage = gone_run_used(p, l, seat);
        match p.run(&Command::RunStop {
            seat: name,
            actor: actor.clone(),
            status: None,
            usage,
        }) {
            Ok(_) => lines.push(format!(
                "{seat}: its last run ended without being recorded (its process is gone); cleared"
            )),
            // `l` was read before this: the run recorded its own stop
            // since, on its way out, and there is nothing left to clear.
            Err(CliError::Refused(ris_core::Refusal::NotRunning(_))) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(lines)
}

/// The output file of `seat`'s run started at event `at`, as shown: from
/// the project's root.
fn shown_run_file(p: &Project, seat: &str, at: u64) -> String {
    let log = ris::runner::run_file(&p.runs_dir(), seat, at);
    log.strip_prefix(&p.root)
        .unwrap_or(&log)
        .display()
        .to_string()
}

/// The items the run whose `RunStarted` is the event at `at` began
/// holding, as that event records them: none where it records none, as
/// one written before the field existed does not.
fn held_at_start(l: &ris::project::Loaded, at: u64) -> BTreeSet<ItemId> {
    match l.event(at).map(|e| &e.structure) {
        Some(Structure::RunStarted { holding, .. }) => holding.iter().copied().collect(),
        _ => BTreeSet::new(),
    }
}

/// What a run's stop records of its use (`Command::RunStop`): what the
/// run kept in `log` used, as `reads` reads its output with the items
/// its seat held as it started (`holding`), with each model's name as
/// text. `None` where the file cannot be read or its output reports no
/// use. It never fails: the use is extra to the stop, which is recorded
/// whatever happens to it, so a model's name the text checks refuse
/// (the confidentiality scan, a length limit) is recorded as left out,
/// and its numbers are kept.
fn run_used(
    p: &Project,
    reads: &dyn Adapter,
    log: &Path,
    holding: &BTreeSet<ItemId>,
) -> Option<RunUsed> {
    let used = std::fs::read_to_string(log)
        .ok()
        .and_then(|text| reads.run_usage(&text, holding))?;
    let models = used.models().map(|(name, tokens)| {
        let name = match name {
            Some(name) => p
                .text("model", name)
                .map_or(ModelName::LeftOut, ModelName::Named),
            None => ModelName::NotGiven,
        };
        (name, tokens.clone())
    });
    Some(RunUsed::new(used.usage().clone(), models))
}

/// What the run of `seat` that the log `l` says is running used, for a
/// stop recorded after its process is gone: read from its run file by
/// the adapter its start recorded. `None` where it is not running.
fn gone_run_used(p: &Project, l: &ris::project::Loaded, seat: &str) -> Option<RunUsed> {
    let at = l.state.running.get(&AgentName(seat.to_owned()))?;
    let cfg = p.config.agents.get(seat)?;
    let reads = ris::adapter::reading(cfg, l.log_text(*at, "runner"));
    run_used(
        p,
        reads,
        &ris::runner::run_file(&p.runs_dir(), seat, *at),
        &held_at_start(l, *at),
    )
}

#[cfg(test)]
#[path = "tests/seat.rs"]
mod tests;
