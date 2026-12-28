//! Seats and their runs: `ris seat add`, `start`, `stopped`, `pause`,
//! `resume` and `fault`, and whether a seat's run is alive.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ris::adapter::{Adapter, Inputs};
use ris::config::{AgentConfig, Change, ChecksConfig, ListChange, RunnerConfig};
use ris::project::{Appended, CliError, Project};
use ris::render::Output;
use ris::runner::RunEnd;
use ris::schema;
use ris_core::command::{Checkpointed, Command, ModelName, RunUsed};
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, CommitHash, ItemId};
use ris_core::primitives::{ConfigCommand, MessageKind};

use super::agent_only;
use super::git::git;

fn config_refused(error: impl std::fmt::Display) -> CliError {
    CliError::Other(format!("refused: {error}"))
}

fn read_config(p: &Project) -> Result<(PathBuf, String), CliError> {
    let path = p
        .root
        .join(ris::project::DIR)
        .join(ris::config::CONFIG_FILE);
    let text = std::fs::read_to_string(&path)?;
    Ok((path, text))
}

/// Write the configuration `after` to `path` where it differs from
/// `before`, what the file held, and record that the person's `command`
/// changed it, by the command's name alone, so the person's steps can be
/// counted. A command that changes nothing writes and records nothing.
/// The record is its command's one write to the log.
fn change_config(
    p: &Project,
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

/// `ris seat add`: write a new seat into `.osiris/config.toml`, giving
/// its runner (Claude Code's where `given` gives none), and its model,
/// reasoning level and whether it loads the person's setup where
/// `given` gives them. The person's.
pub(crate) fn add(
    p: &Project,
    actor: &Actor,
    name: &str,
    role: &str,
    given: &Change,
) -> Result<Output, CliError> {
    person_only(actor, "add")?;
    let role = ris::config::Role::parse(role).expect("clap admits only role names");
    let l = p.load()?;
    let retired = names_in_log(&l.state);
    let (path, text) = read_config(p)?;
    let binding = ris::config::Binding {
        role,
        runner: given.runner.unwrap_or(ris::adapter::default().name()),
        model: given.model.flatten(),
        reasoning: given.reasoning,
        person_setup: given.person_setup,
    };
    let out =
        ris::config::Config::with_seat(&text, name, &binding, &retired).map_err(config_refused)?;
    change_config(p, actor, &path, (&text, &out), ConfigCommand::SeatAdd)?;
    let next = if !role.writes() {
        format!("start it in the main checkout with RIS_AGENT={name}")
    } else {
        format!("`ris worktree {name}`, then start it there with RIS_AGENT={name}")
    };
    let b = bound(&out, name)?;
    let note = noted(b.reads_nothing.as_deref());
    let said = format!("seat {name} added, {}\n  next: {next}{note}", b.words());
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
    p: &Project,
    actor: &Actor,
    seat: &str,
    change: &Change,
) -> Result<Output, CliError> {
    person_only(actor, "set")?;
    if change.is_empty() {
        return Err(CliError::Other(format!(
            "nothing to set\n  next: `ris seat set {seat}` with --runner, --model, \
             --default-model, --reasoning, --person-setup, --add-read, --remove-read, \
             --add-write, --remove-write, --hold-back or --clear-hold-back"
        )));
    }
    let (path, text) = read_config(p)?;
    let out = ris::config::Config::with_binding(&text, seat, change).map_err(config_refused)?;
    change_config(p, actor, &path, (&text, &out), ConfigCommand::SeatSet)?;
    let b = bound(&out, seat)?;
    let alone: String = [("read", &b.allow_read), ("write", &b.allow_write)]
        .into_iter()
        .filter(|(_, list)| !list.is_empty())
        .map(|(name, list)| format!("\n{seat} alone may {name} with: {}", list.join(", ")))
        .collect();
    let report = ris::usage_windows::latest(&p.root, seat);
    let holds = noted(ris::hold_back::thresholds_said(&b.hold_back, report.as_ref()).as_deref());
    let note = noted(b.reads_nothing.as_deref());
    let said = format!(
        "seat {seat} is {}\n  next: {}{alone}{holds}{note}",
        b.words(),
        takes_effect(change, seat)
    );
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
            hold_back: b.hold_back,
        },
    ))
}

/// When what `change` sets of `seat` takes effect, as `ris seat set` says
/// it: a threshold from the seat's next claim, a running seat's too, since
/// each claim reads the thresholds from the configuration; the rest from
/// the seat's next run, since it reaches the agent only when a run starts.
fn takes_effect(change: &ris::config::Change, seat: &str) -> String {
    let claim = "its thresholds hold at once, from the seat's next claim, while it runs as well";
    let run = format!("it holds from the seat's next run, which `ris up {seat}` starts");
    match (change.changes_thresholds(), change.changes_run()) {
        (true, true) => format!("{claim}; the rest of the change: {run}"),
        (true, false) => claim.to_owned(),
        (false, _) => run,
    }
}

/// `ris seat allow`: change the project-wide allow lists in
/// `.osiris/config.toml` (`[runner.allow]` `read`, for every seat, and
/// `write`, for every writing seat), those keys alone. Says which seats
/// on a tool that reads by shell command still have nothing to read
/// with. The person's.
pub(crate) fn allow(
    p: &Project,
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
    let (path, text) = read_config(p)?;
    let out = ris::config::Config::with_allowed(&text, read, write).map_err(config_refused)?;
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
    let notes: String = config
        .agents
        .keys()
        .map(|seat| noted(reads_nothing(&config, seat).as_deref()))
        .collect();
    let said = format!(
        "every seat may read with: {}\nevery writing seat may write with: {}{notes}",
        shown(&read),
        shown(&write)
    );
    Ok(Output::of(said, &schema::Allowed { read, write }))
}

/// A `note` as a line of its own under what a command says, or nothing
/// where there is none.
pub(crate) fn noted(note: Option<&str>) -> String {
    note.map_or_else(String::new, |note| format!("\n{note}"))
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
    hold_back: std::collections::BTreeMap<String, ris::hold_back::Percent>,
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
            .unwrap_or_else(|| ris::adapter::default().name().to_owned()),
        model: cfg.model.clone(),
        reasoning: cfg.reasoning_level().to_owned(),
        person_setup: config.runner.loads_person_setup(cfg),
        allow_read: cfg.allow_read.clone(),
        allow_write: cfg.allow_write.clone(),
        hold_back: cfg.hold_back.clone(),
        reads_nothing: reads_nothing(&config, seat),
    })
}

/// `ris seat name-runners`: write the default runner
/// (`crate::adapter::default`) into every seat's binding in
/// `.osiris/config.toml` that gives no runner, which is how such a
/// binding is read, and change nothing else. The person's.
pub(crate) fn name_runners(p: &Project, actor: &Actor) -> Result<Output, CliError> {
    person_only(actor, "name-runners")?;
    let (path, text) = read_config(p)?;
    let (out, seats) = ris::config::Config::with_runners_named(&text).map_err(config_refused)?;
    let runner = ris::adapter::default().name();
    let said = if seats.is_empty() {
        "every seat's binding gives its runner; nothing changed".to_owned()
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
pub(crate) fn stopped(p: &Project, actor: &Actor, seat: &str) -> Result<Output, CliError> {
    p.run(&gone_stop(p, &p.load()?, actor, seat, None))?;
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
    p: &Project,
    actor: &Actor,
    seat: Option<&str>,
    pause: bool,
) -> Result<Output, CliError> {
    let seats: Vec<AgentName> = match seat {
        Some(name) if p.config.agents.contains_key(name) => vec![AgentName(name.to_owned())],
        Some(name) => return Err(CliError::UnknownAgent(name.to_owned())),
        None => p.config.agents.keys().cloned().map(AgentName).collect(),
    };
    let command = if pause {
        Command::Pause {
            seats: seats.clone(),
            at: ris_core::primitives::StopAt::Claim,
            actor: actor.clone(),
        }
    } else {
        Command::Resume {
            seats: seats.clone(),
            actor: actor.clone(),
        }
    };
    let (l, _) = p.run(&command)?;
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
    let finishes = if holding.is_empty() {
        String::new()
    } else {
        format!("\n  {}", holding.join("; "))
    };
    let text = format!("{verb}: {}{finishes}", names.join(", "));
    Ok(Output::of(
        text,
        &schema::SeatsSet {
            paused: pause.then(|| names.clone()),
            resumed: (!pause).then(|| names.clone()),
            finishing: holding,
        },
    ))
}

/// `ris seat fault`: a seat reports what its setup does not let it do,
/// and the item it holds that it was working, where it gives one.
pub(crate) fn fault(
    p: &Project,
    actor: &Actor,
    what: &str,
    about: Option<ItemId>,
) -> Result<Output, CliError> {
    let seat = agent_only(actor)?;
    let what = p.text("what", what)?;
    p.run(&Command::SetupFault {
        seat: seat.clone(),
        what,
        about,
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
    let deciders = state.decisions.values().flat_map(|d| {
        let taken_by = match &d.state {
            DecisionState::Taken { by, .. } => Some(by),
            _ => None,
        };
        std::iter::once(&d.by).chain(taken_by)
    });
    let actors = deciders
        .chain(state.messages.iter().map(|m| &m.from))
        .filter_map(|a| match a {
            Actor::Agent(n) => Some(&n.0),
            Actor::Person => None,
        });
    let of_items = state.items.values().flat_map(|i| {
        let claimant = match &i.state {
            ItemState::Claimed { agent } => Some(agent),
            _ => None,
        };
        i.author.iter().chain(&i.audited_by).chain(claimant)
    });
    let names: BTreeSet<&String> = actors
        .chain(state.messages.iter().map(|m| &m.to.0))
        .chain(of_items.map(|a| &a.0))
        .collect();
    names.into_iter().cloned().collect()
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
/// its start and stop around it; one run, and one line for it. The
/// supervisor (`ris::supervise`) runs it to start a seat; whether the
/// seat is started again afterwards is the supervisor's to decide.
///
/// How it begins is `begin`.
pub(crate) fn start(
    p: &Project,
    actor: &Actor,
    seat: &str,
    quiet: bool,
    begin: Begin,
) -> Result<Output, CliError> {
    let ran = match begin {
        Begin::AfterRun(status) => taken_over(p, actor, seat, status)?,
        Begin::Run { at_reset } => start_once(p, actor, seat, quiet, at_reset)?,
    };
    Ok(Output::of(
        ran.line(seat),
        &schema::SeatStopped {
            seat: seat.to_owned(),
            status: ran.status,
            log: ran.log,
        },
    ))
}

/// How a `ris seat start` begins.
pub(crate) enum Begin {
    /// With a run of its own. `at_reset` where the supervisor starts the
    /// seat because the time its previous stop recorded for its usage
    /// limit to reset has come, which the run's start records.
    Run { at_reset: bool },
    /// As a process an older ris handed over (`ris::newer`) once the run
    /// it was watching had ended, with the exit status it saw: that run
    /// takes the place of the start, its stop recorded here where the
    /// older ris could not record it. Where this process in turn meets an
    /// event of a kind it does not know after a run has begun, it hands
    /// itself over the same way.
    AfterRun(Option<i32>),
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

/// The run of `seat` that an older ris was watching when it handed the
/// seat's process over, having seen it end with `status`: its stop is
/// recorded here where the log still has it running and no process
/// holds it, as the older ris could not record it; a run that another
/// process now holds is left to that process.
fn taken_over(
    p: &Project,
    actor: &Actor,
    seat: &str,
    status: Option<i32>,
) -> Result<Ran, CliError> {
    let l = p.load()?;
    let name = AgentName(seat.to_owned());
    let at = l.state.running.get(&name).copied();
    if at.is_some() && !ris::status::run_alive(p, seat) {
        p.run(&gone_stop(p, &l, actor, seat, status))?;
    }
    let started = at
        .or_else(|| ris::supervise::latest_start(&l.log, &name))
        .unwrap_or_default();
    Ok(Ran {
        status,
        log: shown_run_file(p, seat, started),
    })
}

/// A run of a seat's process failed with `e` once its agent had run, to
/// the exit status `status`: where a newer ris wrote what this one could
/// not read, the process is handed over (`ris::newer`) to carry on from
/// that run, with the arguments it was started with; any other failure
/// is `e`, and so is one already made a hand-over. The process has
/// appended by then, its run's start at the least, and is handed over
/// all the same (D-236): the arguments it carries on with start no run
/// and record nothing it has recorded.
fn handed_on(e: CliError, seat: &str, quiet: bool, status: Option<i32>) -> CliError {
    if matches!(e, CliError::HandOver { .. }) {
        return e;
    }
    let Some(met) = e.newer_log() else {
        return e;
    };
    CliError::HandOver {
        unknown: met.unknown.clone(),
        seq: met.seq,
        args: carry_on_args(seat, quiet, status),
    }
}

/// The arguments of the `ris seat start` that carries on from a run of
/// `seat` that ended with `status`, started with `quiet`.
fn carry_on_args(seat: &str, quiet: bool, status: Option<i32>) -> Vec<String> {
    ["seat", "start", seat, "--after-run"]
        .into_iter()
        .map(str::to_owned)
        .chain(status.map(|s| format!("--status={s}")))
        .chain(quiet.then(|| "--quiet".to_owned()))
        .collect()
}

/// One run of a seat's agent through the runner, its start and stop
/// recorded around it; `at_reset` as [`Begin::Run`] says.
fn start_once(
    p: &Project,
    actor: &Actor,
    seat: &str,
    quiet: bool,
    at_reset: bool,
) -> Result<Ran, CliError> {
    let cfg = p
        .config
        .agents
        .get(seat)
        .cloned()
        .ok_or_else(|| CliError::UnknownAgent(seat.to_owned()))?;
    let adapter = ris::adapter::named(cfg.runner.as_deref()).ok_or_else(|| {
        CliError::Config(format!(
            "seat {seat} gives runner `{}`; the runner adapters are: {}",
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
    let dir = place
        .and_then(|s| s.worktree)
        .map(|w| w.path)
        .ok_or_else(|| {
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
    // The seat's environment is this process's, as is the person's run
    // of the checks after merges, which the supervisor starts too.
    let cargo_home =
        ris::runner::cargo_home(std::env::var_os("CARGO_HOME"), ris::home::dir().as_deref());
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
            cargo_home: cargo_home.as_deref(),
            git: git_dirs.as_ref(),
            rebase: rebase.as_ref(),
        },
    );

    // The run holds a lock for as long as this process lives, so the
    // supervisor can tell a run whose process is gone (killed, or the
    // machine restarted) from a live one: the operating system releases
    // the lock however the process ends. It is taken before the run's
    // start is recorded, so that no run is in the log without it. Once
    // started, the run ends itself with its agent when the log has the
    // seat brought down at once (`ris down --now`, `ris::process`).
    let lock_path = ris::status::run_lock_file(p, seat);
    ris::parent_dir::made(&lock_path)?;
    let Some(held) = ris::lock::own(&lock_path)? else {
        return Err(CliError::Other(format!(
            "{seat}'s run lock is held by another process"
        )));
    };
    let name = AgentName(seat.to_owned());
    let (l, _, started) = p.run_after(
        &Appended::none(),
        &Command::RunStart {
            seat: name.clone(),
            actor: actor.clone(),
            runner: p.text("runner", adapter.name())?,
            model: cfg
                .model
                .as_deref()
                .map(|m| p.text("model", m))
                .transpose()?,
            reasoning: Some(p.text("reasoning", cfg.reasoning_level())?),
            process: Some(ris::process::own()),
            at_reset,
            held_back_until: held_back_until(p, seat),
        },
    )?;
    let at = l.state.running[&name];
    ris::process::end_on_stop(&p.root, &name, ris::process::Ends::Run);
    ris::awake::hold_own(&p.config.runner);
    let program = adapter.program(&p.config.runner);
    if let Some(asker) = adapter.usage_asker() {
        ris::usage_ask::follow(&p.root, &name, at, asker, program.clone());
    }
    let log = ris::runner::run_file(&p.runs_dir(), seat, at);
    let shown_log = shown_run_file(p, seat, at);
    let keep_usage = |line: &str| {
        if let Some(windows) = adapter.usage_windows(line) {
            let report = ris::usage_windows::Report {
                read_at: ris::project::now_millis(),
                windows,
            };
            ris::usage_windows::keep(&p.root, seat, &report);
        }
    };
    let outputs = ris::runner::Outputs {
        log: &log,
        quiet,
        each_line: &keep_usage,
    };
    let result = ris::runner::run(&program, &args, &dir, seat, &p.root, &outputs);
    let status = result.as_ref().ok().copied().flatten();
    let output = run_output(&log);
    let usage = run_used(p, adapter, output.as_deref(), &held_at_start(&l, at));
    let end = run_end(adapter, output.as_deref());
    // Made before the stop is recorded, while the run's lock is still
    // held, so that nothing starts the seat in its worktree meanwhile.
    let started = checkpointed(p, actor, &started, &name, &dir, end.as_ref());
    let ran = RanIn {
        dir: &dir,
        output: output.as_deref(),
        reads: adapter,
    };
    let started = passed_on(p, actor, &started, &name, &ran, end.as_ref());
    p.run_after(
        &started,
        &stop(
            name,
            actor,
            status,
            usage,
            end.as_ref(),
            None,
            held_back_until(p, seat),
        ),
    )
    .map_err(|e| handed_on(e, seat, quiet, status))?;
    ris::lock::let_go(held)?;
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
/// checkout (`root`), the rules file in force, the seat's own directory,
/// cargo's home where it is known (`ris::runner::cargo_home`) and, in a
/// git repository, its git directories and a rebase left unfinished in
/// its directory.
struct Places<'a> {
    root: &'a Path,
    rules: &'a Path,
    dir: &'a Path,
    cargo_home: Option<&'a Path>,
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
    let write: Vec<String> = ris::runner::writable(places.root, cfg.role, places.git)
        .iter()
        .map(|w| w.display().to_string())
        .chain(runner.write.iter().cloned())
        .collect();
    let allowed = runner.allowed(cfg);
    let git_protected = places
        .git
        .map(|g| ris::runner::git_protected(g, places.dir));
    let cargo_protected = places.cargo_home.map(ris::runner::cargo_protected);
    let protected: Vec<_> = ris::runner::protected(places.root, places.rules, places.dir)
        .into_iter()
        .chain(git_protected.into_iter().flatten())
        .chain(cargo_protected.into_iter().flatten())
        .collect();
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

/// The line that says a seat's agent started and is running.
pub(crate) fn started_line(seat: &str) -> String {
    format!("{seat}: started; `ris logs {seat}` follows it")
}

/// How a seat's start went, as `ris up` watched it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Its agent was still running when the watch ended, or its start
    /// had not been recorded by then.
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

/// How `seat`'s start went, as `ris up` saw it in the log (`outcome`),
/// with `said` the first line of what its `ris seat start` printed for a
/// run that already stopped, or of the setup fault that a start that
/// failed recorded.
pub(crate) fn start_of(seat: &str, outcome: Outcome, said: &str) -> Start {
    let first = said.lines().next().unwrap_or("").trim();
    let line = match outcome {
        Outcome::Running => started_line(seat),
        Outcome::Stopped => format!("{seat}: started and already stopped: {first}"),
        Outcome::Failed => format!("{seat}: failed to start: {first}"),
    };
    Start {
        seat: seat.to_owned(),
        outcome,
        line,
    }
}

/// The stop of `seat`'s run, which the log `l` has as running and whose
/// process is gone, having ended with `status` where that was seen: with
/// what its run file says it used and how it ended, and when
/// ([`last_changed`]). The run is found and its file read once
/// ([`gone_run`]).
fn gone_stop(
    p: &Project,
    l: &ris::project::Loaded,
    actor: &Actor,
    seat: &str,
    status: Option<i32>,
) -> Command {
    let run = gone_run(p, l, seat);
    let read = run.as_ref().and_then(|run| Some((run, run.reads?)));
    stop(
        AgentName(seat.to_owned()),
        actor,
        status,
        read.and_then(|(run, reads)| {
            run_used(p, reads, run.output.as_deref(), &held_at_start(l, run.at))
        }),
        read.and_then(|(run, reads)| run_end(reads, run.output.as_deref()))
            .as_ref(),
        run.as_ref().and_then(|run| last_changed(&run.file)),
        held_back_until(p, seat),
    )
}

/// The command that records the stop of `seat`'s run, which ended with
/// `status`, used `usage` and ended as `end` says ([`run_end`]): the one
/// place that says what a stop records of how its run ended: the reset
/// of a usage limit ([`resets`]), that the tool could not reach its
/// service, and whether the run ended on its usage limit, which is not
/// known where `end` is none. `ended_at` and `held_back_until` are as `Command::RunStop`
/// takes them.
fn stop(
    seat: AgentName,
    actor: &Actor,
    status: Option<i32>,
    usage: Option<RunUsed>,
    end: Option<&RunEnd>,
    ended_at: Option<u64>,
    held_back_until: Option<u64>,
) -> Command {
    Command::RunStop {
        seat,
        actor: actor.clone(),
        status,
        usage,
        resets_at: resets(end),
        ended_at,
        held_back_until,
        unreachable: matches!(end, Some(RunEnd::Unreachable)),
        usage_limit: end.map(|end| matches!(end, RunEnd::UsageLimit { .. })),
    }
}

/// What a run's start or stop records of its seat holding back
/// (`held_back_until` on `Command::RunStart` and `Command::RunStop`):
/// when the windows that hold `seat` back reset, where it holds back as
/// the start or stop is recorded (`ris::hold_back::now`), so that the
/// supervisor starts it again then (`ris::supervise::limit_reset`) and
/// the log has when each hold began and ended.
fn held_back_until(p: &Project, seat: &str) -> Option<u64> {
    ris::hold_back::now(p, seat).map(|held| held.until)
}

/// Record the stop of `seat`'s run, which the log `l` has as running and
/// whose process is gone, so that it does not stay running for good,
/// with what its run file says it used.
pub(crate) fn record_gone_stop(
    p: &Project,
    actor: &Actor,
    l: &ris::project::Loaded,
    seat: &str,
) -> Result<(), CliError> {
    match p.run(&gone_stop(p, l, actor, seat, None)) {
        Ok(_) => Ok(()),
        // `l` was read before this: the run recorded its own stop since,
        // on its way out, and there is nothing left to record.
        Err(CliError::Refused(ris_core::Refusal::NotRunning(_))) => Ok(()),
        Err(e) => Err(e),
    }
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

/// What a run kept in the file `log`: `None` where the file cannot be
/// read. A run's file is read here, once for each stop recorded, and
/// what is worked out from it takes what was read.
fn run_output(log: &Path) -> Option<String> {
    std::fs::read_to_string(log).ok()
}

/// What a run's stop records of its use (`Command::RunStop`): what the
/// run used, as `reads` reads its `output` ([`run_output`]) with the
/// items its seat held as it started (`holding`), with each model's name
/// as text. `None` where the file could not be read or its output
/// reports no use. It never fails: the use is extra to the stop, which is recorded
/// whatever happens to it, so a model's name the text checks refuse
/// (the confidentiality scan, a length limit) is recorded as left out,
/// and its numbers are kept.
fn run_used(
    p: &Project,
    reads: &dyn Adapter,
    output: Option<&str>,
    holding: &BTreeSet<ItemId>,
) -> Option<RunUsed> {
    let used = reads.run_usage(output?, holding)?;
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

/// How a run ended, as `reads` reads its `output` ([`run_output`]):
/// `None` where the file could not be read.
fn run_end(reads: &dyn Adapter, output: Option<&str>) -> Option<RunEnd> {
    output.map(|text| reads.run_end(text))
}

/// When the usage limit that stopped a run resets, as a time
/// (`Command::RunStop`'s `resets_at`), the run having ended as `end`
/// says ([`run_end`]): `None` where its output could not be read, the
/// run did not stop on its limit, or the tool gave no time that is
/// one instant.
fn resets(end: Option<&RunEnd>) -> Option<u64> {
    match end {
        Some(RunEnd::UsageLimit { resets_at, .. }) => *resets_at,
        _ => None,
    }
}

/// What `seat` left unfinished in its worktree `dir` is kept, where its
/// run ended on a usage limit holding an item (`ris::checkpoint::due`,
/// by how the run ended, `end`): a checkpoint of each such item is made
/// (`ris::checkpoint::make`) and recorded, or why none was. What the
/// process has appended afterwards is given back, `appended` being what
/// it had before. It never fails: a checkpoint is extra to the run's
/// stop, which is recorded whatever happens to it, so one that cannot
/// be made or recorded leaves the log and the worktree as they were.
pub(crate) fn checkpointed(
    p: &Project,
    actor: &Actor,
    appended: &Appended,
    seat: &AgentName,
    dir: &Path,
    end: Option<&RunEnd>,
) -> Appended {
    let l = p.load_after(appended).ok();
    let due = end
        .zip(l.as_ref())
        .map(|(end, l)| ris::checkpoint::due(end, l, seat))
        .unwrap_or_default();
    let (_, appended) = ris::project::each_after(appended, due, |appended, item| {
        let holds = l
            .as_ref()
            .and_then(|l| ris::checkpoint::held(l, item, seat));
        let made = ris::checkpoint::make(dir, item, &seat.0, holds.as_deref(), &p.policy);
        let after = checkpoint_outcome(p, made)
            .and_then(|outcome| {
                let record = Command::Checkpoint {
                    item,
                    seat: seat.clone(),
                    actor: actor.clone(),
                    outcome,
                };
                p.run_after(appended, &record).ok()
            })
            .map_or_else(|| appended.clone(), |(_, _, after)| after);
        ((), after)
    });
    appended
}

/// Where a seat's run that has ended ran: its worktree, what it wrote
/// ([`run_output`]), and the adapter that reads that output.
struct RanIn<'a> {
    dir: &'a Path,
    output: Option<&'a str>,
    reads: &'a dyn Adapter,
}

/// The items `seat` held that its run's end passes on to another seat
/// (`ris::pass_on::due`, under `[runner] pass_on_after`, by how the run
/// ended, `end`): each is recorded passed on, with the files its
/// checkpoint changes and the last of the seat's own words (each left
/// out where it does not pass the text checks), which returns it to
/// ready; the seat's worktree is put back on the phase branch; and the
/// seat is told by a handoff, which it reads at its next start. Nothing
/// is passed on with no phase branch to put the worktree back on. What
/// the process has appended afterwards is given back, `appended` being
/// what it had before. It never fails: an item whose pass cannot be
/// recorded stays with the seat, its worktree as it was.
fn passed_on(
    p: &Project,
    actor: &Actor,
    appended: &Appended,
    seat: &AgentName,
    ran: &RanIn,
    end: Option<&RunEnd>,
) -> Appended {
    let Some((l, end)) = p.load_after(appended).ok().zip(end) else {
        return appended.clone();
    };
    let now = ris::project::now_millis();
    let due = ris::pass_on::due(p.config.runner.pass_on_after, end, now, &l, seat);
    let Some(phase) = ris::status::phase_branch(p, &l).filter(|_| !due.is_empty()) else {
        return appended.clone();
    };
    let words = ran
        .output
        .and_then(|text| ris::runner::last_said(ran.reads, text))
        .and_then(|words| p.text("words", &words).ok());
    let (_, appended) = ris::project::each_after(appended, due, |appended, item| {
        let files = ris::checkpoint::standing(&l, item)
            .and_then(|c| ris::pass_on::files(ran.dir, &phase, &c.commit.0).ok())
            .and_then(|files| p.text("files", &files.join("\n")).ok());
        let record = Command::PassOn {
            item,
            seat: seat.clone(),
            actor: actor.clone(),
            resets_at: resets(Some(end)),
            files,
            words: words.clone(),
        };
        let Ok((_, _, passed)) = p.run_after(appended, &record) else {
            return ((), appended.clone());
        };
        let put = ris::pass_on::put_back(ran.dir, &phase);
        let body = ris::pass_on::handoff(item, &ris::checkpoint::branch(item), &phase, &put);
        let told = p.text("body", &body).and_then(|body| {
            p.run_after(
                &passed,
                &Command::MessageSend {
                    from: Actor::Person,
                    to: seat.clone(),
                    kind: MessageKind::Handoff,
                    about: Some(item),
                    body,
                },
            )
        });
        ((), told.map_or(passed, |(_, _, told)| told))
    });
    appended
}

/// What the log records of a checkpoint that was `made` or not
/// (`Command::Checkpoint`'s outcome): for one not made, why, in the
/// words that pass the text checks, the first of what git or the scan
/// said and the reason alone (`NotMade::plain`). `None` where neither
/// passes, and nothing is recorded.
fn checkpoint_outcome(
    p: &Project,
    made: Result<ris::checkpoint::Made, ris::checkpoint::NotMade>,
) -> Option<Checkpointed> {
    match made {
        Ok(made) => Some(Checkpointed::Made {
            commit: CommitHash(made.commit),
            left_unmerged: made.left_unmerged,
            keeps: made.keeps.map(CommitHash),
        }),
        Err(not) => [not.why(), not.plain().to_owned()]
            .iter()
            .find_map(|why| p.text("why", why).ok())
            .map(|why| Checkpointed::Refused { why }),
    }
}

/// The run of a seat that the log says is running, for a stop recorded
/// after its process is gone: the event that started it (`at`), the
/// file its output is kept in, what that file holds ([`run_output`]),
/// and the adapter that reads it, the one the run's start recorded,
/// which is `None` where the seat has no configuration.
struct GoneRun {
    at: u64,
    file: PathBuf,
    output: Option<String>,
    reads: Option<&'static dyn Adapter>,
}

/// The run of `seat` that the log `l` says is running ([`GoneRun`]),
/// its file read once. `None` where it is not running.
fn gone_run(p: &Project, l: &ris::project::Loaded, seat: &str) -> Option<GoneRun> {
    let at = *l.state.running.get(&AgentName(seat.to_owned()))?;
    let file = ris::runner::run_file(&p.runs_dir(), seat, at);
    let reads = p
        .config
        .agents
        .get(seat)
        .map(|cfg| ris::adapter::reading(cfg, l.log_text(at, "runner")));
    Some(GoneRun {
        at,
        output: run_output(&file),
        file,
        reads,
    })
}

/// When a run whose process is gone ended (`Command::RunStop`'s
/// `ended_at`): the last modification of its run `file`, which is when
/// its output last changed. `None` where the file's time cannot be
/// read.
fn last_changed(file: &Path) -> Option<u64> {
    let modified = std::fs::metadata(file).ok()?.modified().ok()?;
    Some(ris::project::millis_of(modified))
}

#[cfg(test)]
#[path = "tests/seat.rs"]
mod tests;
