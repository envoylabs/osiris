//! `ris`: the osiris command-line interface.
//!
//! Every subcommand is a thin shell over the core's `apply` and the
//! store. Output is plain text by default and JSON with `--json`. A
//! refusal exits 2 with the refusal and what to do next on stderr; a
//! failed check exits 3 with the failures and their evidence ids; any
//! other error exits 1.
//!
//! This file holds the argument types and the dispatch. What a command
//! does is a function named for it in a module of [`cmd`], by area.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use itertools::{Either, Itertools};
use ris_core::ids::{Actor, DecisionId, ItemId, PhaseId};
use ris_core::primitives::MessageKind;
use serde_json::json;

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris::style::Styling;

mod cmd;

#[derive(Parser)]
#[command(
    name = "ris",
    version,
    disable_version_flag = true,
    disable_help_subcommand = true,
    about = "osiris: decide at the boundaries, build in between"
)]
struct Cli {
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    /// Print the version. It works as it always has and is left out of
    /// the help, which must fit one screen: nobody reads the help to
    /// find it.
    #[arg(short = 'V', long, action = clap::ArgAction::Version, hide = true)]
    version: (),
    /// Run as the worker of `ris done` or `ris merge` whose directory
    /// this is (`ris::work`). Given by the command that starts it, never
    /// by hand; a flag rather than an environment variable, so that the
    /// processes the worker's checks start do not inherit it.
    #[arg(long = "work-in", hide = true, value_name = "DIR")]
    work_in: Option<PathBuf>,
    /// The command was handed over by an older ris that met an event of
    /// a kind it did not know (`ris::newer`), so it is not handed on
    /// again. Given by that ris, never by hand.
    #[arg(long = "handed-over", hide = true, global = true)]
    handed_over: bool,
    #[command(subcommand)]
    command: Cmd,
}

/// The top-level commands `ris --help` lists, by area. Each visible
/// command is in exactly one area, which a test holds to.
const COMMAND_AREAS: &[(&str, &[&str])] = &[
    (
        "set up",
        &["init", "up", "down", "seat", "status", "logs", "watch"],
    ),
    (
        "plan",
        &["phase", "item", "decision", "decide", "eli5", "action"],
    ),
    (
        "work",
        &[
            "ready",
            "claim",
            "release",
            "checkpoint",
            "check",
            "done",
            "merge",
            "after-merge",
        ],
    ),
    ("talk", &["inbox", "send"]),
    ("read", &["show", "summary", "report", "metrics"]),
    ("review", &["audit", "map", "leap", "ui"]),
    ("safety", &["scan", "verify"]),
];

/// The command line as clap reads it, with the root help listing the
/// commands by area, several to a line, in place of one line each, so
/// that it fits one screen however many commands there are, and ending
/// with the kinds of id.
fn command() -> clap::Command {
    let areas = render::help::command_areas(COMMAND_AREAS);
    Cli::command()
        .help_template(format!(
            "{{about}}\n{{usage-heading}} {{usage}}\n\nCommands:\n{areas}\n\
             Options:\n{{options}}\n{{after-help}}"
        ))
        .after_help(render::ids::help_line())
}

/// The flags that once gave a command's reason under another name. The
/// text that justifies a command is given by one flag, `--reason`, on
/// every command that takes one, and its help begins with "Why"; no old
/// spelling is kept as a second name.
const OLD_REASON_FLAGS: &[&str] = &["--rationale", "--why", "--note"];

/// The one line that refuses an old spelling of a command's reason,
/// where `e`, clap's refusal of `args`, is of one: a flag of
/// `OLD_REASON_FLAGS`, a text typed after `--none`, which once carried
/// it, or the text `ris decision send-back` once took with no flag.
fn old_reason_spelling(e: &clap::Error, args: &[String]) -> Option<String> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let unknown = match e.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(unknown)) if e.kind() == ErrorKind::UnknownArgument => unknown,
        _ => return None,
    };
    if OLD_REASON_FLAGS.contains(&unknown.as_str()) {
        Some(format!(
            "refused: `{unknown}` is no longer a flag: a command's reason is given with `--reason \"...\"`"
        ))
    } else if unknown.starts_with('-') {
        None
    } else if args
        .windows(2)
        .any(|w| w[0] == "--none" && w[1] == *unknown)
    {
        Some(
            "refused: `--none` takes no text: say why nothing follows with `--none --reason \"...\"`"
                .to_owned(),
        )
    } else if args.iter().any(|a| a == "send-back") {
        Some(
            "refused: `ris decision send-back D-n` takes what is unclear with `--reason \"...\"`"
                .to_owned(),
        )
    } else {
        None
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Create .osiris/ in the current directory, and OSIRIS.md if absent.
    Init {
        /// Change nothing tracked: rules inside .osiris/, ignore lines
        /// in .git/info/exclude, CLAUDE.local.md importing the rules.
        #[arg(long)]
        local: bool,
    },
    /// Create a builder's worktree beside the repository, on its own
    /// branch from the phase branch, with the rules imported. Done by
    /// `ris up`; not listed in help.
    #[command(hide = true)]
    Worktree { seat: String },
    /// Make the harness match .osiris/config.toml, doing only the
    /// difference: worktrees, idle worktrees fast-forwarded to the phase
    /// branch, resumes, and agents started in the background. Safe to
    /// run again. The person's.
    Up {
        /// Only these seats; all of them when none is named.
        seats: Vec<String>,
        /// Start each seat to finish and hand over what it holds, and take
        /// nothing new; a seat holding nothing is not started. Once its
        /// run stops it is paused again.
        #[arg(long)]
        finish: bool,
    },
    /// Bring the harness down without losing work. Plain, each seat
    /// finishes and hands over the item it holds, which ris checks and
    /// merges, and its agent stops at its next claim; a check or a merge
    /// already running goes on to its end. Safe to run again.
    Down {
        /// Only these seats; all of them when none is named.
        seats: Vec<String>,
        /// Each seat finishes its item and hands it over: ris runs its
        /// checks, and its merge then waits for `ris up`.
        #[arg(long, conflicts_with = "now")]
        at_commit: bool,
        /// End each seat's agent, and any checks or merge of its, at
        /// once: its claims stay, and what is not committed stays in its
        /// worktree.
        #[arg(long)]
        now: bool,
    },
    /// Be the project's supervisor, which starts the seats by fixed rules
    /// over the log: `ris up` starts it in the background where none is
    /// alive. Not run by hand.
    #[command(hide = true)]
    Supervise {
        /// Start event of the process handing supervision to this build.
        /// Given only with `--handed-over`, which the command's own
        /// function checks: the parser does not count the global flag
        /// where a hand-over puts it, in front of the subcommand.
        #[arg(long, hide = true)]
        started: Option<u64>,
        /// Arguments a hand-over gave that this build does not know,
        /// taken here so that the command's own function, and not the
        /// parser, refuses them, after recording the end of the run that
        /// handed over.
        #[arg(hide = true, trailing_var_arg = true, allow_hyphen_values = true)]
        unknown: Vec<String>,
    },
    /// A seat's latest run output, as text. With no seat, every seat's,
    /// each line prefixed with its seat.
    Logs {
        seat: Option<String>,
        /// Keep printing until the run stops; with no seat, until no
        /// seat is running.
        #[arg(long, short)]
        follow: bool,
    },
    /// Print the agents' rules (what OSIRIS.md holds). Not listed in
    /// help: named wherever it is needed. With `--render`, write a
    /// rules file instead: these rules, then the project's own part.
    #[command(hide = true)]
    Rules {
        /// Install the editable starter at a missing source path, by its
        /// path from the project's root (the person's).
        #[arg(long, conflicts_with_all = ["render", "check"])]
        starter: Option<PathBuf>,
        /// The project's own part of the rules, a file in the
        /// repository, by its relative path. The person's only: a seat
        /// never writes its own rules.
        #[arg(long, requires = "to")]
        render: Option<PathBuf>,
        /// The rules file to render into, by its relative path.
        #[arg(long, requires = "render")]
        to: Option<PathBuf>,
        /// Write nothing: say whether the rules file is what the rules
        /// and the project's part render, and exit 3 when it is not.
        /// Anyone may run it.
        #[arg(long, requires = "render")]
        check: bool,
    },
    /// List the skills osiris ships, or with a name print that skill.
    /// Reads no state, so it runs anywhere and for every role. Not
    /// listed in help: the rules describe it.
    #[command(hide = true)]
    Skill {
        /// The skill to print; every skill is listed when none is named.
        #[arg(conflicts_with = "install")]
        name: Option<String>,
        /// Write the skills into the user skills folder of each agent
        /// tool found on PATH, replacing the folders of their names and
        /// leaving every other alone. The person's.
        #[arg(long)]
        install: bool,
        /// With `--install`: write nothing, and say for each tool found
        /// which skills are missing or differ. Anyone may run it.
        #[arg(long, requires = "install")]
        check: bool,
    },
    /// Add an agent seat to .osiris/config.toml (the person's), or
    /// report a fault in your own seat's setup (`ris seat fault`).
    Seat {
        #[command(subcommand)]
        action: SeatCmd,
    },
    /// Open or close a phase.
    Phase {
        #[command(subcommand)]
        action: PhaseCmd,
    },
    /// Add an item to the open phase, or supersede one.
    Item {
        #[command(subcommand)]
        action: ItemCmd,
    },
    /// Items you may claim now.
    Ready,
    /// Take an item. Needs RIS_AGENT.
    Claim { item: ItemId },
    /// Return a claimed item to ready: its holder, or the person.
    Release { item: ItemId },
    /// Take the work a run left unfinished on an item you hold, kept on
    /// its checkpoint, into your worktree.
    Checkpoint {
        #[command(subcommand)]
        action: CheckpointCmd,
    },
    /// The review queue, the open phase's items; with an item, record
    /// that you reviewed it; with --file, record how closely that
    /// file's change should be read, for the map.
    Audit {
        /// Draw and record the phase's random sample of functions.
        #[arg(long, conflicts_with_all = ["item","all","file","finding"])]
        spot_check: bool,
        /// File a finding for a numbered place in a recorded pick.
        #[arg(long, requires_all = ["pick","place"], conflicts_with_all = ["item","all","file"])]
        finding: Option<String>,
        /// The spot check's pick number, as `ris audit --spot-check`
        /// printed it.
        #[arg(long, requires = "finding")]
        pick: Option<u64>,
        /// The one-based number of the place in that pick.
        #[arg(long, requires = "finding")]
        place: Option<usize>,
        /// Phase item whose work the finding bears on.
        #[arg(long, requires = "finding")]
        about: Option<ItemId>,
        item: Option<ItemId>,
        /// Every phase's items, not only the open phase's.
        #[arg(long, conflicts_with = "item")]
        all: bool,
        /// A file the open phase changed, as `ris map` lists it: record
        /// your judgement of its risk. Again for the same file, the
        /// later one stands.
        #[arg(long, value_name = "PATH", requires_all = ["risk", "reason"], conflicts_with_all = ["item", "all"])]
        file: Option<String>,
        /// The level you judge the file's change to be.
        #[arg(long, value_enum, value_name = "LEVEL", requires = "file")]
        risk: Option<Level>,
        /// Why you judge it so, in one line.
        #[arg(long, requires = "file")]
        reason: Option<String>,
        /// Record an auditor's review of the open phase. For spot-check,
        /// read the places from the phase's pick and record findings first.
        #[arg(long, value_enum, value_name = "KIND", conflicts_with_all = ["item", "all", "file", "spot_check", "finding"])]
        review: Option<ReviewOf>,
        /// With `--review`: an item you added for what the review
        /// found. Give it once for each.
        #[arg(long, value_name = "ITEM", requires = "review")]
        raised: Vec<ItemId>,
    },
    /// The person's own spot check: draw places in the code at random,
    /// as the spot check draws them, and show each with what ris holds
    /// about it: in the window on the work (`ris ui`), on its Leap
    /// view, where ris is built with one and you run it at a terminal,
    /// and printed otherwise. With --answer, say what is wrong at one,
    /// which ris adds as an item, in the open phase about the item
    /// --about cites or in the backlog, then shows what spot checks
    /// found at the place. With --nothing-wrong, say that nothing is
    /// wrong at one, which ris records for the place, adding no item,
    /// and then shows the same.
    Leap {
        /// How many places to draw; the spot check's count where not
        /// given.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..), conflicts_with = "answering")]
        count: Option<u16>,
        /// Print the places drawn, each with its orientation and its
        /// code, and open nothing.
        #[arg(long, conflicts_with = "answering")]
        list: bool,
        /// What is wrong at a place of a leap, in a line.
        #[arg(long, group = "answering", requires_all = ["draw", "place"])]
        answer: Option<String>,
        /// That nothing is wrong at a place of a leap.
        #[arg(long, group = "answering", requires_all = ["draw", "place"])]
        nothing_wrong: bool,
        /// The leap's number, as `ris leap` printed it.
        #[arg(long, requires = "answering")]
        draw: Option<u64>,
        /// The one-based number of the place in that leap.
        #[arg(long, requires = "answering")]
        place: Option<usize>,
        /// Phase item whose work the answer bears on; needed where the
        /// phase changed the place's file.
        #[arg(long, requires = "answer")]
        about: Option<ItemId>,
    },
    /// Something only the person can do: raise one, or record it done.
    Action {
        #[command(subcommand)]
        action: ActionCmd,
    },
    /// Raise a decision: mechanical ones are taken at once and logged;
    /// substantive ones wait for the person and set the item aside.
    Decision {
        #[command(subcommand)]
        action: DecisionCmd,
    },
    /// A decision's full case: what it is about, the pros and cons of
    /// each option, and why the recommendation is what it is.
    Eli5 { decision: DecisionId },
    /// Take a queued decision: one of its options, or your own answer.
    /// With no decision, walk the queue of open substantive decisions,
    /// one per screen: a key picks an option, o gives your own answer,
    /// Enter skips the reason.
    /// With --json and no decision, print the queue.
    Decide {
        decision: Option<DecisionId>,
        /// The option number.
        #[arg(long, conflicts_with = "other", requires = "decision")]
        choose: Option<usize>,
        /// An answer that is not among the options.
        #[arg(long, requires = "decision")]
        other: Option<String>,
        /// Why; optional.
        #[arg(long, requires = "decision", default_value = "")]
        reason: String,
    },
    /// Run the project's checks here, recording nothing.
    Check {
        /// Only these checks; all of them when none are named.
        names: Vec<String>,
    },
    /// List the project's tools, declared in .osiris/tools.toml, or run
    /// one by name in your worktree and print what it printed. An
    /// auditor and an advisor run only a tool declared `reads_only`. Not
    /// listed in help: the rules describe it.
    #[command(hide = true)]
    Tool {
        /// The tool to run; every tool is listed when none is named.
        name: Option<String>,
        /// Given to the tool as they are, each as one argument.
        #[arg(requires = "name", trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run the checks that run after merges (`when = "after-merge"`) on
    /// the head of the open phase's work, in a worktree of their own, and
    /// record each run: those not run there yet, and those whose run
    /// there failed, again. The supervisor runs it after each merge; the
    /// person's.
    AfterMerge {
        /// Only the checks not run on the head yet, leaving a failed one
        /// as it is: how the supervisor runs it, so that a failure is not
        /// run again and again with nothing changed.
        #[arg(long, hide = true)]
        unrun_only: bool,
    },
    /// Mark a held item done, attaching evidence.
    Done {
        item: ItemId,
        /// A file to attach as evidence. Repeatable.
        #[arg(long = "evidence")]
        evidence: Vec<PathBuf>,
    },
    /// Record that a done item's commit is on the phase's branch.
    Merge {
        item: ItemId,
        /// The commit; defaults to git HEAD in the project root.
        #[arg(long)]
        commit: Option<String>,
    },
    /// The person's decision queue, or an agent's items and current
    /// messages: those about an item not yet merged, retired or
    /// superseded, and those sent since the open phase opened, newest
    /// first.
    Inbox {
        /// A seat's earlier messages too, after the current ones.
        #[arg(long)]
        all: bool,
    },
    /// Send a typed message to an agent.
    Send {
        to: String,
        #[arg(long, value_enum)]
        kind: Kind,
        #[arg(long)]
        about: Option<ItemId>,
        body: String,
    },
    /// One record in full: an item, decision, phase or message by id.
    Show { id: String },
    /// Work, cost and outcomes for an item or phase (default: the latest phase).
    Metrics { id: Option<String> },
    /// One picture of the open phase: its items, what they wait on and the open decisions on them.
    Summary {
        /// Every phase's work, not only the open phase's.
        #[arg(long)]
        all: bool,
    },
    /// One window on the work, left open until you close it, with six
    /// views kept current: Progress (the phase and its items, the
    /// seats, the decisions waiting for you, failed checks and the
    /// latest events), Map (the open phase's change set, as `ris map`
    /// draws it), Leap (the places of your latest `ris leap`, each with
    /// its code and what ris holds about it), Backlog (the items
    /// outside the open phase, and the
    /// command that brings one in), Decisions (the decisions waiting for
    /// you, each taken there by a key, and every decision taken, to read
    /// through with its case) and Metrics (what each phase's
    /// work cost and how it went, as `ris metrics` gives it). It stays across `ris up` and
    /// `ris down` and from one phase to the next, and a project has one.
    /// The person's, in a ris built with the `window` feature. It has no
    /// `--json` data.
    Ui {
        /// The view the window opens on.
        #[arg(long, value_parser = ["progress", "map", "leap", "backlog", "decisions", "metrics"], default_value = "progress")]
        view: String,
        /// Be the process that holds the window: what `ris ui` starts
        /// and leaves running, so it is not listed in help. Its first
        /// line of output says the window is shown, or why not.
        #[arg(long, hide = true)]
        hold: bool,
    },
    /// The phase report.
    Report,
    /// The phase's change set as a map of the source code: every source
    /// file with the lines the phase added and removed, and how the
    /// files connect. With no phase named, the open phase, or the last
    /// one closed. Run by the person at a terminal with no flags, it
    /// writes the page inside .osiris and opens it: in a window of its
    /// own where ris is built with one, in the browser where not.
    /// Given a git range instead, the change set between two commits of
    /// any repository, in a project or not.
    Map {
        /// The phase, such as P-3; or a git range, A..B (the files at B
        /// against A) or A...B (against where the two met).
        phase: Option<MapTarget>,
        /// Write one self-contained page that draws the map here.
        #[arg(long, value_name = "FILE")]
        html: Option<PathBuf>,
        /// Print the changed files ranked by risk, highest first, each
        /// with its reasons, and open nothing.
        #[arg(long, conflicts_with = "html")]
        list: bool,
        /// With --list, print each function one step from an effect
        /// under its file, where the list alone gives their count.
        #[arg(long, requires = "list")]
        steps: bool,
    },
    /// Hold a window showing the page in FILE until it is closed.
    /// `ris map` starts it and leaves it running, so it is not listed
    /// in help. The person's: a seat never opens a window. Only in a
    /// ris built with the `window` feature. It has no `--json` data:
    /// its one line of output says the page is shown, or why not, and
    /// it ends with the window.
    #[command(hide = true)]
    Window { file: PathBuf },
    /// Where each seat is: role, worktree, branch, claim, commits ahead
    /// of and behind the phase branch, uncommitted changes.
    Status,
    /// Scan the files git tracks or would pick up (or the given paths,
    /// tracked or not) as `ris merge` scans a commit: exit 2 on a hit,
    /// giving the place and never the text. Scanning no files is an
    /// error, not a clean result.
    Scan { paths: Vec<String> },
    /// Verify the chain and print the head.
    Verify,
    /// Print the JSON Schema of the `--json` contract: the envelope,
    /// the error, and every command's data. Not listed in help, which
    /// must fit one screen: `docs/json.md` documents it for the clients
    /// that validate against it.
    #[command(hide = true)]
    Schema,
    /// Build the last merged commit (the last build that passed every
    /// check) and install it where `[install]` in config.toml says. Also
    /// done on the person's next command after a merge, so not listed
    /// in help. The person's.
    #[command(hide = true)]
    Install,
    /// Import items, standing decisions and open questions from a TOML
    /// file into the open phase. The whole file is validated first; see `ris import
    /// --help` and the onboarding skill for the format. Not listed in
    /// help, which must fit one screen: it is run once, when a project
    /// is onboarded, and the onboarding skill and the rules describe it.
    #[command(hide = true)]
    Import {
        file: PathBuf,
        /// Validate and report, writing nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Write each closed phase's events to <dir>/P-n.jsonl, scanned
    /// first. Nothing is exported unless you run this. Not listed in
    /// help.
    #[command(hide = true)]
    Export { dir: PathBuf },
    /// Dump the log as JSON lines, from a sequence number. Not listed
    /// in help: `ris watch` serves clients.
    #[command(hide = true)]
    Log {
        #[arg(long, default_value_t = 1)]
        from: u64,
    },
    /// Follow the log: wait for new events and print each as a JSON
    /// line as it is appended, verified against the chain. For a GUI or
    /// daemon; runs until stopped.
    Watch {
        /// Start from this sequence number instead of the next event.
        #[arg(long)]
        from: Option<u64>,
        /// Exit after the first batch of events.
        #[arg(long)]
        once: bool,
        /// The longest it goes without looking at the log's head, in
        /// milliseconds; a change to the log wakes it sooner.
        #[arg(long, default_value_t = 200)]
        interval_ms: u64,
    },
}

#[derive(Subcommand)]
enum PhaseCmd {
    /// Open the next phase. The items tagged for it are in it, and are
    /// listed.
    Open {
        goal: String,
        /// Move the items tagged for this phase on to the one after it
        /// instead, so this phase opens with none of them.
        #[arg(long)]
        move_on: bool,
        /// Create the phase's branch under this name instead of
        /// phase/P-n, where the project's convention needs another.
        #[arg(long, value_name = "NAME")]
        branch: Option<String>,
    },
    /// The review step before closing, the person's: the phase's state,
    /// a walk of the open decisions as `ris decide` gives it, and the
    /// change set ranked by risk; then the review is recorded at the
    /// tip of the phase's work. Run at any point while the phase is
    /// open, it covers what has merged so far.
    Review,
    /// Close the open phase. Its items that have not merged lose their
    /// tag: they are in the backlog until tagged again. Refused unless
    /// the phase was reviewed at the tip of its work, and unless an
    /// auditor did each review the configuration's reviews line asks
    /// for over the phase or the close skips it. Where the closing
    /// merge is left to the git server (merge_on_close = false), also
    /// refused until the phase's work is on the local main line: push
    /// the branch, have it merged, pull, then close.
    Close {
        /// Close without a review standing at the tip.
        #[arg(long)]
        unreviewed: bool,
        /// The commit on the main line that carries the phase's work,
        /// for a merge made on the git server that the close does not
        /// recognise (one resolved by hand there).
        #[arg(long, value_name = "COMMIT")]
        merged_at: Option<String>,
        /// Close without an auditor's code review of the phase.
        #[arg(long)]
        skip_code_review: bool,
        /// Close without an auditor's simplify pass over the phase.
        #[arg(long)]
        skip_simplify: bool,
        /// Close without an auditor's security review of the phase.
        #[arg(long)]
        skip_security_review: bool,
        /// Close without the auditor's spot check.
        #[arg(long)]
        skip_spot_check: bool,
        /// Close without the three reviews and the spot check. The checks still run, and
        /// your own review is still asked for.
        #[arg(long)]
        skip_reviews: bool,
    },
    /// Record when a closed phase's work was pushed, for a project whose
    /// pushes git does not show ([push] in the configuration reads
    /// them). Once for a phase; the person's or the advisor's.
    Pushed {
        phase: PhaseId,
        /// When, as 2026-12-17T10:00:00Z or with an offset; now if not
        /// given.
        #[arg(long, value_name = "TIME")]
        at: Option<String>,
    },
}

/// What `ris map` reads: a phase, or a git range.
#[derive(Clone, Debug)]
enum MapTarget {
    Phase(PhaseId),
    Range(String),
}

impl std::str::FromStr for MapTarget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.contains("..") {
            return Ok(Self::Range(s.to_owned()));
        }
        s.parse::<PhaseId>()
            .map(Self::Phase)
            .map_err(|_| format!("`{s}` is neither a phase (P-n) nor a git range (A..B or A...B)"))
    }
}

/// A phase tag as it is typed: `P-n`, or `none`.
#[derive(Clone, Copy)]
struct PhaseTag(Option<PhaseId>);

impl std::str::FromStr for PhaseTag {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.eq_ignore_ascii_case("none") {
            return Ok(Self(None));
        }
        s.parse::<PhaseId>()
            .map(|p| Self(Some(p)))
            .map_err(|_| format!("`{s}` is not a phase: use P-n, or `none` for no phase"))
    }
}

#[derive(Subcommand)]
enum CheckpointCmd {
    /// Put the work of the item's checkpoint in the worktree you run
    /// this in, uncommitted, with that of the earlier checkpoint it
    /// keeps, and record that the worktree holds it, so that a later
    /// checkpoint of your work does not bring it in a second time. Run
    /// it again after putting right the conflicts it reports. The
    /// holder's only.
    Take { item: ItemId },
}

#[derive(Subcommand)]
enum ItemCmd {
    Add(ItemAdd),
    /// Replace an item nobody has started with another (the person's
    /// only). Final; what depended on it waits on the replacement.
    Supersede {
        item: ItemId,
        #[arg(long)]
        by: ItemId,
    },
    /// Take items that will not be built out of the work for good, with
    /// nothing to replace them (the person's only). Each must be
    /// unmerged, with no merge of it under way; a seat's claim of one
    /// ends with it, and the seat is told by a handoff. An item still in
    /// the work that waits on one is retired with it in the same
    /// command, or the retirement is refused. Final.
    Retire {
        #[arg(required = true)]
        items: Vec<ItemId>,
        /// Why they will not be built; one reason covers every item
        /// named.
        #[arg(long)]
        reason: String,
        /// The kind of reason they leave the work for, recorded beside
        /// the reason so that `ris metrics` counts retirements by it:
        /// `built` (merged work already does it), `duplicate` (another
        /// item asks for the same) or `unwanted` (no longer wanted).
        /// With none, the kind the seats that asked for the retirement
        /// gave is recorded.
        #[arg(long, value_enum)]
        kind: Option<RetiredAs>,
    },
    /// Ask the person to retire an item in which there is nothing left
    /// to build, where merged work already does what it asks: an item
    /// not finished, unclaimed or held by you. It is set aside, so no
    /// seat claims it, until the person answers: `ris item retire`
    /// closes the request, and `--refuse` (the person's only) returns
    /// the item to ready and sends the reason to the seat that asked. A
    /// writing seat's or an auditor's; never a decision.
    RetireRequest {
        item: ItemId,
        /// Why: the merged commit or item that leaves nothing to build;
        /// with --refuse, what is left to build.
        #[arg(long)]
        reason: String,
        /// The kind of reason the item leaves the work for, recorded
        /// beside the reason so that `ris metrics` counts retirements
        /// by it: `built` (merged work already does it), `duplicate`
        /// (another item asks for the same) or `unwanted` (no longer
        /// wanted).
        #[arg(long, value_enum, conflicts_with = "refuse")]
        kind: Option<RetiredAs>,
        /// Refuse the open request (the person's only).
        #[arg(long)]
        refuse: bool,
    },
    /// Bring an item nobody has started from the backlog into the open
    /// phase, so a seat may claim it (the person's only).
    BringIn {
        item: ItemId,
    },
    /// The item that last changed a line of a file, as this checkout's
    /// history has it: the item whose merged commit last changed the
    /// line, or the item a commit's `Item:` trailer cites. For citing
    /// the work an item corrects (`ris item add --reworks`).
    Changed {
        /// The file and the line, as `<path>:<line>`, the path relative
        /// to the current directory.
        at: String,
    },
    /// Tag an item nobody has started for a phase: the open one, a
    /// later one by its number (it has the item when it opens), or
    /// `none` for the backlog. The person's and the advisor's; a move
    /// into or out of the open phase is the person's only.
    Phase {
        item: ItemId,
        /// `P-n`, or `none`.
        phase: PhaseTag,
    },
    /// Record that an item waits on others, found after it was added:
    /// `ris ready` leaves it out, and a claim of it is refused, until
    /// each has merged. For an item that is ready, claimed or set
    /// aside; a seat that holds it releases it after (`ris release`).
    /// Refused where the item would then wait on itself.
    Depend {
        item: ItemId,
        /// An item it cannot start before. Repeatable.
        #[arg(long, required = true)]
        on: Vec<ItemId>,
    },
}

#[derive(Subcommand)]
enum ActionCmd {
    /// Raise something only the person can do, linked to the items it
    /// blocks (they wait) or informs (they proceed). The person's only:
    /// a blocked agent raises an item or a decision instead.
    Raise {
        /// What to do, in a sentence.
        what: String,
        /// How to tell it is done.
        #[arg(long)]
        done_when: String,
        /// An item that waits for it. Repeatable.
        #[arg(long = "blocks")]
        blocks: Vec<ItemId>,
        /// An item that proceeds and is shaped by it. Repeatable.
        #[arg(long = "informs")]
        informs: Vec<ItemId>,
        /// A shell command that passes once it is done; the person's
        /// inbox, summary and up run it and close the action. The person's only.
        #[arg(long)]
        check: Option<String>,
    },
    /// Give an open action a check: a shell command that passes once it
    /// is done. The person's only.
    Check {
        action: ris_core::ids::ActionId,
        #[arg(long)]
        command: String,
    },
    /// Record a person action done, with evidence or a reason. The
    /// person's only.
    Done {
        action: ris_core::ids::ActionId,
        /// A file to attach as evidence. Repeatable.
        #[arg(long = "evidence")]
        evidence: Vec<PathBuf>,
        /// Why it counts as done: what happened, in a sentence.
        #[arg(long)]
        reason: Option<String>,
    },
}

#[derive(Subcommand)]
enum SeatCmd {
    /// Add a seat: a durable pseudonym, never a real person's name. Its
    /// binding gives its runner, `claude` where none is given. The
    /// person's only.
    Add {
        name: String,
        #[arg(long, value_parser = ["lead", "builder", "auditor", "advisor"])]
        role: String,
        /// The agent tool that runs it, by its runner adapter's name:
        /// claude (Claude Code) or codex (the OpenAI agent CLI).
        #[arg(long)]
        runner: Option<String>,
        /// The model that tool is asked for, in the tool's own naming;
        /// without one, the tool's default.
        #[arg(long)]
        model: Option<String>,
        /// The reasoning level it runs at, in the tool's own naming (for
        /// claude: low, medium, high, xhigh or max); without one, medium.
        #[arg(long)]
        reasoning: Option<String>,
        /// Whether its tool loads your own setup for that tool (your
        /// settings, plugins, hooks, MCP servers and skills); without
        /// it, as [runner] person_setup says, and loaded where that
        /// says nothing.
        #[arg(long, value_name = "true|false")]
        person_setup: Option<bool>,
    },
    /// Set the runner, the model, the reasoning level or whether it
    /// loads your own setup, in a seat's binding in
    /// .osiris/config.toml, changing that seat's lines alone. The
    /// person's only.
    Set {
        seat: String,
        /// The agent tool that runs it, by its runner adapter's name.
        #[arg(long)]
        runner: Option<String>,
        /// The model that tool is asked for, in the tool's own naming.
        #[arg(long, conflicts_with = "default_model")]
        model: Option<String>,
        /// Take the model out, so the seat runs on the tool's default.
        #[arg(long)]
        default_model: bool,
        /// The reasoning level it runs at, in the tool's own naming.
        #[arg(long)]
        reasoning: Option<String>,
        /// Whether its tool loads your own setup for that tool.
        #[arg(long, value_name = "true|false")]
        person_setup: Option<bool>,
        #[command(flatten)]
        lists: ListFlags,
        /// Have the seat finish what it holds and take nothing new once
        /// a usage window reaches a share, until that window resets: the
        /// window by its tool's name, as `ris status` shows it, and the
        /// share as a percentage (five_hour=90%). Repeatable.
        #[arg(long = "hold-back", value_name = "WINDOW=N%", value_parser = ris::hold_back::threshold_arg)]
        hold_back: Vec<(String, ris::hold_back::Percent)>,
        /// Take a window's threshold out. Repeatable.
        #[arg(long = "clear-hold-back", value_name = "WINDOW")]
        clear_hold_back: Vec<String>,
    },
    /// Add entries to, or take them from, the project-wide allow lists
    /// in [runner.allow]: read, which every seat may use, and write,
    /// which every writing seat may use. The person's only.
    Allow {
        #[command(flatten)]
        lists: ListFlags,
    },
    /// Write the default runner (the first runner ris knows) into every
    /// seat's binding that gives no runner, which is how such a binding
    /// is read; no other line changes. The person's only.
    NameRunners,
    /// Start a seat's agent unattended through the runner, in its own
    /// directory, and wait for it to stop: one run. The supervisor runs
    /// it to start a seat. The person's only.
    Start {
        seat: String,
        /// Copy the agent's output to its log only, not to the screen.
        #[arg(long)]
        quiet: bool,
        /// Carry on from a run an older ris was watching when it met an
        /// event of a kind it did not know and handed its process over
        /// (`ris::newer`): record the run's stop where that ris could
        /// not. Given by that ris, never by hand.
        #[arg(long, hide = true)]
        after_run: bool,
        /// With `--after-run`: the exit status the older ris saw the
        /// run end with; none where a signal ended it.
        #[arg(
            long,
            hide = true,
            requires = "after_run",
            allow_negative_numbers = true
        )]
        status: Option<i32>,
        /// Record on the run's start that the supervisor started it
        /// because the time the seat's previous stop recorded for its
        /// usage limit to reset had come. Given by the supervisor, never
        /// by hand.
        #[arg(long, hide = true, conflicts_with = "after_run")]
        at_reset: bool,
    },
    /// Record that a seat's agent stopped when its process is gone
    /// without ris seeing it end.
    Stopped { seat: String },
    /// Pause a seat, or every seat: each finishes what it holds and
    /// takes nothing new until resumed. The person's only.
    Pause(SeatSet),
    /// Resume a paused seat, or every seat.
    Resume(SeatSet),
    /// Report a fault in your seat's setup: a path your sandbox will not
    /// let you write, a host you cannot reach, a command you may not
    /// run. Shown by `ris status` until your seat's next run; not a
    /// decision. An agent's only.
    Fault {
        /// What is missing, and the command or path that needed it.
        what: String,
        /// The item you hold and were working when you met the fault;
        /// give it whenever you hold one. Once it merges, the fault no
        /// longer keeps your seat from being started again.
        #[arg(long)]
        about: Option<ItemId>,
    },
    /// Answer an agent tool's hook: read one tool call as JSON from
    /// standard input and refuse it when it is outside the limits. Run
    /// by the agent tool of a seat it has no list of allowed commands
    /// for, never by hand.
    Hook {
        /// The seat's limits, as `ris seat start` wrote them.
        limits: String,
    },
}

/// Entries added to and taken from a read list and a write list, each in
/// the syntax `[runner.allow]` takes: `Bash(command *)` for a command, a
/// tool's name alone for a tool.
#[derive(Args)]
struct ListFlags {
    /// Add an entry to the read list. Repeatable.
    #[arg(long = "add-read", value_name = "ENTRY")]
    add_read: Vec<String>,
    /// Take an entry from the read list. Repeatable.
    #[arg(long = "remove-read", value_name = "ENTRY")]
    remove_read: Vec<String>,
    /// Add an entry to the write list. Repeatable.
    #[arg(long = "add-write", value_name = "ENTRY")]
    add_write: Vec<String>,
    /// Take an entry from the write list. Repeatable.
    #[arg(long = "remove-write", value_name = "ENTRY")]
    remove_write: Vec<String>,
}

impl ListFlags {
    /// The changes to the read list and to the write list.
    fn changes(&self) -> (ris::config::ListChange<'_>, ris::config::ListChange<'_>) {
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        (
            ris::config::ListChange {
                add: refs(&self.add_read),
                remove: refs(&self.remove_read),
            },
            ris::config::ListChange {
                add: refs(&self.add_write),
                remove: refs(&self.remove_write),
            },
        )
    }
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct SeatSet {
    /// The seat, by name.
    seat: Option<String>,
    /// Every seat in .osiris/config.toml.
    #[arg(long)]
    all: bool,
}

#[derive(Args)]
struct ItemAdd {
    goal: String,
    /// A check from .osiris/checks.toml the item must pass. Repeatable;
    /// with none named, every declared check.
    #[arg(long = "check")]
    checks: Vec<String>,
    /// No checks: the item is done on attached evidence
    /// (`ris done --evidence`), for work a check cannot judge.
    #[arg(long, conflicts_with = "checks")]
    no_checks: bool,
    /// An item this one cannot start before. Repeatable.
    #[arg(long = "depends")]
    depends_on: Vec<ItemId>,
    /// A decision this item carries out. Repeatable. Take the
    /// decision's follow-up first (`ris decision follow D-n`).
    #[arg(long = "carries")]
    carries: Vec<DecisionId>,
    /// The merged item whose work this one corrects: for an item raised
    /// to fix merged work, from a finding or found in old code (`ris
    /// item changed` gives the item that last changed a line). It holds
    /// nothing back. An item whose goal cites a finding about an item
    /// that has merged is refused without this or --no-rework.
    #[arg(long)]
    reworks: Option<ItemId>,
    /// The goal cites a finding about an item that has merged, and this
    /// item does not correct that item's work. The item is then for none
    /// of the findings its goal cites: it cites them only as examples or
    /// as what it was read against.
    #[arg(long, conflicts_with = "reworks")]
    no_rework: bool,
    /// The goal cites a finding that another item is already for, and
    /// this one is meant as a further item for it, asking for what that
    /// one does not. An add citing such a finding is refused without
    /// this or --no-rework.
    #[arg(long, conflicts_with = "no_rework")]
    further: bool,
    /// The phase to tag it for: the open one, a later one by its
    /// number (the person's and the advisor's to name), or `none` for
    /// the backlog. Without this, the open phase; none when no phase
    /// is open.
    #[arg(long)]
    phase: Option<PhaseTag>,
}

#[derive(Subcommand)]
enum DecisionCmd {
    Raise(DecisionRaise),
    /// Attach the full case to an open decision, for `ris eli5`: what it
    /// is about, pros and cons per option, and why the recommendation
    /// holds. Its raiser or the person; again to replace it.
    Explain(DecisionExplain),
    /// Send an open decision back to the seat that raised it, as
    /// unclear, with a line saying what is unclear: it leaves your
    /// queue, the item it set aside stays aside, and its raiser writes
    /// it again (`ris decision rewrite`). The person's.
    SendBack {
        decision: DecisionId,
        /// Why it goes back: what is unclear, in your words.
        #[arg(long)]
        reason: String,
    },
    /// Write a decision the person sent back to you again, in its
    /// place: its question, its options and recommendation, and its
    /// case, as `ris decision raise` and `ris decision explain` take
    /// them. It keeps its number and is back in the person's queue; the
    /// earlier wording stays in the log. Its raiser's only.
    Rewrite(DecisionRewrite),
    /// Record your reading of a queued decision, with its case, against
    /// the points of `ris skill osiris-decide` that only a reader
    /// checks: passed, or with --fails the points it fails, which go to
    /// its raiser as a finding. An auditor's; again once its raiser has
    /// replaced the case.
    Read(DecisionRead),
    /// The follow-up queue: substantive decisions taken with nothing
    /// recorded as following from them, oldest first, each with its
    /// question, its answer and who is following it up.
    FollowUps,
    /// Take a decision's follow-up, before adding the items that carry
    /// it out (`ris item add --carries D-n`): no one else takes it
    /// while you hold it.
    Follow {
        decision: DecisionId,
    },
    /// Give a follow-up you hold back to the queue.
    Unfollow {
        decision: DecisionId,
    },
    /// Record what follows from a taken decision: the items that carry
    /// it out, or that none is needed and why.
    Followed(DecisionFollowed),
}

#[derive(Args)]
struct DecisionFollowed {
    decision: DecisionId,
    /// An item that carries the decision out. Repeatable.
    #[arg(long = "item", required_unless_present = "none")]
    items: Vec<ItemId>,
    /// Nothing is to be queued for it; `--reason` says why.
    #[arg(long, conflicts_with = "items", requires = "reason")]
    none: bool,
    /// Why nothing is to be queued for it, in one line.
    #[arg(long, conflicts_with = "items")]
    reason: Option<String>,
}

#[derive(Args)]
struct DecisionRead {
    decision: DecisionId,
    /// A point the decision fails, by its name, as in `--fails
    /// one-thing`; a word that is no point's name is refused with every
    /// name and what it says. Repeatable. With none, the decision
    /// passed.
    #[arg(long = "fails", value_name = "POINT", requires = "finding")]
    fails: Vec<ris_core::standard::ReaderPoint>,
    /// What its raiser is to change, in your words: sent to them with
    /// the points it fails.
    #[arg(long, requires = "fails")]
    finding: Option<String>,
}

#[derive(Args)]
struct DecisionExplain {
    decision: DecisionId,
    #[command(flatten)]
    case: DecisionCase,
}

#[derive(Args)]
struct DecisionRewrite {
    decision: DecisionId,
    #[command(flatten)]
    wording: DecisionWording,
    #[command(flatten)]
    case: DecisionCase,
}

/// A decision's question, options and recommendation, as `ris decision
/// raise` and `ris decision rewrite` take them.
#[derive(Args)]
struct DecisionWording {
    #[arg(long)]
    question: String,
    /// An option. Give at least two.
    #[arg(long = "option", required = true)]
    options: Vec<String>,
    /// The recommended option's number.
    #[arg(long, default_value_t = 0)]
    recommend: usize,
}

/// A decision's case, as `ris decision explain` and `ris decision
/// rewrite` take it.
#[derive(Args)]
struct DecisionCase {
    /// What is being decided and what it touches, in plain words.
    #[arg(long)]
    summary: String,
    /// A point for an option, as "<option number>: <text>". Repeatable.
    #[arg(long = "pro")]
    pros: Vec<String>,
    /// A point against an option, as "<option number>: <text>". Repeatable.
    #[arg(long = "con")]
    cons: Vec<String>,
    /// Why the recommended option is the recommendation.
    #[arg(long)]
    reason: String,
    /// A fact the case rests on and how it was checked, as "<the fact> |
    /// <check>", the check one of: a line of the code as `path:line`, on
    /// the branch merges land on; `event <n>`, an event of the log; an
    /// id (`I-7`, `D-4`, `M-12`, or `E-` and at least eight characters
    /// of a hash); or `ran <command>`. ris looks up what the check cites
    /// and refuses one it cannot find. Repeatable.
    #[arg(long = "fact", value_name = "FACT | CHECK")]
    facts: Vec<String>,
    /// A fact the case rests on that could not be checked, as "<the
    /// fact> | <why not>". `ris eli5` marks it. Repeatable.
    #[arg(long = "unchecked", value_name = "FACT | WHY")]
    unchecked: Vec<String>,
    /// The case rests on no fact, and why. A case a seat writes gives
    /// this, or at least one --fact or --unchecked.
    #[arg(long = "no-facts", value_name = "WHY", conflicts_with_all = ["facts", "unchecked"])]
    no_facts: Option<String>,
}

#[derive(Args)]
struct DecisionRaise {
    #[command(flatten)]
    wording: DecisionWording,
    /// The item this is about.
    #[arg(long)]
    about: Option<ItemId>,
    /// Expensive to reverse: queue it for the person.
    #[arg(long)]
    substantive: bool,
    /// Why the recommendation holds. Required for a mechanical decision.
    #[arg(long, default_value = "")]
    reason: String,
}

#[derive(Clone, Copy, ValueEnum)]
enum Level {
    Low,
    Medium,
    High,
}

impl From<Level> for ris_core::primitives::RiskLevel {
    fn from(l: Level) -> Self {
        match l {
            Level::Low => Self::Low,
            Level::Medium => Self::Medium,
            Level::High => Self::High,
        }
    }
}

/// A kind of review an auditor does over a phase.
#[derive(Clone, Copy, ValueEnum)]
enum ReviewOf {
    Code,
    Simplify,
    Security,
    SpotCheck,
}

impl From<ReviewOf> for ris_core::primitives::ReviewKind {
    fn from(k: ReviewOf) -> Self {
        match k {
            ReviewOf::Code => Self::Code,
            ReviewOf::Simplify => Self::Simplify,
            ReviewOf::Security => Self::Security,
            ReviewOf::SpotCheck => Self::SpotCheck,
        }
    }
}

/// Why an item leaves the work unbuilt.
#[derive(Clone, Copy, ValueEnum)]
enum RetiredAs {
    Built,
    Duplicate,
    Unwanted,
}

impl From<RetiredAs> for ris_core::primitives::RetireKind {
    fn from(k: RetiredAs) -> Self {
        match k {
            RetiredAs::Built => Self::Built,
            RetiredAs::Duplicate => Self::Duplicate,
            RetiredAs::Unwanted => Self::Unwanted,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Kind {
    Handoff,
    InterfaceChanged,
    Question,
    Finding,
}

impl From<Kind> for MessageKind {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Handoff => MessageKind::Handoff,
            Kind::InterfaceChanged => MessageKind::InterfaceChanged,
            Kind::Question => MessageKind::Question,
            Kind::Finding => MessageKind::Finding,
        }
    }
}

/// Print a line to stdout. A reader that has gone (`ris log | head`)
/// ends the program quietly rather than with a panic.
fn emit(line: &str) {
    use std::io::Write;
    // Mutable by interface: `std::io::Write` writes and flushes through
    // `&mut self`.
    let mut out = std::io::stdout().lock();
    if let Err(e) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("ris: writing output: {e}");
        std::process::exit(1);
    }
}

/// A failure in the `--json` envelope: its kind, the message, the next
/// step when there is one, and the details a client can act on.
fn error_envelope(e: &CliError) -> serde_json::Value {
    let text = e.to_string();
    let (next, message): (Vec<&str>, Vec<&str>) =
        text.lines()
            .partition_map(|line| match line.trim_start().strip_prefix("next:") {
                Some(n) => Either::Left(n.trim()),
                None => Either::Right(line),
            });

    // The text holds a next step that was added to the error; its kind
    // and its details are those of the error it was added to.
    let e = e.cause();
    let base = schema::Error {
        kind: e.kind(),
        message: message.join("\n"),
        next: (!next.is_empty()).then(|| next.join("; ")),
        refusal: None,
        scanned: None,
        hits: None,
        item: None,
        stage: None,
        failed: None,
        seat: None,
        role: None,
    };
    let error = match e {
        CliError::Refused(r) => schema::Error {
            next: Some(r.next_step()),
            refusal: Some(r.clone()),
            ..base
        },
        CliError::Leak { what, hits } => schema::Error {
            scanned: Some(what.to_string()),
            hits: Some(
                hits.iter()
                    .map(|h| schema::Hit {
                        file: h.file.clone(),
                        line: h.line,
                        category: h.category.description().to_owned(),
                    })
                    .collect(),
            ),
            ..base
        },
        CliError::ChecksFailed {
            item,
            stage,
            failed,
            ..
        } => schema::Error {
            item: Some(item.to_string()),
            stage: Some(ris::render::item_calls::became(*stage).to_owned()),
            failed: Some(
                failed
                    .iter()
                    .map(|(check, evidence)| schema::FailedCheck {
                        check: check.to_string(),
                        evidence: evidence.to_string(),
                    })
                    .collect(),
            ),
            ..base
        },
        CliError::RoleForbids { seat, role, .. } => schema::Error {
            seat: Some(seat.clone()),
            role: Some(*role),
            ..base
        },
        CliError::HeldBack { seat, .. } => schema::Error {
            seat: Some(seat.clone()),
            ..base
        },
        _ => base,
    };
    json!({ "format": render::JSON_FORMAT, "ok": false, "error": error })
}

fn main() -> ExitCode {
    // Mutable by interface: `clap::Command::try_get_matches_from_mut` and
    // `clap::Error::format` take the command through `&mut`.
    let mut command = command();
    let typed: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let matches = command
        .try_get_matches_from_mut(&typed)
        .unwrap_or_else(|e| {
            let args: Vec<String> = typed
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            match old_reason_spelling(&e, &args) {
                Some(line) => {
                    eprintln!("{line}");
                    std::process::exit(2)
                }
                None => e.exit(),
            }
        });
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.format(&mut command).exit());
    let styling = Styling::for_stdout(cli.json);
    let code = finish(
        &cli,
        styling,
        run(&cli, styling).map_err(|e| hand_over(&cli, e)),
    );
    if let Some(dir) = &cli.work_in {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        if let Err(e) = ris::work::ended(dir, code) {
            eprintln!("ris: recording the work's exit code: {e}");
        }
    }
    ExitCode::from(code)
}

/// A command that failed because the log holds an event a newer build
/// wrote, with what this one does not know in it, is handed over to the
/// installed program, which
/// runs it in this process's place (D-236, `ris::newer`); where it
/// cannot be, or is not because this process has appended (D-268), the
/// failure says why in plain words. Any other failure is returned as it
/// is.
fn hand_over(cli: &Cli, e: CliError) -> CliError {
    use std::os::unix::process::CommandExt;
    let Some(met) = e.newer_log() else {
        return e;
    };
    let (unknown, seq) = (met.unknown, met.seq);
    let args: Vec<std::ffi::OsString> = match met.own {
        Some(args) => args.iter().map(Into::into).collect(),
        None => std::env::args_os().skip(1).collect(),
    };
    let program = installed_program();
    let next = ris::newer::after_unknown(
        unknown,
        seq,
        met.recorded,
        cli.handed_over,
        program.as_deref(),
        &args,
    );
    match next {
        ris::newer::Next::HandOver {
            program,
            args: with,
        } => {
            use std::io::Write;
            let _ = std::io::stdout().flush();
            let _ = std::io::stderr().flush();
            // `exec` returns only when the program could not be run.
            let failed = std::process::Command::new(&program).args(&with).exec();
            CliError::Other(ris::newer::hand_over_failed(
                unknown,
                seq,
                &program,
                &failed.to_string(),
                &args,
            ))
        }
        ris::newer::Next::Say(text) => CliError::Other(text),
    }
}

/// The program a command is handed over to: the one `[install]` puts in
/// place where the project has it, otherwise the program at this one's
/// own path, which an install of a newer build replaces.
fn installed_program() -> Option<PathBuf> {
    let installed = std::env::current_dir()
        .ok()
        .and_then(|cwd| ris::project::Project::find(&cwd).ok())
        .and_then(|p| p.config.install.as_ref().map(|c| c.paths(&p.root).to));
    installed.or_else(|| std::env::current_exe().ok())
}

/// Print what a command gave, its output or its failure, and the exit
/// code it ends with.
fn finish(cli: &Cli, styling: Styling, ran: Result<Output, CliError>) -> u8 {
    let printed = printed(cli.json, &ran);
    printed.stdout.iter().for_each(|line| emit(line));
    if let Some(text) = printed.stderr {
        // Colour the leading "refused:" when styling is on.
        match text.strip_prefix("refused:") {
            Some(rest) if styling.on() => {
                eprintln!("{}{rest}", styling.failed("refused:"));
            }
            _ => eprintln!("{text}"),
        }
    }
    ran.err().map_or(0, |e| exit_code(&e))
}

/// What a command's result puts on each stream: the lines printed on
/// stdout, and the text printed on stderr where there is any.
#[derive(Debug, PartialEq)]
struct Printed {
    stdout: Vec<String>,
    stderr: Option<String>,
}

/// What `ran` prints, with `--json` where `json`: an output's text, or
/// its data as one envelope, or a stream's as one envelope a line; a
/// failure's text on stderr, or with `--json` its envelope on stdout,
/// so a client reads one stream while the exit status still says what
/// kind of failure it was.
fn printed(json: bool, ran: &Result<Output, CliError>) -> Printed {
    let stdout = match (ran, json) {
        (Ok(out), true) if out.stream => out
            .json
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| render::envelope(item).to_string())
            .collect(),
        (Ok(out), true) => {
            vec![serde_json::to_string_pretty(&render::envelope(&out.json)).unwrap()]
        }
        (Ok(out), false) if out.text.is_empty() => Vec::new(),
        (Ok(out), false) => vec![out.text.clone()],
        (Err(e), true) => vec![serde_json::to_string_pretty(&error_envelope(e)).unwrap()],
        (Err(_), false) => Vec::new(),
    };
    let stderr = match (ran, json) {
        (Err(e), false) => Some(e.to_string()),
        _ => None,
    };
    Printed { stdout, stderr }
}

/// The exit code of a command that failed with `e`: 2 where `ris`
/// refused it, 3 where a check failed, and 1 for any other failure.
fn exit_code(e: &CliError) -> u8 {
    match e.cause() {
        CliError::Refused(_)
        | CliError::Leak { .. }
        | CliError::RoleForbids { .. }
        | CliError::HeldBack { .. }
        | CliError::NoActor(_) => 2,
        CliError::ChecksFailed { .. } | CliError::CheckFailed { .. } => 3,
        _ => 1,
    }
}

/// The dispatch: find the project and who is asking, from the working
/// directory and the environment, and run the command as them, what it
/// prints in colour written with `styling`.
fn run(cli: &Cli, styling: Styling) -> Result<Output, CliError> {
    let cwd = std::env::current_dir()?;
    if let Some(out) = run_anywhere(&cli.command, &cwd) {
        return out;
    }
    let p = Project::find(&cwd)?;
    let actor = p.actor()?;
    run_as(cli, p, &actor, styling)
}

/// The command `cli` run by `actor` in `p`: refuse what the seat's role
/// rules out before anything else, and call the function named for the
/// command, handing `styling` to each that prints in colour.
fn run_as(cli: &Cli, p: Project, actor: &Actor, styling: Styling) -> Result<Output, CliError> {
    cmd::role::forbidden_by_role(&p, actor, &cli.command)?;
    if let Cmd::Window { file } = &cli.command {
        return cmd::map::window(actor, file);
    }
    if let Cmd::Ui { view, hold: true } = &cli.command {
        return cmd::ui::hold(&p, actor, window_view(view));
    }
    // D-48: the person's ris catches up with the last merge before it
    // does anything else. A seat's never does: it runs in a sandbox.
    if *actor == Actor::Person
        && !matches!(cli.command, Cmd::Install)
        && let Some(cfg) = &p.config.install
    {
        let closing = matches!(
            cli.command,
            Cmd::Phase {
                action: PhaseCmd::Close { .. }
            }
        );
        cmd::install::catch_up(&p, cfg, closing)?;
    }
    let (p, json) = (&p, cli.json);

    match &cli.command {
        Cmd::Init { .. } | Cmd::Schema | Cmd::Window { .. } => unreachable!(),
        Cmd::Skill { check, .. } => cmd::skill::install(p, actor, *check),

        Cmd::Rules {
            starter: Some(source),
            ..
        } => cmd::rules::starter(&p.root, actor, source),
        Cmd::Rules {
            render, to, check, ..
        } => {
            let (Some(source), Some(to)) = (render, to) else {
                unreachable!("without --render the rules are printed above")
            };
            if *check {
                cmd::rules::check(&p.root, source, to)
            } else {
                cmd::rules::render(&p.root, actor, source, to)
            }
        }
        Cmd::Worktree { seat } => cmd::setup::worktree(p, seat),
        Cmd::Up { seats, finish } => cmd::up::up(p, actor, seats, *finish),
        Cmd::Install => cmd::install::install(p, actor),
        Cmd::Down {
            seats,
            at_commit,
            now,
        } => cmd::up::down(p, actor, seats, cmd::up::stop_at(*at_commit, *now)),
        Cmd::Supervise { started, unknown } => {
            cmd::supervise::supervise(p, actor, cli.handed_over, *started, unknown)
        }
        Cmd::Logs { seat, follow } => match seat {
            Some(seat) => cmd::logs::logs(p, seat, *follow, json),
            None => cmd::logs::logs_all(p, *follow, json, styling),
        },
        Cmd::Seat { action } => seat(p, actor, json, action),
        Cmd::Phase { action } => phase(p, actor, json, action, styling),
        Cmd::Item { action } => item(p, actor, action),
        Cmd::Ready => Ok(render::ready(&p.load()?, actor, styling)),
        Cmd::Claim { item } => cmd::item::claim(p, actor, *item),
        Cmd::Release { item } => cmd::item::release(p, actor, *item),
        Cmd::Checkpoint {
            action: CheckpointCmd::Take { item },
        } => cmd::checkpoint::take(p, actor, *item),
        Cmd::Eli5 { decision } => cmd::decision::eli5(p, *decision, styling),
        Cmd::Decision { action } => match action {
            DecisionCmd::Explain(e) => cmd::decision::explain(p, actor, e),
            DecisionCmd::Raise(d) => cmd::decision::raise(p, actor, d),
            DecisionCmd::SendBack { decision, reason } => {
                cmd::decision::send_back(p, actor, *decision, reason)
            }
            DecisionCmd::Rewrite(r) => cmd::decision::rewrite(p, actor, r),
            DecisionCmd::Read(r) => cmd::decision::read(p, actor, r),
            DecisionCmd::FollowUps => cmd::decision::follow_ups(p),
            DecisionCmd::Follow { decision } => cmd::decision::follow(p, actor, *decision),
            DecisionCmd::Unfollow { decision } => cmd::decision::unfollow(p, actor, *decision),
            DecisionCmd::Followed(f) => cmd::decision::followed(p, actor, f),
        },
        Cmd::Decide {
            decision,
            choose,
            other,
            reason,
        } => match decision {
            Some(decision) => {
                cmd::decision::decide(p, actor, *decision, *choose, other.as_deref(), reason)
            }
            None => cmd::decision::queue(p, actor, json, styling),
        },
        // Done and merge hand the item over and return; the worker started
        // for it does the work here (`ris::work`).
        Cmd::Done { item, .. } if cli.work_in.is_none() => cmd::work::hand_over(p, actor, *item),
        Cmd::Merge { item, .. } if cli.work_in.is_none() => {
            cmd::work::request_merge(p, actor, *item)
        }
        Cmd::Done { item, evidence } => {
            cmd::work::begun(p, actor, *item, ris::work::Kind::Done)?;
            cmd::check::carry(p, actor, *item, evidence, styling)
        }
        Cmd::Merge { item, commit } => {
            cmd::work::begun(p, actor, *item, ris::work::Kind::Merge)?;
            let none = ris::project::Appended::none();
            cmd::merge::merge(p, &none, *item, commit.as_deref(), None, styling)
        }
        Cmd::Check { names } => cmd::check::check(p, names, styling),
        Cmd::Tool { name: None, .. } => cmd::tool::list(p),
        Cmd::Tool {
            name: Some(name),
            args,
        } => cmd::tool::run(p, actor, name, args),
        Cmd::AfterMerge { unrun_only } => cmd::check::after_merge(
            p,
            actor,
            if *unrun_only {
                ris::after_merge::Again::No
            } else {
                ris::after_merge::Again::Failed
            },
        ),
        Cmd::Audit {
            spot_check: true, ..
        } => cmd::audit::pick(p, actor),
        Cmd::Audit {
            finding: Some(goal),
            pick: Some(pick),
            place: Some(place),
            about,
            ..
        } => cmd::audit::finding(p, actor, *pick, *place, *about, goal),
        Cmd::Audit {
            review: Some(kind),
            raised,
            ..
        } => cmd::audit::review(p, actor, (*kind).into(), raised),
        Cmd::Audit {
            item: None,
            all,
            file: None,
            ..
        } => cmd::audit::queue(p, actor, *all, styling),
        Cmd::Audit {
            item: Some(item), ..
        } => cmd::audit::record(p, actor, *item),
        Cmd::Audit {
            file: Some(path),
            risk,
            reason,
            ..
        } => cmd::audit::risk(p, actor, path, risk.map(Into::into), reason.as_deref()),
        Cmd::Leap {
            answer: Some(goal),
            draw: Some(draw),
            place: Some(place),
            about,
            ..
        } => cmd::leap::answer(p, actor, *draw, *place, *about, goal),
        Cmd::Leap {
            nothing_wrong: true,
            draw: Some(draw),
            place: Some(place),
            ..
        } => cmd::leap::nothing_wrong(p, actor, *draw, *place),
        Cmd::Leap { count, list, .. } => {
            let terminal = std::io::IsTerminal::is_terminal(&std::io::stdout());
            let form = cmd::leap::form(actor, json, *list, terminal, cfg!(feature = "window"));
            cmd::leap::leap(p, actor, count.map(usize::from), form)
        }
        Cmd::Inbox { all } => cmd::message::inbox(p, actor, *all, styling),
        Cmd::Send {
            to,
            kind,
            about,
            body,
        } => cmd::message::send(p, actor, to, (*kind).into(), *about, body),
        Cmd::Show { id } => cmd::view::show(p, actor, id, styling),
        Cmd::Metrics { id } => cmd::view::metrics(p, id.as_deref()),
        Cmd::Action { action } => person_action(p, actor, action),
        Cmd::Summary { all } => cmd::view::summary(p, actor, *all, styling),
        Cmd::Ui { view, .. } => cmd::ui::ui(p, actor, window_view(view)),
        Cmd::Report => cmd::view::report(p, styling),
        Cmd::Map {
            phase,
            html,
            list,
            steps,
        } => cmd::map::map(
            p,
            actor,
            json,
            phase.as_ref(),
            html.as_deref(),
            *list,
            *steps,
        ),
        Cmd::Status => Ok(ris::status::render(p, &p.load()?)),
        Cmd::Scan { paths } => cmd::check::scan(p, paths),
        Cmd::Import { file, dry_run } => cmd::log::import(p, actor, file, *dry_run),
        Cmd::Export { dir } => cmd::log::export(p, dir),
        Cmd::Verify => cmd::log::verify(p),
        Cmd::Watch {
            from,
            once,
            interval_ms,
        } => cmd::log::watch(p, json, *from, *once, *interval_ms),
        Cmd::Log { from } => cmd::log::log(p, *from),
    }
}

/// The view `--view` gives; the argument's parser takes no other name.
fn window_view(name: &str) -> ris::ui::View {
    ris::ui::View::parse(name).expect("a view --view takes")
}

/// The commands that need no project, each run where it is asked for:
/// `ris init`, the rules printed, the schema, the skills, an agent tool's hook
/// answered, and the map of a git range in a directory that is not a
/// project. `None` for every other.
fn run_anywhere(command: &Cmd, cwd: &Path) -> Option<Result<Output, CliError>> {
    match command {
        Cmd::Init { local } => Some(cmd::setup::init(cwd, *local)),
        Cmd::Rules {
            render: None,
            starter: None,
            ..
        } => Some(Ok(cmd::rules::text())),
        Cmd::Map {
            phase: Some(MapTarget::Range(spec)),
            html,
            list,
            steps,
        } if matches!(Project::find(cwd), Err(CliError::NotAProject(_))) => Some(
            cmd::map::range_anywhere(cwd, spec, html.as_deref(), *list, *steps),
        ),
        Cmd::Schema => Some(Ok(cmd::setup::schema())),
        Cmd::Skill {
            name: None,
            install: false,
            ..
        } => Some(Ok(cmd::skill::list())),
        Cmd::Skill {
            name: Some(name), ..
        } => Some(cmd::skill::show(name)),
        Cmd::Seat {
            action: SeatCmd::Hook { limits },
        } => Some(Ok(cmd::hook::hook(limits))),
        _ => None,
    }
}

/// `ris seat <action>`.
fn seat(p: &Project, actor: &Actor, json: bool, action: &SeatCmd) -> Result<Output, CliError> {
    match action {
        SeatCmd::Add {
            name,
            role,
            runner,
            model,
            reasoning,
            person_setup,
        } => {
            let given = ris::config::Change {
                runner: runner.as_deref(),
                model: model.as_deref().map(Some),
                reasoning: reasoning.as_deref(),
                person_setup: *person_setup,
                ..ris::config::Change::default()
            };
            cmd::seat::add(p, actor, name, role, &given)
        }
        SeatCmd::Set {
            seat,
            runner,
            model,
            default_model,
            reasoning,
            person_setup,
            lists,
            hold_back,
            clear_hold_back,
        } => {
            let (read, write) = lists.changes();
            let change = ris::config::Change {
                runner: runner.as_deref(),
                model: match (model, default_model) {
                    (Some(m), _) => Some(Some(m.as_str())),
                    (None, true) => Some(None),
                    (None, false) => None,
                },
                reasoning: reasoning.as_deref(),
                person_setup: *person_setup,
                read,
                write,
                hold_back: hold_back.iter().map(|(w, s)| (w.as_str(), *s)).collect(),
                clear_hold_back: clear_hold_back.iter().map(String::as_str).collect(),
            };
            cmd::seat::set(p, actor, seat, &change)
        }
        SeatCmd::Allow { lists } => {
            let (read, write) = lists.changes();
            cmd::seat::allow(p, actor, &read, &write)
        }
        SeatCmd::NameRunners => cmd::seat::name_runners(p, actor),
        SeatCmd::Start {
            seat,
            quiet,
            after_run,
            status,
            at_reset,
        } => cmd::seat::start(
            p,
            actor,
            seat,
            *quiet || json,
            if *after_run {
                cmd::seat::Begin::AfterRun(*status)
            } else {
                cmd::seat::Begin::Run {
                    at_reset: *at_reset,
                }
            },
        ),
        SeatCmd::Stopped { seat } => cmd::seat::stopped(p, actor, seat),
        SeatCmd::Pause(set) => cmd::seat::set_paused(p, actor, set.seat.as_deref(), true),
        SeatCmd::Resume(set) => cmd::seat::set_paused(p, actor, set.seat.as_deref(), false),
        SeatCmd::Fault { what, about } => cmd::seat::fault(p, actor, what, *about),
        SeatCmd::Hook { .. } => unreachable!("the hook is answered above, with no project"),
    }
}

/// `ris phase <action>`.
fn phase(
    p: &Project,
    actor: &Actor,
    json: bool,
    action: &PhaseCmd,
    styling: Styling,
) -> Result<Output, CliError> {
    match action {
        PhaseCmd::Open {
            goal,
            move_on,
            branch,
        } => cmd::phase::open(p, actor, goal, *move_on, branch.as_deref()),
        PhaseCmd::Review => cmd::phase::review(p, actor, json, styling),
        PhaseCmd::Close {
            unreviewed,
            merged_at,
            skip_code_review,
            skip_simplify,
            skip_security_review,
            skip_spot_check,
            skip_reviews,
        } => {
            let skip = ris::reviews::skipped(
                *skip_reviews,
                [*skip_code_review, *skip_simplify, *skip_security_review],
            );
            cmd::phase::close(
                p,
                *unreviewed,
                &skip,
                *skip_reviews || *skip_spot_check,
                merged_at.as_deref(),
                styling,
            )
        }
        PhaseCmd::Pushed { phase, at } => cmd::phase::pushed(p, *phase, at.as_deref()),
    }
}

/// `ris item <action>`.
fn item(p: &Project, actor: &Actor, action: &ItemCmd) -> Result<Output, CliError> {
    match action {
        ItemCmd::Add(a) => cmd::item::add(p, actor, a),
        ItemCmd::Phase { item, phase } => cmd::item::tag(p, actor, *item, phase.0),
        ItemCmd::Supersede { item, by } => cmd::item::supersede(p, actor, *item, *by),
        ItemCmd::Retire {
            items,
            reason,
            kind,
        } => cmd::item::retire(p, actor, items, reason, kind.map(Into::into)),
        ItemCmd::RetireRequest {
            item,
            reason,
            kind,
            refuse,
        } => cmd::item::retire_request(p, actor, *item, reason, kind.map(Into::into), *refuse),
        ItemCmd::BringIn { item } => cmd::item::bring_in(p, actor, *item),
        ItemCmd::Changed { at } => cmd::item::changed(p, at),
        ItemCmd::Depend { item, on } => cmd::item::depend(p, actor, *item, on),
    }
}

/// `ris action <action>`.
fn person_action(p: &Project, actor: &Actor, action: &ActionCmd) -> Result<Output, CliError> {
    match action {
        ActionCmd::Raise {
            what,
            done_when,
            blocks,
            informs,
            check,
        } => cmd::action::raise(p, actor, what, done_when, blocks, informs, check.as_deref()),
        ActionCmd::Done {
            action,
            evidence,
            reason,
        } => cmd::action::done(p, actor, *action, evidence, reason.as_deref()),
        ActionCmd::Check { action, command } => cmd::action::check(p, actor, *action, command),
    }
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;

/// The committed schema, from the file the library's unit tests use too,
/// so that the commands' own functions' data is held to it here as
/// well. The program's tests hold command data alone, not pages.
#[cfg(test)]
#[path = "tests/page_schema.rs"]
#[allow(dead_code)]
mod page_schema;
