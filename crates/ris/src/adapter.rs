//! Runner adapters: what differs between one agent tool and another
//! (D-27).
//!
//! The runner (`crate::runner`) works out what is the same for every
//! tool: the prompt, where a seat may write and what it may never
//! write, and how a run is started and its output kept. An adapter
//! turns those into its own tool's terms: the program, the command line
//! (permissions and sandbox in the tool's syntax), the rules files the
//! tool loads by name, and how the tool's output is read back.
//!
//! A seat's adapter is the one its `runner` field gives; with none
//! given it is the first here. Two adapters: Claude Code's, and the
//! OpenAI agent CLI's. Adding a tool is adding a module beside them and
//! a line in `ALL`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use itertools::Itertools;
use ris_core::ids::ItemId;
use ris_core::primitives::{ModelTokens, RunUsage};

use crate::config::{AgentConfig, ChecksConfig, Role, RunnerConfig};
use crate::drill::ToolUse;
use crate::runner::RunEnd;

pub mod claude;
pub mod codex;

/// The lines of a run's output `text` that are JSON objects or values,
/// each parsed, in order; a line that is not JSON is skipped. Both
/// tools print one JSON value a line, so this is how either adapter
/// reads a run's output. Lazy, and from either end, so a reader that
/// wants only the first or the last such line parses no more.
pub fn json_lines(text: &str) -> impl DoubleEndedIterator<Item = serde_json::Value> + '_ {
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
}

/// What one line of a run's output is, by the record's own type as the
/// tool writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// What the agent said, in its own words, with no tool used in the
    /// same record.
    Said(String),
    /// The record that ends the run: the tool's result, or the end of
    /// its turn.
    End,
    /// Anything else: a tool used, an error, a line not understood.
    Other,
}

/// A tool's use as a line of a run's text, the same for every tool:
/// `→ NAME DETAIL`, the tool's name in the drill's terms
/// (`crate::drill`) and what it was given, or `→ NAME` where there is
/// no `detail`.
pub fn tool_line(name: &str, detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("→ {name} {detail}"),
        None => format!("→ {name}"),
    }
}

/// `records` each once by the id `id` reads of it, the first that
/// carries it, in order; a record with no id is one of its own. Both
/// tools print a record again as it changes, under the id it had.
pub fn once_by_id<'a, T>(
    records: impl Iterator<Item = T>,
    id: impl Fn(&T) -> Option<&'a str>,
) -> impl Iterator<Item = T> {
    records
        .enumerate()
        .unique_by(move |(at, record)| id(record).ok_or(*at))
        .map(|(_, record)| record)
}

/// What every adapter is given to start a seat's agent, the same for
/// every tool.
pub struct Inputs<'a> {
    /// What the agent is told when it starts.
    pub prompt: &'a str,
    /// The seat's role, which sets what its agent may do.
    pub role: Role,
    /// The project's checks, which a writing seat may run.
    pub checks: &'a ChecksConfig,
    /// What the project's configuration allows the seat beyond its role's
    /// built-in list and the checks (`RunnerConfig::allowed`): the
    /// project-wide lists, its role's and its own, in Claude Code's
    /// syntax.
    pub allow: &'a [String],
    /// Where the agent may write besides its own directory.
    pub write: &'a [String],
    /// What the agent must never write, with its file tools or its
    /// shell.
    pub protected: &'a [PathBuf],
    /// The hosts the agent may reach.
    pub network: &'a [String],
    /// The model to ask for, in the tool's own naming; `None` for the
    /// tool's default.
    pub model: Option<&'a str>,
    /// The reasoning level to run at, in the tool's own naming: the
    /// seat's binding's, or [`DEFAULT_REASONING`] where it gives none.
    pub reasoning: &'a str,
    /// Whether the tool loads the person's own setup for it (their
    /// settings, plugins, hooks, MCP servers and skills), as
    /// `crate::config::RunnerConfig::loads_person_setup` says for the
    /// seat.
    pub person_setup: bool,
}

/// What a run loaded of the person's own setup for its tool, as the
/// run's output gives it: its plugins and MCP servers, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub plugins: Vec<String>,
    pub mcp_servers: Vec<String>,
}

/// What a run used, as its output reports it (`Adapter::run_usage`):
/// the numbers, and the name of each model in `usage.models`, in its
/// order, where the output gives it. Built only by [`Used::new`], from
/// one list of each model's name with its tokens, so it holds exactly
/// one name for each model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Used {
    usage: RunUsage,
    names: Vec<Option<String>>,
}

impl Used {
    /// The use `usage` of the run's `models`, each its name (`None`
    /// where the output gives none) with its tokens, in order; the use's
    /// own `models` are replaced by those tokens, so each name is beside
    /// its own.
    pub fn new(
        usage: RunUsage,
        models: impl IntoIterator<Item = (Option<String>, ModelTokens)>,
    ) -> Used {
        let (names, tokens) = models.into_iter().unzip();
        Used {
            usage: RunUsage {
                models: tokens,
                ..usage
            },
            names,
        }
    }

    /// The numbers.
    pub fn usage(&self) -> &RunUsage {
        &self.usage
    }

    /// Each model's name where the output gives it, beside its tokens,
    /// in the order of `usage.models`.
    pub fn models(&self) -> impl Iterator<Item = (Option<&str>, &ModelTokens)> {
        self.names
            .iter()
            .map(Option::as_deref)
            .zip(&self.usage.models)
    }
}

/// A seat's command that starts or ends its work on an item, as a run's
/// output shows it: `ris claim` starts it, `ris merge` and `ris
/// release` end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemCall {
    Claim(ItemId),
    Merge(ItemId),
    Release(ItemId),
}

impl ItemCall {
    /// The item it cites.
    pub fn item(self) -> ItemId {
        match self {
            Self::Claim(item) | Self::Merge(item) | Self::Release(item) => item,
        }
    }

    /// Whether it starts the work on its item; otherwise it ends it.
    pub fn starts(self) -> bool {
        matches!(self, Self::Claim(_))
    }

    /// Whether `line` is the line ris prints when this call succeeds
    /// (`crate::render::item_calls`): `claimed I-n`, `I-n merged at
    /// <commit>`, `released I-n; ...`.
    fn done_by(self, line: &str) -> bool {
        use crate::render::item_calls::{claimed, merged_at, released_from};
        match self {
            Self::Claim(item) => line == claimed(item),
            Self::Merge(item) => line.starts_with(&merged_at(item)),
            Self::Release(item) => line.starts_with(&released_from(item)),
        }
    }

    /// Whether `line` is one that ris prints when this call fails: a
    /// refusal (`ris_core::refusal::REFUSED`: `refused: ...`, or the
    /// hook's `refused by osiris: ...`), or a merge whose checks failed
    /// (`crate::render::item_calls::not_become`: `I-n not merged: ...`).
    fn failed_by(self, line: &str) -> bool {
        use crate::render::item_calls::not_become;
        use ris_core::primitives::CheckStage;
        use ris_core::refusal::REFUSED;
        line.starts_with(REFUSED) || line.starts_with(&not_become(self.item(), CheckStage::Merge))
    }

    /// Whether the call succeeded, from what its command printed,
    /// `output`, and whether the agent tool reported the command as
    /// failed, `flagged`. The tool's flag is the last program's status,
    /// so a ris command piped into another reads as having succeeded
    /// whatever ris did; what ris printed decides first: the line it
    /// prints on success, else a line it prints on failure, and only
    /// where the output holds neither (cut short by the program it was
    /// piped into) the flag.
    pub fn succeeded(self, output: &str, flagged: bool) -> bool {
        let lines = || output.lines().map(str::trim);
        if lines().any(|l| self.done_by(l)) {
            return true;
        }
        !flagged && !lines().any(|l| self.failed_by(l))
    }
}

/// The item calls a shell command line makes (`ItemCall`), in order:
/// each command of the line (`shell::commands`) whose program is `ris`,
/// or a path ending in `/ris`, followed by `claim`, `merge` or
/// `release` and an item id. The verb is the first word that is not a
/// flag (ris's global flags take no value), and the item is the first
/// word after it that is an item id, so a flag and its value may stand
/// on either side of the id (`ris merge --commit <hash> I-7`). Words
/// inside quotes are an argument, never a command: a commit message or
/// a message's text that cites a call makes none.
pub fn item_calls(line: &str) -> Vec<ItemCall> {
    crate::shell::commands(line)
        .iter()
        .filter_map(|words| {
            let (program, args) = words.split_first()?;
            if program != "ris" && !program.ends_with("/ris") {
                return None;
            }
            let start = args.iter().position(|arg| !arg.starts_with('-'))?;
            let (verb, rest) = args[start..].split_first()?;
            let item = rest.iter().find_map(|arg| arg.parse::<ItemId>().ok())?;
            match verb.as_str() {
                "claim" => Some(ItemCall::Claim(item)),
                "merge" => Some(ItemCall::Merge(item)),
                "release" => Some(ItemCall::Release(item)),
                _ => None,
            }
        })
        .collect()
}

/// The reasoning level a seat runs at when its binding gives none. Each
/// adapter passes it, so the level a run was given is chosen in the
/// project and recorded, never the tool's own default or the person's
/// settings for the tool.
pub const DEFAULT_REASONING: &str = "medium";

/// How an adapter asks its tool for the account's usage windows apart
/// from a run (`Adapter::usage_asker`): given the tool's program and how
/// long the asking may take, the windows the tool gave, or the tool's
/// words, or what went wrong, where it gave none.
pub type UsageAsker = fn(
    program: &str,
    bound: std::time::Duration,
) -> Result<Vec<crate::usage_windows::Window>, String>;

/// One agent tool, as the runner drives it and reads it.
pub trait Adapter: Sync {
    /// The name a seat's `runner` field picks this adapter by, and the
    /// name a run's record carries.
    fn name(&self) -> &'static str;

    /// The program to start, found on PATH.
    fn program(&self, runner: &RunnerConfig) -> String;

    /// The command line for an unattended run: anything outside what
    /// `inputs` allow is refused rather than asked, since nobody is
    /// there to answer.
    fn args(&self, inputs: &Inputs) -> Vec<String>;

    /// The rules files the tool loads from a directory, by name.
    fn rules_files(&self) -> &'static [&'static str];

    /// The folder the tool reads a user's skills from, relative to the
    /// home directory, from the tool's own documentation. `ris skill
    /// --install` writes the skills osiris ships there.
    fn skills_dir(&self) -> &'static str;

    /// One line of a run's output as text: what was said and which tool
    /// was used, anything not understood shown as it is; `None` for a
    /// bookkeeping line with nothing to read.
    fn render_line(&self, line: &str) -> Option<String>;

    /// What one line of a run's output is, as the last line of a run
    /// that stopped is read (`crate::runner::last_line`).
    fn record(&self, line: &str) -> Record;

    /// How a run ended, from its whole output.
    fn run_end(&self, text: &str) -> RunEnd;

    /// Every tool use in a run's output, in order, in the drill's terms
    /// (`crate::drill`).
    fn tool_uses(&self, log: &str) -> Vec<ToolUse>;

    /// The model a run used, as the lines `text` of its output give it;
    /// `None` where they give none. Always `None` for a tool whose
    /// output never gives one (`names_model`).
    fn run_model(&self, _text: &str) -> Option<String> {
        None
    }

    /// Whether this tool's output gives the model a run used, so that
    /// the model of a seat whose binding gives none is still known
    /// after a run.
    fn names_model(&self) -> bool {
        false
    }

    /// The reasoning levels the tool takes, where they are the same for
    /// every model, so that a binding giving another is refused when
    /// the configuration is read; `None` where they depend on the model
    /// and a level is passed as written.
    fn reasoning_levels(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// The plugins and MCP servers a run loaded, as the lines `text` of
    /// its output list them; `None` where they list none. Always `None`
    /// for a tool whose output never says (`names_setup`).
    fn run_setup(&self, _text: &str) -> Option<Setup> {
        None
    }

    /// Whether this tool's output lists the plugins and MCP servers a
    /// run loaded.
    fn names_setup(&self) -> bool {
        false
    }

    /// What a run used and how large it was, from its whole output
    /// `text`, with the items its seat held as it started (`holding`)
    /// counted as worked from its first message; `None` where the output
    /// reports no use at all.
    fn run_usage(&self, _text: &str, _holding: &BTreeSet<ItemId>) -> Option<Used> {
        None
    }

    /// Whether the counts of each kind of token `run_usage` gives (input,
    /// output, cache read, cache write) are known to be apart, none of
    /// them part of another, so that they may be added up to a whole.
    /// False unless it is shown for the tool, since a sum across kinds
    /// whose counts overlap counts a token twice.
    fn counts_apart(&self) -> bool {
        false
    }

    /// The usage windows of the seat's account, as one line of a run's
    /// output reports them, each under the tool's own name for it;
    /// `None` for a line that reports none. Always `None` for a tool
    /// whose output never reports them.
    fn usage_windows(&self, _line: &str) -> Option<Vec<crate::usage_windows::Window>> {
        None
    }

    /// How the seat's account's usage windows are asked of the tool
    /// apart from a run, for a tool whose run output does not report
    /// them (`crate::usage_ask`); `None` for a tool that is not asked.
    /// That there is one is also how a claim knows to wait for its
    /// answer.
    fn usage_asker(&self) -> Option<UsageAsker> {
        None
    }

    /// Whether the tool reads files by shell command, having no reading
    /// tools of its own, so that a seat on it reads nothing unless a
    /// command to read with is listed for it (`reads_nothing`).
    fn reads_by_shell(&self) -> bool {
        false
    }

    /// What in the person's own setup for this tool would undo the
    /// limits osiris gives a seat, were the seat to load it, a line
    /// each; empty where nothing would. Read from where the tool keeps
    /// that setup, so `ris seat start` can refuse such a seat before it
    /// runs.
    fn setup_undoes_limits(&self) -> Vec<String> {
        Vec::new()
    }

    /// What holds a seat on this tool, a line each, where that is not
    /// the per-role list of commands every seat is otherwise held to
    /// (D-32). `ris up` says it of each such seat it starts and `ris
    /// status` of each such seat. Empty for a tool that holds a seat to
    /// the list.
    fn held_by(&self) -> &'static [&'static str] {
        &[]
    }

    /// What the person does where the tool's program is not found, as
    /// the preflight says it after "next: " (`crate::preflight::seats`):
    /// how the tool is installed, where that is confirmed for it, and
    /// how its program is given.
    fn where_not_found(&self) -> &'static str;

    /// How the tool, run as `program`, is asked whether it is signed
    /// in, with no session started; `None` where no such command is
    /// confirmed for it, or `program` is not known to be the tool, and
    /// the preflight then says nothing of its sign-in.
    fn sign_in(&self, _program: &str) -> Option<SignIn> {
        None
    }
}

/// How an agent tool is asked whether it is signed in
/// (`Adapter::sign_in`): what its program is run with, each time with
/// no session started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The arguments that ask whether it is signed in.
    pub status: &'static [&'static str],
    /// The exit code the asking ends with where it is signed out. Any
    /// other end says nothing: a program that could not be run, an
    /// older tool that does not know the command.
    pub signed_out: i32,
    /// The arguments that sign it in, which the person is given.
    pub signs_in: &'static [&'static str],
}

/// The commands a seat on a tool that reads by shell command needs to
/// read the tree, as entries of an allow list. None is built in (D-185):
/// these are what `ris up` and the docs name, for the person to list.
/// The starter configuration (`Config::TEMPLATE`) writes them again as a
/// literal in its commented `read = [...]` line, and
/// `config::tests::the_templates_read_line_lists_the_read_commands`
/// holds the two in agreement.
pub const READ_COMMANDS: &[&str] = &[
    "Bash(cat *)",
    "Bash(ls *)",
    "Bash(head *)",
    "Bash(tail *)",
    "Bash(wc *)",
    "Bash(nl *)",
    "Bash(sed -n *)",
    "Bash(rg *)",
    "Bash(grep *)",
];

/// Whether a seat on `adapter`, allowed `read` to read with, has nothing
/// to read files with: its tool reads by shell command and no entry in
/// `read` is a command (`Bash(...)`).
pub fn reads_nothing(adapter: &dyn Adapter, read: &[&str]) -> bool {
    adapter.reads_by_shell() && !read.iter().any(|e| e.starts_with("Bash("))
}

/// What is said of a seat that has nothing to read files with
/// (`reads_nothing`), on `runner`: why, and the command that lists the
/// commands it needs for it alone.
pub fn reads_nothing_said(seat: &str, runner: &str) -> String {
    let adds: Vec<String> = READ_COMMANDS
        .iter()
        .map(|c| format!("--add-read '{c}'"))
        .collect();
    format!(
        "seat {seat} is on {runner}, which reads files with shell commands, and nothing it may \
         read with is a command\n  next: `ris seat set {seat} {}`, or the same with `ris seat \
         allow` for every seat",
        adds.join(" ")
    )
}

/// Every adapter. The first is `default`, the one a seat gets when it
/// gives none.
static ALL: &[&dyn Adapter] = &[&claude::Claude, &codex::Codex];

/// Every adapter, the one a seat giving none gets first.
pub fn all() -> &'static [&'static dyn Adapter] {
    ALL
}

/// Every adapter's name, in the order of `ALL`.
pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|a| a.name()).collect()
}

/// The adapter a seat gets when its `runner` field is unset: the first
/// of `ALL`.
pub fn default() -> &'static dyn Adapter {
    ALL[0]
}

/// The adapter a seat's `runner` field gives, unset meaning `default`;
/// `None` when no adapter has that name.
pub fn named(runner: Option<&str>) -> Option<&'static dyn Adapter> {
    match runner {
        None => Some(default()),
        Some(name) => ALL.iter().copied().find(|a| a.name() == name),
    }
}

/// The adapter that reads a seat's latest run: the one the run's own
/// record gives (`recorded`, the runner of its `run_started` event),
/// since a seat's `runner` field may have changed since that run. A
/// run with no record to read, or one giving no adapter here, is read
/// by the seat's adapter, and by the first for a seat giving none that
/// exists.
pub fn reading(seat: &AgentConfig, recorded: Option<&str>) -> &'static dyn Adapter {
    recorded
        .and_then(|name| named(Some(name)))
        .or_else(|| named(seat.runner.as_deref()))
        .unwrap_or(ALL[0])
}

/// The rules files any adapter's tool loads from a directory, each name
/// once. Seats on different tools share one tree, so what protects one
/// tool's rules files protects every tool's.
pub fn rules_files() -> Vec<&'static str> {
    ALL.iter()
        .flat_map(|a| a.rules_files().iter().copied())
        .unique()
        .collect()
}

#[cfg(test)]
#[path = "tests/adapter.rs"]
mod tests;
