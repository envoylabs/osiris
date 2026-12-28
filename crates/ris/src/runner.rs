//! The runner: starts a seat's agent unattended, in the seat's own
//! directory, with its name set, and records when it starts and stops.
//!
//! What an unattended agent may do is drawn per role and rendered for
//! the agent tool (D-32): a built-in allowlist plus the project's own
//! check commands and whatever `[runner.allow]` adds; anything else is
//! refused rather than asked, since nobody is there to answer. The
//! tool's sandbox confines the shell to the seat's directory, plus the
//! two places `ris` and `git` must write from a worktree: the shared
//! `.osiris/` and the repository's git directory.
//!
//! What is here is the same for every agent tool: the prompt, the paths
//! a seat may and may never write, starting the program and keeping its
//! output. What differs by tool (its command line, its permissions and
//! sandbox in its own syntax, the rules files it loads, and how its
//! output is read) is its adapter's (`crate::adapter`, D-27).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use itertools::Itertools;

use crate::adapter::Adapter;
use crate::config::Role;

/// What the agent is told when it starts. Its rules arrive through its
/// rules file; this is only the loop for its role and when to stop.
pub fn prompt(seat: &str, role: Role) -> String {
    let common = format!(
        "You are the {role} seat {seat} in a project directed with osiris. \
         RIS_AGENT is set to {seat} and `ris` is on your PATH: run `ris ...` \
         as it is, never with RIS_AGENT or a path in front, since the allow \
         rules match `ris ...`. Your rules file has the rules; follow them. \
         Learn the state from `ris inbox`, `ris ready` and `ris report`, run \
         first, each as a command of its own and not joined to another with \
         `;`, `&&` or a pipe, and from no status document. "
    );
    let work = match role {
        Role::Lead | Role::Builder => {
            "Work the loop: read `ris inbox`, take the next item from `ris ready` \
             with `ris claim` (its output is your brief), do it, commit once with \
             the Item and Agent trailers, then run `ris done`, which hands the item \
             over: ris runs its checks and its merge with no agent running, and \
             your session ends there. ris starts you again if a check fails or \
             the merge is refused, with the failure first in your inbox, and when \
             there is more work. An item `ris inbox` says you hold, claimed or done and not \
             merged, is finished first, as its next line says, before you claim \
             another. When you start and between items, also read `ris decision \
             follow-ups`, and follow up each taken decision no seat is following \
             up, as the rules say: `ris decision follow`, add the items it needs \
             that ris does not hold yet with `ris item add --carries`, and record \
             them with `ris decision followed`. \
             Raise decisions and items as the rules say, and never \
             take a substantive decision: adding to a contract or format \
             (a new event, a new JSON key) is mechanical, while removing, \
             renaming or changing the meaning of what is there is \
             substantive. A substantive decision sets its item aside and \
             never stops you: take another item, and leave it for the \
             person's review. "
        }
        Role::Advisor => {
            "Work beside the person: read `ris summary` and `ris inbox`; add \
             what needs doing with `ris item add`, send what a seat should \
             know with `ris send`, and put judgements to the person with \
             `ris decision raise --substantive` and `ris decision explain`. \
             Read `ris decision follow-ups` too, and follow up each taken \
             decision no seat is following up, as the rules say. \
             Never claim, finish, merge or decide, and never write to the tree. "
        }
        Role::Auditor => {
            "Work through `ris audit`, the open phase's items, and review \
             no earlier phase's: for each item, read its diff and its \
             evidence against its goal, the decisions that touch it and the \
             rules; send each finding to its author with `ris send <seat> \
             --kind finding --about <item>`; then record the review with \
             `ris audit <item>`. Never write to the tree. "
        }
    };
    // A seat stops for want of work only on its queue's own word, read
    // from the command run alone.
    let out_of_work = match role {
        Role::Lead | Role::Builder => {
            "Stop for want of work only when `ris decision follow-ups` lists \
             nothing for you to take and `ris ready`, run as a command of \
             its own, says `nothing ready`; "
        }
        Role::Auditor => {
            "Stop for want of work only when `ris audit`, run as a command of \
             its own, lists nothing; "
        }
        Role::Advisor => {
            "Stop when there is nothing left for you, `ris decision follow-ups` \
             among it; "
        }
    };
    // What a seat does about a command refused as not allowed is the
    // hook's text, which the refusal itself carries.
    format!(
        "{common}{work}{out_of_work}stop too when a command is refused because \
         you are paused. A command may be refused as not allowed. {}",
        crate::hook::go_on(role)
    )
}

/// What a seat is told at its start when a rebase of `branch` onto
/// `onto` is unfinished in its worktree: a run that ended mid-rebase
/// left it, and finishing it is the seat's.
pub fn rebase_unfinished(branch: &str, onto: &str) -> String {
    format!(
        "Before anything else: a rebase of {branch} onto {onto} is unfinished \
         in your worktree, left by an earlier run. Finish it first: `git status` \
         shows where it stands; resolve what conflicts, then `git rebase \
         --continue`, and go on with the item it was for."
    )
}

/// The files that set an agent's limits, which it must never write:
/// the configuration (its allowlist, sandbox and denylist), the
/// checks, the tools (`crate::tools`: a seat that wrote them could run
/// any command as one), and every rules file an agent tool loads
/// (`crate::adapter::rules_files`), in the main checkout,
/// in the seat's own directory and inside `.osiris/`, whether or not it
/// exists, so a seat can neither edit the rules in force nor create a
/// file that would take precedence. Beside them, the worktree the
/// checks that run after merges run in (`crate::status::after_merge_dir`),
/// which the person's run checks out and builds in outside any sandbox:
/// a seat that wrote it could point its `.git` at a git directory of its
/// own, or leave a file in its build cache for the person's checks to
/// use. With it, the `.cargo` directory in `.osiris/`, a parent of that
/// worktree: cargo reads the configuration in every parent of where it
/// runs, and what it specifies it runs (see [`cargo_protected`]). And the
/// cargo home that run builds with (`crate::status::after_merge_cargo_home`),
/// as every build the person's process runs on its own does
/// (`crate::checks::persons_environment`), whose unpacked dependency
/// sources they compile and run the build scripts of. The store
/// and evidence beside them stay writable; the chain shows any
/// tampering with the store.
pub fn protected(root: &Path, rules: &Path, dir: &Path) -> Vec<PathBuf> {
    let osiris = root.join(crate::project::DIR);
    let rendered = [root, dir].into_iter().flat_map(|base| {
        crate::adapter::rules_files()
            .into_iter()
            .map(move |f| base.join(f))
    });
    [
        osiris.join(crate::config::CONFIG_FILE),
        osiris.join(crate::config::CHECKS_FILE),
        osiris.join(crate::tools::FILE),
        osiris.join(crate::project::RULES_FILE),
        rules.to_path_buf(),
        crate::status::after_merge_dir(root),
        crate::status::after_merge_cargo_home(root),
        osiris.join(".cargo"),
    ]
    .into_iter()
    .chain(rendered)
    .sorted()
    .dedup()
    .collect()
}

/// Where the lines a run prints go: each is kept in `log`, copied to
/// stdout unless `quiet`, and then given to `each_line`.
pub struct Outputs<'a> {
    pub log: &'a Path,
    pub quiet: bool,
    pub each_line: &'a dyn Fn(&str),
}

/// Run `program` with `args` in `dir` as `seat`, each line it prints
/// going where `out` says. The exit status, or `None` when it was ended
/// by a signal.
pub fn run(
    program: &str,
    args: &[String],
    dir: &Path,
    seat: &str,
    root: &Path,
    out: &Outputs,
) -> std::io::Result<Option<i32>> {
    crate::parent_dir::made(out.log)?;
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    let mut file = std::fs::File::create(out.log)?;
    let path = path_with_ris(std::env::current_exe().ok().as_deref());
    // Mutable by interface: `std::process::Child` gives up its output,
    // by `take`, and is waited on, by `wait`, through `&mut self`.
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env(crate::project::AGENT_VAR, seat)
        .env(crate::project::SEAT_MARK, seat)
        .env(crate::project::ROOT_VAR, root)
        .envs(path.map(|path| ("PATH", path)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let printed = child.stdout.take().expect("piped");
    let stdout = std::io::stdout();
    for line in BufReader::new(printed).lines() {
        let line = line?;
        writeln!(file, "{line}")?;
        if !out.quiet {
            // A closed reader of our output does not stop the agent.
            let _ = writeln!(stdout.lock(), "{line}");
        }
        (out.each_line)(&line);
    }
    Ok(child.wait()?.code())
}

/// The seat's PATH: the directory of the `ris` that started it, ahead
/// of the inherited PATH. A seat then runs the harness's own `ris` by
/// name, which the `Bash(ris *)` rule matches, rather than a binary it
/// may be rebuilding in its worktree. `None` when it cannot be formed.
fn path_with_ris(exe: Option<&Path>) -> Option<std::ffi::OsString> {
    let dir = exe?.parent()?.to_path_buf();
    let rest = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(&rest))).ok()
}

/// The lines of `text` from byte offset `from`, and the offset to read
/// from next. A run file is read while it is written, so a last line
/// with no newline may be only part of a write: it is left for the next
/// read unless `to_end` says the writer has finished.
pub fn lines_from(text: &str, from: usize, to_end: bool) -> (Vec<&str>, usize) {
    let rest = text.get(from..).unwrap_or("");
    let take = if to_end {
        rest.len()
    } else {
        rest.rfind('\n').map_or(0, |n| n + 1)
    };
    (rest[..take].lines().collect(), from + take)
}

/// The file of a seat's latest run in `runs` (`<seat>-<n>.jsonl`, the
/// highest `n`), or `None` when it has not run.
pub fn latest_run(runs: &Path, seat: &str) -> Option<PathBuf> {
    std::fs::read_dir(runs)
        .ok()?
        .flatten()
        .filter_map(|e| Some((run_number(&e.path(), seat)?, e.path())))
        .max()
        .map(|(_, path)| path)
}

/// The file in `runs` of the run of `seat` whose start the event at
/// sequence number `run` recorded (`<seat>-<n>.jsonl`).
pub fn run_file(runs: &Path, seat: &str, run: u64) -> PathBuf {
    runs.join(format!("{seat}-{run}.jsonl"))
}

/// The number in the name of `seat`'s run file `file`
/// (`<seat>-<n>.jsonl`): the sequence number of the event that recorded
/// the run's start. `None` for any other file.
pub fn run_number(file: &Path, seat: &str) -> Option<u64> {
    file.file_name()?
        .to_str()?
        .strip_prefix(&format!("{seat}-"))?
        .strip_suffix(".jsonl")?
        .parse()
        .ok()
}

/// What a run last did, from its output as `reads` reads it: the last
/// line of the last record with anything to read (a tool it ran, or
/// what it said), on one line and cut to `width` characters. `None`
/// before it has said anything. Only complete lines count: a running
/// seat's file may end in a record still being written, which would
/// show as it is.
pub fn last_activity(reads: &dyn Adapter, text: &str, width: usize) -> Option<String> {
    let (complete, _) = lines_from(text, 0, false);
    let shown = complete
        .into_iter()
        .rev()
        .find_map(|line| reads.render_line(line))?;
    Some(crate::graph::cut(last_shown_line(&shown)?, width))
}

/// The last line of a record as an adapter renders it that holds
/// anything but blanks, trimmed. `None` where every line is blank. Both
/// a running seat's last activity and a stopped seat's last line take
/// what the seat last did from here.
fn last_shown_line(shown: &str) -> Option<&str> {
    shown.lines().rev().map(str::trim).find(|l| !l.is_empty())
}

/// The last line of a run that stopped, as a stopped seat's line shows
/// it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct LastLine {
    /// The line, on one line and cut to the width of a running seat's
    /// last activity.
    pub text: String,
    /// Whether it is the seat's own words: the start of what it last
    /// said. Otherwise it is the last line of what it last did, a tool
    /// it ran, an error or a line not understood, as a running seat's
    /// last activity shows it.
    pub own_words: bool,
}

/// The last line of a run that stopped, from its output as `reads`
/// reads it, cut to `width` characters: the last record with anything
/// to read, leaving out the record that ends the run, which the stop's
/// reason already says. Where that record is what the seat said, the
/// first line of it, so that a closing message shows its start; where
/// it is anything else, its last line, as [`last_activity`] gives it.
/// `None` where the run said and did nothing.
pub fn last_line(reads: &dyn Adapter, text: &str, width: usize) -> Option<LastLine> {
    let (complete, _) = lines_from(text, 0, false);
    let first = |s: &str| s.lines().find(|l| !l.trim().is_empty()).map(str::to_owned);
    complete
        .into_iter()
        .rev()
        .find_map(|line| match reads.record(line) {
            crate::adapter::Record::End => None,
            crate::adapter::Record::Said(said) => first(&said).map(|t| (t, true)),
            crate::adapter::Record::Other => reads
                .render_line(line)
                .and_then(|shown| last_shown_line(&shown).map(str::to_owned))
                .map(|t| (t, false)),
        })
        .map(|(text, own_words)| LastLine {
            text: crate::graph::cut(text.trim(), width),
            own_words,
        })
}

/// The last of a run's own words, from its output as `reads` reads it:
/// the whole of the last record that is what the seat said, trimmed.
/// `None` where it said nothing.
pub fn last_said(reads: &dyn Adapter, text: &str) -> Option<String> {
    let (complete, _) = lines_from(text, 0, false);
    complete
        .into_iter()
        .rev()
        .find_map(|line| match reads.record(line) {
            crate::adapter::Record::Said(said) => {
                Some(said.trim().to_owned()).filter(|s| !s.is_empty())
            }
            _ => None,
        })
}

/// The line `ris logs` shows at the top of a run whose output gives the
/// model it used (`used`): that model, and beside it what the run was
/// started with where that differs (an alias of the tool's, or a model
/// the tool did not give) or was none. `asked` is the model the run's
/// record says it was started with, `Some(None)` for the tool's
/// default, and `None` when the record cannot be read, in which case
/// the model is given alone. `None` where the output gives no model.
pub fn model_line(used: Option<&str>, asked: Option<Option<&str>>) -> Option<String> {
    let used = used?;
    Some(match asked {
        Some(Some(a)) if a != used => format!("model: {used} (its binding asked for {a})"),
        Some(None) => format!("model: {used} (the tool's default: its binding gives none)"),
        _ => format!("model: {used}"),
    })
}

/// The line `ris logs` shows at the top of a run for what it loaded of
/// the person's own setup for its tool: the plugins and MCP servers its
/// output lists, or, for a tool whose output lists neither (`None`),
/// that it does not.
pub fn setup_line(setup: Option<&crate::adapter::Setup>) -> String {
    let listed = |names: &[String]| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    match setup {
        Some(s) => format!(
            "plugins: {}; MCP servers: {}",
            listed(&s.plugins),
            listed(&s.mcp_servers)
        ),
        None => "plugins and MCP servers: not listed in this tool's output".to_owned(),
    }
}

/// The lines `ris logs` shows at the top of a run that has stopped for
/// what it used, as the log records it: its size and length, then a
/// line for each model's tokens. A number the run's output did not give
/// is said to be not known.
pub fn usage_lines(used: &crate::status::RunUse) -> Vec<String> {
    let size = [
        Some(format!("{} messages", used.messages)),
        Some(format!("{} tool calls", used.tool_calls)),
        used.turns.map(|t| format!("{t} turns")),
        used.largest_prompt
            .map(|t| format!("largest prompt {t} tokens")),
        used.length_ms
            .map(|ms| format!("ran {}", crate::status::ago(ms / 1000))),
    ]
    .into_iter()
    .flatten()
    .join(", ");
    let partial = used.partial.then(|| {
        "  partial: the run ended with no closing report of its use, so its output tokens \
         and spend are not known"
            .to_owned()
    });
    std::iter::once(format!("used: {size}"))
        .chain(partial)
        .chain(used.models.iter().map(model_use_line))
        .collect()
}

/// One model's tokens in a run, on one line. A model whose name the text
/// checks refused is said to be left out, not to be not given.
fn model_use_line(m: &crate::status::ModelUse) -> String {
    let name = match (&m.model, m.left_out) {
        (Some(name), _) => name.as_str(),
        (None, true) => "model's name left out: the text checks refused it",
        (None, false) => "model not given",
    };
    format!("  {name}: {}", tokens_words(&m.tokens))
}

/// Tokens of each kind in words, a count that is not known said to be
/// not known, and reasoning output only where the tool reports it.
pub fn tokens_words(t: &ris_core::primitives::ModelTokens) -> String {
    [
        Some(format!("input {}", t.input)),
        Some(
            t.output
                .map_or_else(|| "output not known".to_owned(), |o| format!("output {o}")),
        ),
        Some(format!("cache read {}", t.cache_read)),
        Some(format!("cache write {}", t.cache_write)),
        t.reasoning_output.map(|r| format!("reasoning output {r}")),
        Some(t.spend_nano_usd.map_or_else(
            || "spend not known".to_owned(),
            |n| format!("spend ${:.4}", n as f64 / 1e9),
        )),
    ]
    .into_iter()
    .flatten()
    .join(", ")
}

/// The lines `ris logs` shows at the top of a run, from `lines`, the
/// run's next lines: the model the run used (`model_line`) and what it
/// loaded of the person's setup (`setup_line`), as its output gives
/// them. For a tool whose output gives them, nothing until it does; for
/// one whose output gives neither, the line that says so, once there
/// are lines. `asked` is as `model_line` takes it.
fn top_lines(reads: &dyn Adapter, lines: &[&str], asked: Option<Option<&str>>) -> Vec<String> {
    if lines.is_empty() {
        return Vec::new();
    }
    if !reads.names_model() && !reads.names_setup() {
        return vec![setup_line(None)];
    }
    let text = lines.join("\n");
    let model = model_line(reads.run_model(&text).as_deref(), asked);
    let setup = match reads.run_setup(&text) {
        Some(setup) => Some(setup_line(Some(&setup))),
        None if !reads.names_setup() && model.is_some() => Some(setup_line(None)),
        None => None,
    };
    model.into_iter().chain(setup).collect()
}

/// What `ris logs` shows of `lines`, the next lines of a run, read by
/// `reads`: each as the adapter renders it, after the lines for the top
/// of the run (`top_lines`) where these lines give them and `named` says
/// they have not been shown yet; and whether they have been once these
/// are. `asked` is as `model_line` takes it.
pub fn shown_lines(
    reads: &dyn Adapter,
    lines: &[&str],
    asked: Option<Option<&str>>,
    named: bool,
) -> (Vec<String>, bool) {
    let top = if named {
        Vec::new()
    } else {
        top_lines(reads, lines, asked)
    };
    let named = named || !top.is_empty();
    let rendered = lines.iter().filter_map(|line| reads.render_line(line));
    (top.into_iter().chain(rendered).collect(), named)
}

/// How a finished run ended, as the agent tool's adapter reads it from
/// the run's output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// No result record: the run was cut off before the tool reported
    /// (killed, or the tool failed to start), or the program is not
    /// one that writes them.
    NoResult,
    /// The tool stopped on its usage limit; `resets` is when the limit
    /// resets, in the tool's own words, when it said, and `resets_at` the
    /// same as a time, in milliseconds since the Unix epoch, where the
    /// tool gave one that states a single instant.
    UsageLimit {
        resets: Option<String>,
        resets_at: Option<u64>,
    },
    /// The tool could not reach its service, and gave up after its own
    /// retries: the run did no wrong, and can be made again once the
    /// service can be reached.
    Unreachable,
    /// The tool reported an error of another kind.
    Error,
    /// The tool finished the run normally.
    Finished,
}

/// Where a seat's git data lives: the repository's common git
/// directory, and the seat's own entry under its `worktrees/` when the
/// seat works in a linked worktree (`None` in the main checkout).
pub struct GitDirs {
    pub common: PathBuf,
    pub own: Option<PathBuf>,
}

/// What a commit, a rebase and a merge write in the common git
/// directory, besides its `objects/`, `refs/` and `logs/`: the main
/// checkout's state files and their lock files, and automatic garbage
/// collection's own files. None of them is run or read as
/// configuration. `hooks/`, `config` and `info/` are not among them.
const GIT_STATE: &[&str] = &[
    "packed-refs",
    "index",
    "HEAD",
    "ORIG_HEAD",
    "FETCH_HEAD",
    "COMMIT_EDITMSG",
    "MERGE_HEAD",
    "MERGE_MSG",
    "MERGE_MODE",
    "AUTO_MERGE",
    "REBASE_HEAD",
    "CHERRY_PICK_HEAD",
    "gc.pid",
    "gc.log",
];

/// Directories in the common git directory a writing seat needs whole.
const GIT_TREES: &[&str] = &[
    "objects",
    "refs",
    "logs",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
];

/// The paths a seat's agent must be able to write besides its own
/// directory: the shared store, and for a writing seat what git writes
/// to commit, rebase and merge: objects, refs, logs, the state files
/// and the seat's own worktree entry. Never the git directory whole,
/// whose `hooks/` and `config` run outside the sandbox the next time
/// git runs as the person.
pub fn writable(root: &Path, role: Role, git: Option<&GitDirs>) -> Vec<PathBuf> {
    let store = root.join(crate::project::DIR);
    let git = git.filter(|_| role.writes()).map(|g| {
        let trees = GIT_TREES.iter().map(|d| g.common.join(d));
        let state = GIT_STATE
            .iter()
            .flat_map(|f| [g.common.join(f), g.common.join(format!("{f}.lock"))]);
        trees.chain(state).chain(g.own.clone()).collect::<Vec<_>>()
    });
    std::iter::once(store)
        .chain(git.into_iter().flatten())
        .collect()
}

/// What in the git directories a seat must never write, though it may
/// write around them: what git runs or reads as configuration (`hooks/`,
/// `config`, `config.worktree`, `info/`, submodules' git directories),
/// the links that say where a worktree's git directory is (its entry's
/// `commondir` and `gitdir`, and the `.git` file in the seat's own
/// directory), so a seat cannot point git at a directory of its own.
pub fn git_protected(git: &GitDirs, dir: &Path) -> Vec<PathBuf> {
    let common = ["hooks", "config", "config.worktree", "info", "modules"]
        .iter()
        .map(|f| git.common.join(f));
    let own = git.own.iter().flat_map(|own| {
        ["config.worktree", "commondir", "gitdir"]
            .iter()
            .map(|f| own.join(f))
            .chain([dir.join(".git")])
    });
    common.chain(own).collect()
}

/// What in cargo's home cargo reads as configuration, or keeps
/// credentials or installed programs in. From the Cargo Book, read
/// 2026-12-27: the reference's Configuration page, "Hierarchical
/// structure", lists "`$CARGO_HOME/config.toml`" among the files probed
/// and says "Cargo also reads config files without the `.toml`
/// extension, such as `.cargo/config`"; its "Credentials" section says
/// "Configuration values with sensitive information are stored in the
/// `$CARGO_HOME/credentials.toml` file" and that cargo "reads and writes
/// credential files without the `.toml` extension"; the guide's "Cargo
/// Home" page says "The bin directory contains executables of crates
/// that were installed via `cargo install` or `rustup`".
///
/// The rest of the home stays writable as the seats' build cache, and
/// no build the person's process runs on its own builds with it: the
/// checks after merges, the closing checks of `ris phase close` and the
/// `[install]` build of the person's `ris` (`crate::install::stage`) all
/// build with a home of their own (`crate::checks::persons_environment`). The same
/// "Cargo Home" page, read 2026-12-27, says of `registry/src` "If a
/// downloaded `.crate` archive is required by a package, it is unpacked
/// into `registry/src` folder where rustc will find the `.rs` files",
/// and of `git/checkouts` that the commit of a git dependency "is
/// checked out from the bare repo inside `git/db` into this directory";
/// no page of the book (the copy rustup installs with the stable
/// toolchain) says that cargo checks an unpacked source against the
/// registry's checksum again before it builds from it. The one guard
/// against changed sources it states is for directory sources (the
/// reference's "Source Replacement" page: a `.cargo-checksum.json` "to
/// protect against accidental modifications"). So a source a seat edited
/// there may be built as it is, and only the seats' own builds, in their
/// sandboxes, and the builds the person types themselves (`cargo`, or
/// `ris check`, which keeps the environment of whoever runs it), use it.
/// Denying `registry/src` and
/// `git/checkouts` instead would fail every seat's build from the first
/// merge that brings in a dependency not unpacked yet, since cargo
/// unpacks it there when a build first needs it.
///
/// The `env` scripts are rustup's, not cargo's: rustup's installer
/// writes one for each shell at the top of cargo's home and adds a line
/// to the shell's profile that sources it, so what a seat wrote there
/// would run as the person at their next shell start. From rustup's
/// source, branch `master`, read 2026-12-28:
/// `src/cli/self_update/unix.rs`, `write_env_files`, has "`let
/// cargo_home = process.cargo_home()?;`" and "`sh.write_script(&script,
/// &cargo_home, &bin_dir, home_dir.as_deref())?;`";
/// `src/cli/self_update/shell.rs`, `write_script`, has "`let env_name =
/// env_dir.join(script.name);`", with the names "`env`" (the default,
/// for POSIX sh, bash and zsh), "`env.fish`", "`env.nu`", "`env.tcsh`",
/// "`env.ps1`" and "`env.xsh`"; `add_to_path` in `unix.rs` appends
/// `source_string` to each of the shell's `rcs`, such as
/// "`r#\". \"{}/env\"\"#`" to `.profile`, `.bashrc` or `.zshenv`.
const CARGO_HOME_PROTECTED: [&str; 11] = [
    "config.toml",
    "config",
    "credentials.toml",
    "credentials",
    "bin",
    "env",
    "env.fish",
    "env.nu",
    "env.tcsh",
    "env.ps1",
    "env.xsh",
];

/// What in cargo's home at `cargo_home` a seat must never write, though
/// a project may let it write the home as a build cache
/// (`[runner] write`): the files cargo reads as configuration, its
/// credentials, the programs installed there, and the scripts rustup has
/// the person's shell source (`CARGO_HOME_PROTECTED`). A build the
/// person's process runs on its own (`crate::checks::persons_environment`
/// lists them) runs cargo outside any sandbox, with a home
/// of its own, but still reads this home's configuration where this home
/// is the `.cargo` of a parent of the project (the Configuration page's
/// "Hierarchical structure": cargo "looks for configuration files in the
/// current directory and all parent directories"), and the
/// configuration gives programs cargo runs (the Configuration page,
/// read 2026-12-27, under `build.rustc-wrapper`: "Sets a wrapper to
/// execute instead of `rustc`"), so a seat that wrote it would have
/// its code run as the person. They are denied whether or not a grant
/// covers them, so a wider grant (the home directory whole) does not
/// reach them either.
pub fn cargo_protected(cargo_home: &Path) -> Vec<PathBuf> {
    CARGO_HOME_PROTECTED
        .iter()
        .map(|f| cargo_home.join(f))
        .collect()
}

/// Cargo's home: `set`, the value of `CARGO_HOME`, where it is set to
/// something, and `.cargo` in the `home` directory otherwise (the Cargo
/// Book's "Cargo Home" page, read 2026-12-27: "By default, the Cargo
/// home is located in `$HOME/.cargo/`" and "You can alter the location
/// of the Cargo home by setting the `CARGO_HOME` environmental
/// variable"). `None` where neither is known.
pub fn cargo_home(set: Option<std::ffi::OsString>, home: Option<&Path>) -> Option<PathBuf> {
    set.filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".cargo")))
}

#[cfg(test)]
#[path = "tests/runner.rs"]
mod tests;
