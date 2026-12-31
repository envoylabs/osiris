//! A project: the directory with `.osiris/` in it, and everything the
//! shell needs to run a command against it.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use itertools::Itertools;
use ris_core::command::{Command, apply, seal};
use ris_core::event::{Event, Salt, Structure};
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::Phase;
use ris_core::refusal::{Refusal, refused};
use ris_core::state::State;
use ris_core::store::{Store, StoreError};
use ris_core::text::{Policy, Text};
use ris_core::unknown::Unknown;
use ris_store_sqlite::SqliteStore;

use crate::config::{CHECKS_FILE, CONFIG_FILE, ChecksConfig, Config};
use crate::evidence::EvidenceStore;
use crate::starter_check::{self, Starter};

/// The directory name.
pub const DIR: &str = ".osiris";

/// The rules file `ris init` writes at the project root.
pub const RULES_FILE: &str = "OSIRIS.md";

/// The value of `RIS_AGENT` that means the person. Reserved: no seat
/// may take it.
pub const PERSON: &str = "person";

/// The variable that marks a seat's run: the runner sets it to the
/// seat's name beside `RIS_AGENT`, and while the project is the one the
/// run was started in (`RIS_ROOT`) `ris` takes the seat from it,
/// whatever `RIS_AGENT` says. An agent tool may run each command in a
/// shell that replays the person's shell startup, which sets
/// `RIS_AGENT=person` as the refusal for an unset one advises; no shell
/// startup sets this, so a seat's commands stay the seat's.
pub const SEAT_MARK: &str = "RIS_SEAT";

/// The variable that says who runs a command: a seat's name, or
/// [`PERSON`].
pub const AGENT_VAR: &str = "RIS_AGENT";

/// The variable that gives the project a seat's run was started in.
pub const ROOT_VAR: &str = "RIS_ROOT";

/// The store's file, in `.osiris/`.
pub const STORE_FILE: &str = "store.sqlite";

/// The agents' rules, generic to any project.
pub const RULES: &str = include_str!("rules.md");

/// The agent tool's local, uncommitted rules file, which imports the
/// rules in a local setup.
pub const LOCAL_IMPORT_FILE: &str = "CLAUDE.local.md";

/// Add `lines` to git's local exclude file (shared by every worktree,
/// never committed) unless already there.
pub fn exclude_locally(root: &Path, lines: &[&str]) -> Result<(), CliError> {
    let path = git_path(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/exclude",
        ],
    )
    .ok_or_else(|| CliError::Other("cannot find git's info/exclude".into()))?;
    crate::parent_dir::made(&path)?;
    let existing = fs::read_to_string(&path).unwrap_or_default();
    fs::write(&path, with_lines(&existing, lines))?;
    Ok(())
}

/// `text` with each of `lines` it does not hold yet added at its end,
/// once, each on a line of its own.
fn with_lines(text: &str, lines: &[&str]) -> String {
    let added: String = lines
        .iter()
        .filter(|line| !text.lines().any(|l| l.trim() == **line))
        .unique()
        .map(|line| format!("{line}\n"))
        .collect();
    let sep = if added.is_empty() || text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{text}{sep}{added}")
}

/// What a seat that is not an advisor is refused when it tags an item
/// for a phase, as [`CliError::RoleForbids`] words it.
pub const PLANS_PHASES: &str =
    "plan phases: tagging an item for a phase is the person's and the advisor's";

/// Why the shell could not do what was asked.
#[derive(Debug)]
pub enum CliError {
    /// The core refused the command. Exit status 2.
    Refused(Refusal),
    Store(StoreError),
    /// No `.osiris/` here or above.
    NotAProject(PathBuf),
    /// `ris init` where one already exists.
    AlreadyAProject(PathBuf),
    Config(String),
    /// `RIS_AGENT` names a seat `config.toml` does not.
    UnknownAgent(String),
    /// A run's mark ([`SEAT_MARK`]) names a seat `config.toml` does not:
    /// refused, never read as `RIS_AGENT` in its place.
    UnknownSeatMark(String),
    /// `RIS_AGENT` is unset: nobody said who is acting. Never taken to
    /// mean the person, so an agent that loses its seat is refused
    /// rather than given the person's powers. Holds the seat names.
    NoActor(Vec<String>),
    /// The seat's role does not do this: a seat that is not an advisor
    /// does not plan phases ([`PLANS_PHASES`]); an auditor reads and never
    /// writes to the tree; an advisor adds items, sends messages and
    /// raises decisions for the person, and nothing else. Exit status
    /// 2, like any refusal.
    RoleForbids {
        seat: String,
        role: crate::config::Role,
        what: &'static str,
    },
    /// The seat holds back near its usage limit (`crate::hold_back`), and
    /// the command would take new work: a claim, a follow-up, an
    /// auditor's queue. A refusal, of the kind `refused`, exit status 2.
    HeldBack {
        seat: String,
        held: crate::hold_back::Held,
    },
    /// Two writers kept colliding; the caller may retry.
    Contended,
    /// The exit scan found something in a commit or in files. Exit
    /// status 2, like any confidentiality refusal. Hits give a place and
    /// a category, never the text.
    Leak {
        /// What was scanned: a commit's short hash, or "working tree".
        what: String,
        hits: Vec<crate::exits::Hit>,
    },
    /// `ris check` found a failing check. Exit status 3. Nothing was
    /// recorded.
    CheckFailed {
        lines: Vec<String>,
    },
    /// One or more checks failed. Exit status 3. The runs are in the
    /// log and their output is evidence.
    ChecksFailed {
        item: ris_core::ids::ItemId,
        /// The checks that failed: those of `ris done` or of a merge,
        /// which says what the item did not become
        /// ([`crate::render::item_calls::became`]).
        stage: ris_core::primitives::CheckStage,
        failed: Vec<(String, ris_core::ids::EvidenceId)>,
        /// The per-check lines already composed for printing.
        lines: Vec<String>,
    },
    Io(std::io::Error),
    /// Anything else, in one line.
    Other(String),
    /// The log holds event `seq`, which holds what this build does not
    /// know (`unknown`), and the command is handed over (`crate::newer`)
    /// with `args` in place of its own: for a seat's process, which
    /// carries on from where it was rather than starting again.
    HandOver {
        unknown: Unknown,
        seq: u64,
        args: Vec<String>,
    },
    /// The log holds event `seq`, which holds what this build does not
    /// know (`unknown`), and this process had already appended
    /// `recorded`: the command is not handed over (`crate::newer`), since
    /// run from the start it would append them a second time.
    Interrupted {
        unknown: Unknown,
        seq: u64,
        recorded: Vec<String>,
    },
    /// An error that says only what went wrong (`error`), with the step
    /// that is left (`next`) said after it. It is of the kind `error` is
    /// ([`CliError::cause`]), and exits as it does.
    Next {
        error: Box<CliError>,
        next: String,
    },
}

impl CliError {
    /// A refusal the core does not make, said in `body`: printed with
    /// the opening every refusal has ([`refused`]).
    pub fn refused(body: impl std::fmt::Display) -> Self {
        Self::Other(refused(body))
    }

    /// The stable kind used in command failures and supervisor exit records.
    pub fn kind(&self) -> crate::schema::ErrorKind {
        use crate::schema::ErrorKind;
        match self.cause() {
            CliError::Refused(_) | CliError::HeldBack { .. } => ErrorKind::Refused,
            CliError::Leak { .. } => ErrorKind::Leak,
            CliError::RoleForbids { .. } => ErrorKind::RoleForbids,
            CliError::CheckFailed { .. } => ErrorKind::CheckFailed,
            CliError::ChecksFailed { .. } => ErrorKind::ChecksFailed,
            CliError::NotAProject(_) => ErrorKind::NotAProject,
            CliError::AlreadyAProject(_) => ErrorKind::AlreadyAProject,
            CliError::Config(_) => ErrorKind::Config,
            CliError::UnknownAgent(_) | CliError::UnknownSeatMark(_) => ErrorKind::UnknownAgent,
            CliError::NoActor(_) => ErrorKind::NoActor,
            CliError::Contended => ErrorKind::Contended,
            CliError::Store(_) | CliError::HandOver { .. } | CliError::Interrupted { .. } => {
                ErrorKind::Store
            }
            CliError::Io(_) => ErrorKind::Io,
            // `cause` gives no error of this kind.
            CliError::Other(_) | CliError::Next { .. } => ErrorKind::Other,
        }
    }

    /// The error itself: what a next step was added to
    /// ([`CliError::Next`]), and any other error as it is.
    pub fn cause(&self) -> &CliError {
        match self {
            Self::Next { error, .. } => error.cause(),
            other => other,
        }
    }

    /// For a failure because the log holds an event a newer build wrote,
    /// with what this build does not know in it: the event as the
    /// command met it.
    pub fn newer_log(&self) -> Option<crate::newer::Met<'_>> {
        let met = |unknown, seq, own, recorded| crate::newer::Met {
            unknown,
            seq,
            own,
            recorded,
        };
        match self.cause() {
            Self::Store(StoreError::Newer { seq, unknown }) => Some(met(unknown, *seq, None, &[])),
            Self::HandOver { unknown, seq, args } => Some(met(unknown, *seq, Some(args), &[])),
            Self::Interrupted {
                unknown,
                seq,
                recorded,
            } => Some(met(unknown, *seq, None, recorded)),
            _ => None,
        }
    }
}

impl std::fmt::Display for CliError {
    // Mutable by interface: `std::fmt::Display::fmt` hands its
    // implementer the formatter through `&mut`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(r) => write!(f, "{r}\n  next: {}", r.next_step()),
            Self::Store(e) => write!(f, "{e}"),
            Self::NotAProject(p) => write!(
                f,
                "no {DIR}/ in {} or above\n  next: `ris init` in the project root",
                p.display()
            ),
            Self::AlreadyAProject(p) => write!(f, "{} already exists", p.display()),
            Self::Config(e) => write!(f, "{e}"),
            Self::UnknownAgent(a) => write!(
                f,
                "RIS_AGENT={a} is not a seat in {DIR}/config.toml\n  next: add the seat with `ris seat add`, or set RIS_AGENT={PERSON} to act as the person"
            ),
            Self::UnknownSeatMark(a) => write!(
                f,
                "{}",
                refused(format_args!(
                    "{SEAT_MARK}={a} marks a run of a seat that is not in {DIR}/config.toml\n  next: the person adds the seat back with `ris seat add` and starts it with `ris up`; {SEAT_MARK} is set by ris for a seat's run, never by hand"
                ))
            ),
            Self::NoActor(seats) => write!(
                f,
                "{}",
                refused(format_args!(
                    "RIS_AGENT is not set, so ris does not know who is acting\n  next: set RIS_AGENT={PERSON} if you are the person (once, in your shell profile), or RIS_AGENT=<seat> for an agent{}",
                    if seats.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", seats.join(", "))
                    }
                ))
            ),
            Self::RoleForbids { seat, role, what } => {
                use crate::config::Role;
                // Matched exhaustively, so a new role must say its own
                // next step.
                let (a, next) = match role {
                    Role::Advisor => (
                        "an",
                        "`ris item add`, `ris send` or `ris decision raise --substantive`; \
                         the person or a writing seat does this",
                    ),
                    Role::Auditor => (
                        "an",
                        "`ris audit` for the review queue; a builder or lead seat does this",
                    ),
                    Role::Lead | Role::Builder => (
                        "a",
                        "check the seat's role in .osiris/config.toml; `ris status` shows it",
                    ),
                };
                let next = if *what == PLANS_PHASES {
                    "raise the plan with the person; `ris item add` with no `--phase` adds to \
                     the open phase, and `--phase none` to the backlog"
                } else {
                    next
                };
                write!(
                    f,
                    "{}",
                    refused(format_args!(
                        "{seat} is {a} {role}, and {a} {role} does not {what}\n  next: {next}"
                    ))
                )
            }
            Self::HeldBack { seat, held } => write!(
                f,
                "{}",
                refused(format_args!(
                    "{seat} is {}, and takes no new work until {}\n  next: end the session: \
                     what you hold you still finish and hand over (done, merge, release, a \
                     review, a message, a decision), and ris starts {seat} again once the \
                     window resets",
                    crate::hold_back::said(held),
                    crate::status::clock(held.until)
                ))
            ),
            Self::Contended => write!(f, "the log kept moving under this command; try again"),
            Self::Leak { what, hits } => {
                writeln!(
                    f,
                    "{}",
                    refused(format_args!(
                        "{what} contains what the ground rule keeps out:"
                    ))
                )?;
                for h in hits {
                    writeln!(f, "  {h}")?;
                }
                write!(
                    f,
                    "  next: remove it (a test fixture assembles its canary at runtime), \
                     rotate anything that was a real secret, and run again"
                )
            }
            Self::CheckFailed { lines } => write!(f, "{}", lines.join("\n")),
            Self::ChecksFailed {
                item,
                stage,
                failed,
                lines,
            } => {
                for l in lines {
                    writeln!(f, "{l}")?;
                }
                write!(
                    f,
                    "{}: {} check(s) failed\n  next: read the evidence ({}), fix, and run again",
                    crate::render::item_calls::not_become(*item, *stage),
                    failed.len(),
                    failed
                        .iter()
                        .map(|(_, e)| e.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            Self::Io(e) => write!(f, "{e}"),
            Self::Other(e) => write!(f, "{e}"),
            Self::Next { error, next } => write!(f, "{error}\n  next: {next}"),
            Self::HandOver { unknown, seq, .. } | Self::Interrupted { unknown, seq, .. } => {
                write!(f, "{}", crate::newer::met(unknown, *seq))
            }
        }
    }
}

impl std::error::Error for CliError {}

impl From<Refusal> for CliError {
    fn from(r: Refusal) -> Self {
        Self::Refused(r)
    }
}

impl From<StoreError> for CliError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<std::io::Error> for CliError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// The log and its fold, with text available by event.
pub struct Loaded {
    pub spot_scope: crate::config::SpotScope,
    pub spot_check_due: Option<ris_core::ids::PhaseId>,
    /// The reviews of a phase the project asks for, as its configuration
    /// gives them (`Config::reviews`), as [`Loaded::configured`] is
    /// given them: all three from [`Loaded::new`].
    pub reviews: Vec<ris_core::primitives::ReviewKind>,
    /// The prices of tokens the project's configuration gives
    /// (`Config::prices`), as [`Loaded::configured`] is given them:
    /// none from [`Loaded::new`].
    pub prices: crate::prices::Prices,
    /// The files each merged commit of the log changed, as git gives
    /// them (`crate::cited::read`), as [`Loaded::configured`] is given
    /// them: `None` where git was not asked, as from [`Loaded::new`] and
    /// from every command that prints nothing of them.
    pub merged_files: Option<crate::cited::MergedFiles>,
    pub state: State,
    pub log: Vec<Event>,
    by_seq: BTreeMap<u64, usize>,
}

impl Loaded {
    /// `log` and its fold `state`, for a project whose configuration
    /// gives no reviews or prices of its own: all three reviews, and no
    /// prices.
    pub(crate) fn new(log: Vec<Event>, state: State, scope: crate::config::SpotScope) -> Self {
        Self::configured(
            log,
            state,
            scope,
            crate::config::default_reviews(),
            crate::prices::Prices::new(),
            None,
        )
    }

    /// `log` and its fold `state`, for a project whose configuration
    /// gives the spot check `scope`, asks for `reviews` and prices its
    /// models' tokens at `prices`, with the files its merged commits
    /// changed where git was asked for them (`merged_files`). Every
    /// Loaded is built here, so each part it carries from outside the
    /// log is given at every place that builds one.
    pub(crate) fn configured(
        log: Vec<Event>,
        state: State,
        scope: crate::config::SpotScope,
        reviews: Vec<ris_core::primitives::ReviewKind>,
        prices: crate::prices::Prices,
        merged_files: Option<crate::cited::MergedFiles>,
    ) -> Self {
        let by_seq = log.iter().enumerate().map(|(i, e)| (e.seq, i)).collect();
        let spot_check_due = state.open_phase().map(|p| p.id).filter(|id| {
            scope != crate::config::SpotScope::Off
                && state
                    .kind_review(*id, ris_core::primitives::ReviewKind::SpotCheck)
                    .is_none()
        });
        Self {
            state,
            log,
            by_seq,
            spot_scope: scope,
            spot_check_due,
            reviews,
            prices,
            merged_files,
        }
    }

    /// This log and its configuration, with `merged_files` as what git
    /// gave for its merged commits.
    pub fn with_merged_files(self, merged_files: Option<crate::cited::MergedFiles>) -> Self {
        Self::configured(
            self.log,
            self.state,
            self.spot_scope,
            self.reviews,
            self.prices,
            merged_files,
        )
    }

    /// The log as it stood when event `seq` was its last, folded again;
    /// the whole log where it has no such event. The configuration is
    /// this one's, and so is what git gave for the merged commits, which
    /// is the same for a commit whenever it is asked.
    pub fn as_at(&self, seq: u64) -> Result<Self, StoreError> {
        let end = self.by_seq.get(&seq).map_or(self.log.len(), |i| i + 1);
        let log = self.log[..end].to_vec();
        let state = State::fold(&log).map_err(StoreError::Inconsistent)?;
        Ok(Self::configured(
            log,
            state,
            self.spot_scope,
            self.reviews.clone(),
            self.prices.clone(),
            self.merged_files.clone(),
        ))
    }

    /// The event at `seq`, if the log has it.
    pub fn event(&self, seq: u64) -> Option<&Event> {
        self.by_seq.get(&seq).map(|i| &self.log[*i])
    }

    /// A text field of the event at `seq`, if the event carries it and
    /// it has not been removed: for optional fields.
    pub fn log_text(&self, seq: u64, field: &str) -> Option<&str> {
        self.by_seq
            .get(&seq)
            .and_then(|i| self.log[*i].text_field(field))
            .map(Text::as_str)
    }

    /// A text field of the event at `seq`, or a marker if the text has
    /// been removed.
    pub fn text(&self, seq: u64, field: &str) -> &str {
        self.by_seq
            .get(&seq)
            .and_then(|i| self.log[*i].text_field(field))
            .map(Text::as_str)
            .unwrap_or("[text removed]")
    }

    /// The name `phase`'s branch was given when it opened (`ris phase
    /// open --branch`), or `None` when it took the default.
    pub fn branch_given(&self, phase: &Phase) -> Option<&str> {
        self.event(phase.at)?.text_field("branch").map(Text::as_str)
    }

    /// The name of `phase`'s branch: the one it was given when it
    /// opened, or `phase/P-n`. The one place the name is read, for
    /// whatever asks which branch a phase's work is on. A name is all
    /// it is: whether the branch exists is for the caller to ask git.
    pub fn phase_branch(&self, phase: &Phase) -> String {
        match self.branch_given(phase) {
            Some(name) => name.to_owned(),
            None => default_phase_branch(phase.id),
        }
    }
}

/// Each opening of a phase in `log`, in order, with the events the phase
/// was open for, as their places in `log`: from its opening to its close,
/// or to the event before another phase opens, or to the end of the log.
/// The opening and the close are both among them, being steps taken in
/// the phase. This is the one statement of a phase's bounds in the log:
/// whatever asks which events a phase holds, or which phase an event is
/// in, asks here.
pub fn phase_spans(log: &[Event]) -> Vec<(PhaseId, std::ops::Range<usize>)> {
    log.iter()
        .enumerate()
        .filter_map(|(o, e)| match &e.structure {
            Structure::PhaseOpened { phase } => {
                let end = log[o + 1..]
                    .iter()
                    .position(|later| {
                        matches!(
                            later.structure,
                            Structure::PhaseClosed { .. } | Structure::PhaseOpened { .. }
                        )
                    })
                    .map_or(log.len(), |k| {
                        let at = o + 1 + k;
                        match log[at].structure {
                            Structure::PhaseClosed { .. } => at + 1,
                            _ => at,
                        }
                    });
                Some((*phase, o..end))
            }
            _ => None,
        })
        .collect()
}

/// The events of `log` written while `phase` was open, over each of its
/// openings ([`phase_spans`]).
pub fn during(log: &[Event], phase: PhaseId) -> impl Iterator<Item = &Event> {
    phase_spans(log)
        .into_iter()
        .filter(move |(p, _)| *p == phase)
        .flat_map(move |(_, span)| &log[span])
}

/// The seat that last claimed `item` in the events `before`: the seat
/// that holds it, or held it last, at that point of the log.
pub fn claimer(before: &[Event], item: ItemId) -> Option<&AgentName> {
    before.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemClaimed { item: i, agent } if *i == item => Some(agent),
        _ => None,
    })
}

/// The phase each event of `log` was written in ([`phase_spans`]), by
/// the event's sequence number. An event written while no phase was open
/// is absent.
pub fn phase_of_each(log: &[Event]) -> BTreeMap<u64, PhaseId> {
    phase_spans(log)
        .into_iter()
        .flat_map(|(phase, span)| log[span].iter().map(move |e| (e.seq, phase)))
        .collect()
}

/// The name a phase's branch takes when it is given none.
pub fn default_phase_branch(phase: PhaseId) -> String {
    format!("phase/{phase}")
}

/// The configuration and the checks file of a project, as their
/// contents were read, so that a process keeping the project open can
/// tell by contents, and not by a file's time, that one has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigText {
    pub config: String,
    /// `None` where the project has no checks file.
    pub checks: Option<String>,
}

impl ConfigText {
    /// Read both from the project whose `.osiris/` is in `root`.
    pub fn read(root: &Path) -> Result<Self, CliError> {
        let dir = root.join(DIR);
        let config = fs::read_to_string(dir.join(CONFIG_FILE))?;
        let checks = match fs::read_to_string(dir.join(CHECKS_FILE)) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        Ok(Self { config, checks })
    }

    /// The configuration and the checks they hold, or why they do not
    /// parse.
    pub fn parse(&self) -> Result<(Config, ChecksConfig), CliError> {
        let config = Config::parse(&self.config).map_err(CliError::Config)?;
        config.check_agent_names().map_err(CliError::Config)?;
        let checks = match &self.checks {
            Some(t) => ChecksConfig::parse(t).map_err(CliError::Config)?,
            None => ChecksConfig::default(),
        };
        Ok((config, checks))
    }
}

/// An open project.
pub struct Project {
    /// Where `.osiris/` lives: the main worktree of the repository.
    pub root: PathBuf,
    /// The caller's own worktree: where checks run and where its commits
    /// are read. The same as `root` at width one.
    pub work: PathBuf,
    pub config: Config,
    pub checks: ChecksConfig,
    pub policy: Policy,
    pub evidence: EvidenceStore,
    store: SqliteStore,
}

/// The events a process has appended to the log, oldest first. The
/// project does not hold it: a project is where the store is and how it
/// is configured, and never changes once opened, while this is what one
/// process has done. A command starts with [`Appended::none`]; each
/// write ([`Project::run_after`]) is given the record and gives back a new
/// one with its own events after it, and each read that can follow a
/// write is given the newest ([`Project::load_after`]). With any event
/// in it, a read that meets a kind this build does not know fails as
/// [`CliError::Interrupted`] and says what was appended; with none,
/// the command is handed to a newer ris (`crate::newer`), which is
/// right only where nothing was written. So a read given an older
/// record than the newest would have the command run twice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Appended(Vec<Event>);

impl Appended {
    /// The record of a process that has appended nothing.
    pub fn none() -> Self {
        Self(Vec::new())
    }

    /// This record with `events` appended after it.
    fn with(&self, events: &[Event]) -> Self {
        Self(self.0.iter().chain(events).cloned().collect())
    }
}

/// One step for each of `xs`, in order, each given what the process has
/// appended so far and giving what it made with what the process has
/// appended after it: what the steps made, in order, and what the
/// process has appended once all ran, `appended` being what it had
/// before.
pub fn each_after<X, T>(
    appended: &Appended,
    xs: impl IntoIterator<Item = X>,
    step: impl Fn(&Appended, X) -> (T, Appended),
) -> (Vec<T>, Appended) {
    try_each_after(appended, xs, |appended, x| {
        Ok::<_, std::convert::Infallible>(step(appended, x))
    })
    .unwrap_or_else(|never| match never {})
}

/// [`each_after`] for a step that can fail: the first failure ends the
/// steps and is given back.
pub fn try_each_after<X, T, E>(
    appended: &Appended,
    xs: impl IntoIterator<Item = X>,
    step: impl Fn(&Appended, X) -> Result<(T, Appended), E>,
) -> Result<(Vec<T>, Appended), E> {
    xs.into_iter()
        .try_fold((Vec::new(), appended.clone()), |(made, appended), x| {
            let (one, appended) = step(&appended, x)?;
            Ok((made.into_iter().chain([one]).collect(), appended))
        })
}

impl Project {
    /// Where the agents' rules live: inside `.osiris/` in a local setup,
    /// at the root otherwise.
    pub fn rules_path(&self) -> PathBuf {
        let local = self.root.join(DIR).join(RULES_FILE);
        if local.exists() {
            local
        } else {
            self.root.join(RULES_FILE)
        }
    }

    /// Walk up from `start` to the directory holding `.osiris/`.
    /// Find the store from `start`: `RIS_ROOT` if set, else the nearest
    /// directory above with `.osiris/`, else the main worktree of the
    /// git repository `start` is in (so every worktree of a repository
    /// shares one store). Checks run in `start`'s own worktree.
    pub fn find(start: &Path) -> Result<Self, CliError> {
        let root = Self::locate(start).ok_or_else(|| CliError::NotAProject(start.to_path_buf()))?;
        let work = git_path(start, &["rev-parse", "--show-toplevel"]);
        Self::open_in(&root, work.as_deref().unwrap_or(&root))
    }

    fn locate(start: &Path) -> Option<PathBuf> {
        if let Some(root) = env::var_os(ROOT_VAR) {
            let root = PathBuf::from(root);
            return root.join(DIR).is_dir().then_some(root);
        }
        if let Some(found) = start.ancestors().find(|d| d.join(DIR).is_dir()) {
            return Some(found.to_path_buf());
        }
        let common = git_path(
            start,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let main = common.parent()?.to_path_buf();
        main.join(DIR).is_dir().then_some(main)
    }

    /// Create `.osiris/` in `root` from the templates.
    /// Create `.osiris/`. With `local`, nothing tracked changes: the
    /// rules go inside `.osiris/`, and the ignore lines go in git's
    /// local exclude file, which is never committed. The checks file is
    /// the one for `starter`.
    pub fn init(root: &Path, local: bool, starter: &Starter) -> Result<Self, CliError> {
        let dir = root.join(DIR);
        if dir.exists() {
            return Err(CliError::AlreadyAProject(dir));
        }
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(CONFIG_FILE), Config::TEMPLATE)?;
        fs::write(dir.join(CHECKS_FILE), starter_check::checks_file(starter))?;
        fs::write(
            dir.join(crate::tools::FILE),
            crate::tools::ToolsConfig::TEMPLATE,
        )?;
        crate::rules_file::init(root, local)?;
        if local {
            if crate::git::is_repository(root) {
                exclude_locally(root, &[&format!("{DIR}/"), LOCAL_IMPORT_FILE])?;
                // The agent tool's local rules file imports the rules.
                // An existing one is left alone.
                let import = root.join(LOCAL_IMPORT_FILE);
                if !import.exists() {
                    fs::write(&import, format!("@{DIR}/{RULES_FILE}\n"))?;
                }
            }
            return Self::open(root);
        }
        // The store stays out of git. Export, when wanted, is explicit.
        if root.join(".git").exists() {
            let gitignore = root.join(".gitignore");
            let existing = fs::read_to_string(&gitignore).unwrap_or_default();
            let ignored = with_lines(&existing, &[&format!("{DIR}/")]);
            if ignored != existing {
                fs::write(&gitignore, ignored)?;
            }
        }
        Self::open(root)
    }

    /// The project whose `.osiris/` is in `root`, read from there
    /// alone: unlike [`Project::find`], `RIS_ROOT` plays no part.
    pub fn open(root: &Path) -> Result<Self, CliError> {
        Self::open_in(root, root)
    }

    /// The project whose `.osiris/` is in `root`, as [`Project::open`]
    /// reads it, for a caller whose worktree is `work`.
    pub fn open_in(root: &Path, work: &Path) -> Result<Self, CliError> {
        let dir = root.join(DIR);
        let (config, checks) = ConfigText::read(root)?.parse()?;
        let policy = config.policy();
        let evidence = EvidenceStore::open(dir.join("evidence"))?;
        let store = SqliteStore::open(&dir.join(STORE_FILE))?;
        Ok(Self {
            root: root.to_path_buf(),
            work: work.to_path_buf(),
            config,
            checks,
            policy,
            evidence,
            store,
        })
    }

    /// Take in the configuration and the checks file as `text` holds
    /// them, as a process that keeps the project open reads them again:
    /// the project with them, and whether they parsed. Where they do
    /// not, the project keeps what it had, and the error says why.
    pub fn reconfigured(self, text: &ConfigText) -> (Self, Result<(), CliError>) {
        match text.parse() {
            Ok((config, checks)) => {
                let p = Self {
                    policy: config.policy(),
                    config,
                    checks,
                    ..self
                };
                (p, Ok(()))
            }
            Err(e) => (self, Err(e)),
        }
    }

    /// Where the project keeps its runs: each run's output, and the
    /// locks of the seats' live and waiting processes.
    pub fn runs_dir(&self) -> PathBuf {
        self.root.join(DIR).join("runs")
    }

    /// Who is acting, from the environment as [`actor_from`] reads it.
    pub fn actor(&self) -> Result<Actor, CliError> {
        let mark = env::var(SEAT_MARK).ok();
        let run_root = env::var_os(ROOT_VAR).map(PathBuf::from);
        let agent = env::var(AGENT_VAR).ok();
        actor_from(
            mark.as_deref(),
            run_root.as_deref(),
            agent.as_deref(),
            &self.root,
            &self.config,
        )
    }

    /// Scan free text from the command line under this project's policy.
    pub fn text(&self, field: &str, raw: &str) -> Result<Text, CliError> {
        Ok(Text::new(field, raw, &self.policy)?)
    }

    /// The events from `from` on, unverified: the caller verifies them
    /// against the head it holds. For a process that has appended
    /// nothing, as [`Project::load`] is.
    pub fn read_from(&self, from: u64) -> Result<Vec<Event>, CliError> {
        Ok(self.store.read_from(from)?)
    }

    /// Verify, fold and index the log, in a process that has appended
    /// nothing. A read that can follow a write is
    /// [`Project::load_after`].
    pub fn load(&self) -> Result<Loaded, CliError> {
        self.load_after(&Appended::none())
    }

    /// Verify, fold and index the log, in a process that has appended
    /// `appended`.
    pub fn load_after(&self, appended: &Appended) -> Result<Loaded, CliError> {
        let log = self.store.read_all().map_err(|e| unread(appended, e))?;
        ris_core::event::verify(&log).map_err(StoreError::Corrupt)?;
        let state = State::fold(&log).map_err(StoreError::Inconsistent)?;
        Ok(Loaded::configured(
            log,
            state,
            self.config.spot_check.scope,
            self.config.reviews.clone(),
            self.config.prices.clone(),
            None,
        ))
    }

    /// Apply a standalone command and return the state and events it produced.
    /// For a sequence of writes, carry the record through [`Project::run_after`].
    pub fn run(&self, command: &Command) -> Result<(Loaded, Vec<Event>), CliError> {
        self.run_after(&Appended::none(), command)
            .map(|(loaded, events, _)| (loaded, events))
    }

    /// Apply a command and append its events, in a process that has
    /// appended `appended`, retrying when another writer gets in first.
    /// Returns the state after, the events, and the record of what the
    /// process has appended now: `appended` with the events after it.
    /// Where the command is refused or the write fails, `appended` is
    /// still the record.
    pub fn run_after(
        &self,
        appended: &Appended,
        command: &Command,
    ) -> Result<(Loaded, Vec<Event>, Appended), CliError> {
        for _ in 0..20 {
            let loaded = self.load_after(appended)?;
            let effects = apply(&loaded.state, command)?;
            let events = seal(&loaded.state, effects, now_millis(), |_| fresh_salt());
            match self.store.append(&events) {
                Ok(()) => {
                    crate::wake::log_moved(&self.root);
                    let appended = appended.with(&events);
                    let after = self.after_append(&appended, loaded, &events)?;
                    return Ok((after, events, appended));
                }
                Err(StoreError::Conflict { .. }) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(CliError::Contended)
    }

    /// The state after a command's `events` were appended to `before`,
    /// in a process that has now appended `appended`.
    /// Read again from the log where this build can; where the log has
    /// since gained an event of a kind it does not know, which a newer
    /// ris wrote, the state is `before` with the command's own events,
    /// and a line says so. The command goes on from there and is never
    /// handed over (`crate::newer`): its events are in the log, and
    /// running it again would make them twice.
    fn after_append(
        &self,
        appended: &Appended,
        before: Loaded,
        events: &[Event],
    ) -> Result<Loaded, CliError> {
        match self.load_after(appended) {
            Err(CliError::Interrupted { seq, unknown, .. }) => {
                eprintln!("{}", crate::newer::appended_unread(&unknown, seq));
                with_own(before, events)
            }
            after => after,
        }
    }

    /// The chain head, for display.
    pub fn head(&self) -> Result<(u64, ris_core::ids::Hash), CliError> {
        Ok(self.store.head()?)
    }
}

/// A failure `e` to read the log, as a process that has appended
/// `appended` fails with it: an event a newer build wrote, met once the
/// process has appended, is [`CliError::Interrupted`], saying what it
/// appended.
fn unread(appended: &Appended, e: StoreError) -> CliError {
    match e {
        StoreError::Newer { seq, unknown } if !appended.0.is_empty() => CliError::Interrupted {
            unknown,
            seq,
            recorded: appended.0.iter().map(crate::newer::recorded).collect(),
        },
        e => e.into(),
    }
}

/// The log `before` with a command's own `events` after it, folded: the
/// state just after the command, as this build reads it, under
/// `before`'s configuration.
pub(crate) fn with_own(before: Loaded, events: &[Event]) -> Result<Loaded, CliError> {
    let Loaded {
        log,
        spot_scope,
        reviews,
        prices,
        merged_files,
        ..
    } = before;
    let log: Vec<Event> = log.into_iter().chain(events.iter().cloned()).collect();
    let state = State::fold(&log).map_err(StoreError::Inconsistent)?;
    Ok(Loaded::configured(
        log,
        state,
        spot_scope,
        reviews,
        prices,
        merged_files,
    ))
}

/// Who is acting in the project at `root`, configured by `config`:
///
/// - the seat a run's mark (`mark`, [`SEAT_MARK`]) names, while `root`
///   is the project the run was started in (`run_root`, `RIS_ROOT`),
///   whatever `agent` says; a mark naming no configured seat is refused;
/// - otherwise as `RIS_AGENT` (`agent`) says: `person`, or a configured
///   seat. Unset is refused, never taken to mean the person.
///
/// A mark is a run's, and a run is of one project: a command a seat's
/// run makes against another project (a test's own scratch project,
/// which it means by leaving `RIS_ROOT` out) is read by `RIS_AGENT`
/// there.
pub fn actor_from(
    mark: Option<&str>,
    run_root: Option<&Path>,
    agent: Option<&str>,
    root: &Path,
    config: &Config,
) -> Result<Actor, CliError> {
    let marked = mark
        .map(str::trim)
        .filter(|seat| !seat.is_empty() && run_root == Some(root));
    if let Some(seat) = marked {
        if !config.agents.contains_key(seat) {
            return Err(CliError::UnknownSeatMark(seat.to_owned()));
        }
        return Ok(Actor::Agent(AgentName(seat.to_owned())));
    }
    match agent.map(str::trim) {
        Some(PERSON) => Ok(Actor::Person),
        Some(name) if !name.is_empty() => {
            if !config.agents.contains_key(name) {
                return Err(CliError::UnknownAgent(name.to_owned()));
            }
            Ok(Actor::Agent(AgentName(name.to_owned())))
        }
        _ => Err(CliError::NoActor(config.agents.keys().cloned().collect())),
    }
}

/// Run git in `dir` and read one path from its output.
fn git_path(dir: &Path, args: &[&str]) -> Option<PathBuf> {
    crate::git::git(dir, args)
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// The shell's clock: milliseconds since the Unix epoch.
pub fn now_millis() -> u64 {
    millis_of(std::time::SystemTime::now())
}

/// A time as milliseconds since the Unix epoch; 0 for a time before it.
pub fn millis_of(at: std::time::SystemTime) -> u64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Sixteen bytes from the operating system's random source.
fn fresh_salt() -> Salt {
    let half = || getrandom::u64().expect("the OS random source is available");
    let bytes = [half().to_le_bytes(), half().to_le_bytes()].concat();
    Salt(
        bytes
            .try_into()
            .expect("two halves of eight bytes are sixteen"),
    )
}

#[cfg(test)]
#[path = "tests/project.rs"]
mod tests;
#[cfg(test)]
#[path = "tests/project_writes.rs"]
pub(crate) mod writes;
