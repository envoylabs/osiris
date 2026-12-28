//! Configuration: `.osiris/config.toml` and `.osiris/checks.toml`.
//!
//! `config.toml` lists the agent seats and holds the local denylist. It
//! is local to the machine and is never exported; the denylist is
//! itself sensitive. `checks.toml` declares the project's checks: a
//! command and its pass condition.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use itertools::Itertools;
use ris_core::primitives::ReviewKind;
use ris_core::text::{Policy, scan};
use serde::{Deserialize, Serialize};

/// The file that lists the seats, in `.osiris/`.
pub const CONFIG_FILE: &str = "config.toml";

/// The file that declares the checks, in `.osiris/`.
pub const CHECKS_FILE: &str = "checks.toml";

/// What `config.toml` holds. Unknown keys are refused, so a key in the
/// wrong place (such as a denylist written under a seat's table) is an
/// error, not a silent no-op.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Agent seats by durable name.
    #[serde(default)]
    pub agents: BTreeMap<String, AgentConfig>,
    /// Terms that must never appear in state: the person's name, client
    /// names, the home directory. Case-insensitive.
    #[serde(default)]
    pub denylist: Vec<String>,
    /// The main line: the branch each phase's branch merges into at
    /// close. When the phase's work is on the main line itself, there
    /// is nothing to merge.
    #[serde(default = "default_main_line")]
    pub main_line: String,
    /// Whether `ris phase open` creates the phase's branch from the
    /// main line (`phase/P-n`, or the name `--branch` gives) and `ris
    /// phase close` merges it back and deletes it. When off,
    /// phases leave branches alone and close merges whatever branch the
    /// main worktree has checked out, if it is not the main line.
    #[serde(default = "default_true")]
    pub phase_branches: bool,
    /// `ris phase open` refuses while the denylist is empty, since text
    /// is scanned as it is written and the log cannot be redacted. Set
    /// this to say that an empty denylist is deliberate.
    #[serde(default)]
    pub confirm_empty_denylist: bool,
    /// Whether `ris merge` requires `Item:` and `Agent:` trailers. When
    /// off, the item-to-commit mapping and authorship live only in the
    /// log, and commit messages follow the project's own convention.
    #[serde(default = "default_true")]
    pub trailers: bool,
    /// Whether `ris phase close` merges the phase branch into the main
    /// line. When off, the merge is the git server's: the branch is
    /// pushed and merged there, the main line pulled, and close looks
    /// for the phase's work on the main line and refuses, leaving the
    /// phase open, until it is there.
    #[serde(default = "default_true")]
    pub merge_on_close: bool,
    /// How `ris seat start` runs agents unattended.
    #[serde(default)]
    pub runner: RunnerConfig,
    /// Whether `ris phase open` adds an item to bring the docs up to
    /// date, which `ris phase close` waits for. On unless turned off.
    #[serde(default = "default_true")]
    pub docs_item: bool,
    /// Where a writing seat's worktree goes: a path template, relative
    /// to the main checkout unless absolute, in which `{repo}` is the
    /// main checkout's directory name and `{seat}` the seat's name. It
    /// must contain `{seat}`, so no two seats share a path.
    #[serde(default = "default_worktrees")]
    pub worktrees: String,
    /// How long a person action's check may run, in seconds, before it
    /// is stopped and counted as not passing yet. The checks run from
    /// the person's inbox, summary and up, so a check that hangs must
    /// not hang the person's command.
    #[serde(default = "default_action_check_seconds")]
    pub action_check_seconds: u64,
    /// The person's ris, rebuilt from the last merged commit and
    /// installed on their PATH (D-48). Off when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<crate::install::InstallConfig>,
    /// What `ris map` marks beside what it finds for itself.
    #[serde(default)]
    pub map: MapConfig,
    #[serde(default)]
    pub spot_check: SpotCheckConfig,
    /// The reviews of a phase's whole change set the project asks its
    /// auditor for, by the words `ris audit --review` takes. All three
    /// ([`default_reviews`]) when absent. A kind left out is not due and
    /// `ris phase close` does not ask for it (`crate::reviews::missing`).
    #[serde(default = "default_reviews")]
    pub reviews: Vec<ReviewKind>,
    /// Whether ris records when each closed phase's work reached the
    /// remote. Off unless set.
    #[serde(default)]
    pub push: PushConfig,
    /// `[prices."<model>"]`: what a million tokens of each kind cost on
    /// a model, in US dollars, by the model as a run's usage report
    /// gives it. The person's to fill in: ris has no price of its own,
    /// and with no table works none out (`crate::prices`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: crate::prices::Prices,
}

/// What ris reads to learn that a phase's work was pushed: nothing
/// (`off`), or the reflog of the main line's remote-tracking branch
/// (`reflog`).
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PushRecord {
    #[default]
    Off,
    Reflog,
}

/// `[push]`: recording when a closed phase's closing commit reached the
/// main line's remote-tracking branch. The branch read is the main
/// line's upstream, as git's own configuration gives it, unless
/// `remote` and `branch` name another, as `refs/remotes/<remote>/<branch>`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct PushConfig {
    pub record: PushRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SpotScope {
    #[default]
    Codebase,
    Changeset,
    Off,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SpotCheckConfig {
    pub scope: SpotScope,
    pub count: usize,
}

impl Default for SpotCheckConfig {
    fn default() -> Self {
        Self {
            scope: SpotScope::Codebase,
            count: 12,
        }
    }
}

/// `ris map`: the phase's change set drawn over the source code.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MapConfig {
    /// Path patterns for the files that are contracts and formats (a
    /// wire format's types, a schema, the document describing an
    /// interface), relative to the repository root. `*` matches within
    /// a path segment and `**` any number of segments. A file matching
    /// one is drawn as touching the outside, and is on the map even
    /// when it is not source code.
    #[serde(default)]
    pub contracts: Vec<String>,
    /// Path patterns for the files that are tests, in the same form. A
    /// test file is left off the map and counted in its totals instead:
    /// the behaviour lands in the source, and the tests only verify it.
    /// A file a contracts pattern matches stays on the map.
    #[serde(default = "default_map_tests")]
    pub tests: Vec<String>,
    /// Effect patterns beside the shipped ones, by language and then by
    /// kind (`database`, `filesystem`, `network` or `process`): a name
    /// the code uses that is a pattern, or lies under one, is a line
    /// that touches the outside (`[map.effects.rust] database =
    /// ["crate::db"]`).
    #[serde(default)]
    pub effects: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

impl Default for MapConfig {
    fn default() -> Self {
        MapConfig {
            contracts: Vec::new(),
            tests: default_map_tests(),
            effects: BTreeMap::new(),
        }
    }
}

impl MapConfig {
    /// Every effect pattern for `language`, the shipped ones first, each
    /// with its kind.
    pub fn effects_for(&self, language: &str) -> Vec<(String, &'static str)> {
        let configured = self
            .effects
            .get(language)
            .into_iter()
            .flatten()
            .filter_map(|(kind, patterns)| {
                let kind = crate::syntax::KINDS.iter().find(|k| *k == kind)?;
                Some(patterns.iter().map(|p| (p.clone(), *kind)))
            })
            .flatten();
        crate::syntax::default_effects(language)
            .into_iter()
            .chain(configured)
            .collect()
    }
}

/// The default `[map] tests`: each language's convention for where its
/// tests live. A file under a `tests`, `test` or `__tests__` directory
/// (Rust's integration tests, Clojure's `test/` tree, Jest's folders),
/// and a file named as a test beside its source: Go's `_test.go`,
/// TypeScript's and JavaScript's `.test.` and `.spec.`, Clojure's
/// `_test.clj`.
pub fn default_map_tests() -> Vec<String> {
    [
        "**/tests/**",
        "**/test/**",
        "**/__tests__/**",
        "**/*_test.go",
        "**/*.test.ts",
        "**/*.test.tsx",
        "**/*.spec.ts",
        "**/*.spec.tsx",
        "**/*.test.js",
        "**/*.test.jsx",
        "**/*.spec.js",
        "**/*.spec.jsx",
        "**/*_test.clj",
        "**/*_test.cljs",
        "**/*_test.cljc",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The default `worktrees`: beside the repository, as `<repo>-<seat>`.
pub const DEFAULT_WORKTREES: &str = "../{repo}-{seat}";

fn default_action_check_seconds() -> u64 {
    10
}

fn default_worktrees() -> String {
    DEFAULT_WORKTREES.to_owned()
}

/// The runner: which agent tool starts a seat's agent, and the line an
/// unattended agent may not cross. Each role has a built-in allowlist
/// (`crate::runner`); this adds to it and never removes from it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RunnerConfig {
    /// Claude Code's program, found on PATH: what the `claude` adapter
    /// starts. The adapter itself is chosen by a seat's `runner` field
    /// (`crate::adapter`), not by this name.
    #[serde(default = "default_program")]
    pub program: String,
    /// More tool permissions per role, in Claude Code's syntax, for
    /// example `builder = ["Bash(cargo *)"]`. For a seat on a tool with
    /// no list of allowed commands, the hook that holds it reads a
    /// command (`Bash(command)`, `Bash(command *)`) and a tool's name
    /// alone, and an entry of any other form allows nothing there
    /// (`crate::hook`).
    #[serde(default)]
    pub allow: BTreeMap<String, Vec<String>>,
    /// Network hosts the sandbox lets an agent reach. Empty: none.
    #[serde(default)]
    pub network: Vec<String>,
    /// More paths the sandbox lets an agent write, in the agent tool's
    /// syntax (`~/` is the home directory), for example a build tool's
    /// cache: `write = ["~/.cargo"]`.
    #[serde(default)]
    pub write: Vec<String>,
    /// How long, in seconds, a running seat's output may stay quiet
    /// before `ris status` marks it possibly stuck.
    #[serde(default = "default_quiet_after_seconds")]
    pub quiet_after_seconds: u64,
    /// How many times its usual length a check that a seat's handed-over
    /// work runs may run before `ris status` marks the seat possibly
    /// stuck. While that work runs, the seat is not marked from its
    /// output's quiet, since its agent waits on the command.
    #[serde(default = "default_check_stuck_multiple")]
    pub check_stuck_multiple: u64,
    /// Check, before `ris up` starts any seat, that the writing seats
    /// can run the project's checks: each check's program is on PATH,
    /// and the build tools it uses may write their caches and reach
    /// their registries (`crate::preflight`). Off for a project whose
    /// build needs none of that, such as one with vendored dependencies.
    #[serde(default = "default_true")]
    pub preflight: bool,
    /// Whether a seat's agent tool loads the person's own setup for that
    /// tool (their settings, plugins, hooks, MCP servers and skills), for
    /// every seat whose binding does not say. Unset: loaded (D-187).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_setup: Option<bool>,
    /// Whether `ris up` starts each seat with `ris seat start --wait`:
    /// once a seat's run ends holding nothing (not for a usage limit, a
    /// setup fault or a pause), its process stays while the phase is
    /// open and starts the seat again in a fresh session once there is
    /// something for its role (`crate::wait`). Off, a seat `ris up`
    /// starts runs once. A bare `ris seat start` is one run either way.
    /// Unset: on.
    #[serde(default = "default_true")]
    pub wait_for_work: bool,
    /// Whether ris keeps the machine from sleeping for want of input
    /// while a seat's run, its handed-over work or the checks after a
    /// merge go (`crate::awake`). Unset: on.
    #[serde(default = "default_true")]
    pub keep_awake: bool,
    /// The program that keeps the machine awake, in place of the
    /// system's own: it is run as macOS's `caffeinate` is, with `-i -w`
    /// and a process id, and is to end once that process is gone. Unset:
    /// the system's own, where ris has one for the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_awake_with: Option<String>,
    /// How long a seat's usage limit may take to reset before ris passes
    /// the item the seat holds on to another seat (`crate::pass_on`):
    /// `off`, or a length such as `30m` or `2h`. Unset: off, and the
    /// item stays with the seat until it starts again.
    #[serde(default)]
    pub pass_on_after: PassOnAfter,
}

/// `[runner] pass_on_after`: whether an item held by a seat whose run
/// ended on its agent tool's usage limit is passed on to another seat,
/// and past how long a wait for the reset. Written as `off`, or as a
/// whole number of minutes or hours (`30m`, `2h`).
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
pub enum PassOnAfter {
    /// Never: the item stays with the seat.
    #[default]
    Off,
    /// Where the reset is further off than this many milliseconds, or
    /// not known.
    After(u64),
}

impl PassOnAfter {
    /// The key's words: `off`, or a number and a unit, `m` for minutes
    /// and `h` for hours. Anything else is refused, with what it takes.
    pub fn parse(words: &str) -> Result<Self, String> {
        let refused = || {
            format!(
                "[runner] pass_on_after is `{words}`; it takes `off`, or a whole number of \
                 minutes or hours, such as `30m` or `2h`"
            )
        };
        if words == "off" {
            return Ok(Self::Off);
        }
        let unit = match words.chars().last() {
            Some('m') => 60_000,
            Some('h') => 3_600_000,
            _ => return Err(refused()),
        };
        let number = &words[..words.len() - 1];
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return Err(refused());
        }
        number
            .parse::<u64>()
            .ok()
            .and_then(|n| n.checked_mul(unit))
            .map(Self::After)
            .ok_or_else(refused)
    }

    /// The key as it is written: `off`, or the length in the largest unit
    /// that gives a whole number.
    pub fn words(self) -> String {
        match self {
            Self::Off => "off".to_owned(),
            Self::After(ms) if ms % 3_600_000 == 0 => format!("{}h", ms / 3_600_000),
            Self::After(ms) => format!("{}m", ms / 60_000),
        }
    }

    /// Whether an item is passed on, its seat's limit resetting at
    /// `resets_at` (milliseconds since the Unix epoch, `None` where not
    /// known) and the run having stopped at `now`: never while off;
    /// otherwise where the reset is not known or further off than the
    /// length.
    pub fn passes_on(self, resets_at: Option<u64>, now: u64) -> bool {
        match self {
            Self::Off => false,
            Self::After(ms) => resets_at.is_none_or(|at| at.saturating_sub(now) > ms),
        }
    }
}

impl TryFrom<String> for PassOnAfter {
    type Error = String;
    fn try_from(words: String) -> Result<Self, String> {
        Self::parse(&words)
    }
}

impl From<PassOnAfter> for String {
    fn from(after: PassOnAfter) -> Self {
        after.words()
    }
}

fn default_quiet_after_seconds() -> u64 {
    600
}

fn default_check_stuck_multiple() -> u64 {
    3
}

/// The key of `[runner.allow]` whose entries every seat may use to read.
pub const ALLOW_READ: &str = "read";
/// The key of `[runner.allow]` whose entries every writing seat may use
/// to write.
pub const ALLOW_WRITE: &str = "write";

impl RunnerConfig {
    /// Whether `seat`'s agent tool loads the person's own setup for that
    /// tool: as its binding says, else as this table says for every
    /// seat, else loaded (D-187).
    pub fn loads_person_setup(&self, seat: &AgentConfig) -> bool {
        seat.person_setup.or(self.person_setup).unwrap_or(true)
    }

    /// What the configuration allows `seat` beyond its role's built-in
    /// list and the project's checks, each entry once: the project-wide
    /// read entries, the project-wide write entries for a seat that
    /// writes, its role's list, and its own read and write entries.
    pub fn allowed(&self, seat: &AgentConfig) -> Vec<String> {
        let none = Vec::new();
        let list = |key: &str| self.allow.get(key).unwrap_or(&none);
        let write: &[String] = if seat.role.writes() {
            list(ALLOW_WRITE)
        } else {
            &[]
        };
        [
            list(ALLOW_READ).as_slice(),
            write,
            list(seat.role.as_str()),
            &seat.allow_read,
            &seat.allow_write,
        ]
        .into_iter()
        .flatten()
        .unique()
        .cloned()
        .collect()
    }

    /// The entries `seat` may read with: the project-wide read entries and
    /// its own.
    pub fn read_entries<'a>(&'a self, seat: &'a AgentConfig) -> Vec<&'a str> {
        self.allow
            .get(ALLOW_READ)
            .into_iter()
            .flatten()
            .chain(&seat.allow_read)
            .map(String::as_str)
            .collect()
    }
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            program: default_program(),
            allow: BTreeMap::new(),
            network: Vec::new(),
            write: Vec::new(),
            quiet_after_seconds: default_quiet_after_seconds(),
            check_stuck_multiple: default_check_stuck_multiple(),
            preflight: true,
            person_setup: None,
            wait_for_work: true,
            keep_awake: true,
            keep_awake_with: None,
            pass_on_after: PassOnAfter::Off,
        }
    }
}

fn default_program() -> String {
    "claude".to_owned()
}

fn default_true() -> bool {
    true
}

/// The reviews a project asks for when its configuration does not say:
/// all three.
pub fn default_reviews() -> Vec<ReviewKind> {
    ReviewKind::ALL.to_vec()
}

fn default_main_line() -> String {
    "main".to_owned()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            agents: BTreeMap::new(),
            denylist: Vec::new(),
            main_line: default_main_line(),
            phase_branches: true,
            confirm_empty_denylist: false,
            trailers: true,
            merge_on_close: true,
            runner: RunnerConfig::default(),
            docs_item: true,
            worktrees: default_worktrees(),
            action_check_seconds: default_action_check_seconds(),
            install: None,
            map: MapConfig::default(),
            spot_check: SpotCheckConfig::default(),
            reviews: default_reviews(),
            push: PushConfig::default(),
            prices: BTreeMap::new(),
        }
    }
}

/// One agent seat.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AgentConfig {
    pub role: Role,
    /// The runner adapter that drives this seat, by its name
    /// (`crate::adapter`). Unset: the adapter for Claude Code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    /// The model the runner asks for, in the agent tool's own naming.
    /// Unset: the tool's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The reasoning level the agent runs at, in the agent tool's own
    /// naming. Unset: `medium` (`crate::adapter::DEFAULT_REASONING`),
    /// which the runner passes all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /// Whether the seat's agent tool loads the person's own setup for
    /// that tool. Unset: as `[runner] person_setup` says, and loaded
    /// where that says nothing either (`RunnerConfig::loads_person_setup`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_setup: Option<bool>,
    /// Tools and commands this seat alone may use to read, in the
    /// syntax `[runner.allow]` takes (`Bash(cat *)`, `Grep`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_read: Vec<String>,
    /// Tools and commands this seat alone may use to write, in the same
    /// syntax. Refused on a seat whose role never writes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_write: Vec<String>,
    /// Whether `ris up` starts this seat's agent and `ris down` stops
    /// it. `false` marks an attended seat, one a person runs
    /// interactively beside the unattended ones: up still gives it a
    /// worktree if it has none, and otherwise up and down leave it alone.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub start: bool,
    /// The usage windows at which the seat holds back
    /// (`crate::hold_back`): each by its agent tool's name for it, as
    /// the seat's report gives it, with the share at which the seat
    /// finishes what it holds and takes nothing new, written as a
    /// percentage (`hold_back = { five_hour = "90%" }`). Empty: the seat
    /// claims until its tool stops it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hold_back: BTreeMap<String, crate::hold_back::Percent>,
}

fn is_true(b: &bool) -> bool {
    *b
}

impl AgentConfig {
    /// The reasoning level the seat's runs are given: its binding's, or
    /// `medium` where it gives none.
    pub fn reasoning_level(&self) -> &str {
        self.reasoning
            .as_deref()
            .unwrap_or(crate::adapter::DEFAULT_REASONING)
    }

    /// Refused when the seat's agent tool takes the same reasoning
    /// levels for every model and the binding gives another, listing
    /// those it takes. A tool whose levels depend on the model, and a
    /// runner no adapter has (refused when the seat starts), are not
    /// checked here.
    pub fn reasoning_taken(&self) -> Result<(), String> {
        let Some(adapter) = crate::adapter::named(self.runner.as_deref()) else {
            return Ok(());
        };
        let level = self.reasoning_level();
        match adapter.reasoning_levels() {
            Some(levels) if !levels.contains(&level) => Err(format!(
                "reasoning `{level}` is not a level the {} runner takes; it takes {}",
                adapter.name(),
                levels.join(", ")
            )),
            _ => Ok(()),
        }
    }
}

/// What a seat does.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Lead,
    Builder,
    Auditor,
    /// Works beside the person: adds items, sends messages and raises
    /// decisions for the person, and nothing else.
    Advisor,
}

impl Role {
    pub const ALL: &[Role] = &[Self::Lead, Self::Builder, Self::Auditor, Self::Advisor];

    /// The role's name, as configuration and output spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Builder => "builder",
            Self::Auditor => "auditor",
            Self::Advisor => "advisor",
        }
    }

    /// The role by its name.
    pub fn parse(name: &str) -> Option<Role> {
        Self::ALL.iter().copied().find(|r| r.as_str() == name)
    }

    /// Whether the seat writes to the tree: takes, finishes and merges
    /// items, and so has a worktree and the git directory to commit to.
    pub fn writes(self) -> bool {
        matches!(self, Self::Lead | Self::Builder)
    }

    /// Whether a seat of this role follows taken decisions up: any but
    /// an auditor, whose queue is `ris audit`.
    pub fn follows_up(self) -> bool {
        self != Self::Auditor
    }
}

impl std::fmt::Display for Role {
    // Mutable by interface: `std::fmt::Display::fmt` hands its
    // implementer the formatter through `&mut`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `seat`'s configuration in `agents` where it is a seat `ris up`
/// starts, and none for a seat it leaves to the person (`start` false)
/// or one `agents` does not name. Every place that asks which seats
/// `ris up` and its supervisor start asks it here.
pub fn started<'a>(
    agents: &'a BTreeMap<String, AgentConfig>,
    seat: &str,
) -> Option<&'a AgentConfig> {
    agents.get(seat).filter(|cfg| cfg.start)
}

impl Config {
    /// The configuration `text` holds, or why it is refused, the refusal
    /// citing the file.
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str::<Self>(text)
            .map_err(|e| e.to_string())
            .and_then(Self::checked)
            .map_err(|e| format!("{CONFIG_FILE}: {e}"))
    }

    /// The configuration, or what in it breaks a rule TOML cannot state.
    fn checked(self) -> Result<Self, String> {
        let c = self;
        if let Some(refusal) = c.agents.keys().find_map(|name| person_named(name)) {
            return Err(refusal);
        }
        if !c.worktrees.contains("{seat}") {
            return Err("`worktrees` must contain {seat}, so no two seats share a path".into());
        }
        if c.push.remote.is_some() != c.push.branch.is_some() {
            return Err("[push] gives the remote-tracking branch with both \
                 remote and branch, or with neither for the main line's upstream"
                .into());
        }
        if c.reviews.contains(&ReviewKind::SpotCheck) {
            return Err(format!(
                "`reviews` lists the reviews of a phase, {}; the spot check is \
                 set by [spot_check] scope",
                ReviewKind::ALL.map(ReviewKind::as_str).join(", ")
            ));
        }
        for (language, kinds) in &c.map.effects {
            if !crate::syntax::SUPPORTED.contains(&language.as_str()) {
                return Err(format!(
                    "[map.effects.{language}]: the map reads inside {} files only",
                    crate::syntax::SUPPORTED.join(", ")
                ));
            }
            if let Some(kind) = kinds
                .keys()
                .find(|k| !crate::syntax::KINDS.contains(&k.as_str()))
            {
                return Err(format!(
                    "[map.effects.{language}] {kind}: the kinds are {}",
                    crate::syntax::KINDS.join(", ")
                ));
            }
        }
        for (name, seat) in &c.agents {
            seat.reasoning_taken()
                .map_err(|e| format!("seat {name}: {e}"))?;
            if !seat.role.writes() && !seat.allow_write.is_empty() {
                return Err(format!(
                    "seat {name} is an {}, which never writes, and allow_write \
                     gives it {}; take allow_write off the seat",
                    seat.role,
                    seat.allow_write.join(", ")
                ));
            }
        }
        Ok(c)
    }

    /// Where `seat`'s worktree goes for the main checkout at `root`:
    /// `worktrees` filled in, joined to `root` unless absolute, with
    /// `.` and `..` resolved lexically.
    pub fn worktree_path(&self, root: &Path, seat: &str) -> PathBuf {
        let filled = self
            .worktrees
            .replace("{repo}", &repo_name(root))
            .replace("{seat}", seat);
        normalize(&root.join(filled))
    }

    /// The scan policy this configuration defines.
    pub fn policy(&self) -> Policy {
        Policy::new(&self.denylist)
    }

    /// Agent names appear in state and in exports, so they pass the same
    /// scan as any text, and must not be on the denylist.
    pub fn check_agent_names(&self) -> Result<(), String> {
        let policy = self.policy();
        for name in self.agents.keys() {
            if let Some(category) = scan(name, &policy) {
                return Err(format!(
                    "agent name in config.toml contains {}; use a pseudonym",
                    category.description()
                ));
            }
        }
        Ok(())
    }

    /// `text` (the file as it stands) with a seat added, comments and
    /// layout untouched: the seat is appended as its own table, after
    /// every top-level key, giving its role, its runner and, where
    /// given, its model. Refused when the name is not a plain lowercase
    /// word, is already a seat, was a seat once (`retired`: names in the
    /// log, since a name is never given to another seat), or fails the
    /// scan or the denylist, and when no runner adapter has the name
    /// `runner`.
    pub fn with_seat(
        text: &str,
        name: &str,
        binding: &Binding,
        retired: &[String],
    ) -> Result<String, String> {
        let plain = name.len() <= 32
            && name.starts_with(|c: char| c.is_ascii_lowercase())
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !plain {
            return Err(
                "a seat name is a lowercase word of letters, digits and hyphens, at most 32 long"
                    .into(),
            );
        }
        if let Some(refusal) = person_named(name) {
            return Err(refusal);
        }
        let current = Self::parse(text)?;
        if current.agents.contains_key(name) {
            return Err(format!("{name} is already a seat"));
        }
        if retired.iter().any(|r| r == name) {
            return Err(format!(
                "{name} was a seat before and is in the log; a name is never given to another seat"
            ));
        }
        runner_known(binding.runner)?;
        let optional = [
            binding
                .model
                .map(|model| format!("model = {}\n", toml_string(model))),
            binding
                .reasoning
                .map(|level| format!("reasoning = {}\n", toml_string(level))),
            binding
                .person_setup
                .map(|on| format!("person_setup = {on}\n")),
        ]
        .into_iter()
        .flatten()
        .join("");
        let out = format!(
            "{}\n\n[agents.{name}]\nrole = \"{}\"\nrunner = {}\n{optional}",
            text.trim_end(),
            binding.role,
            toml_string(binding.runner)
        );
        let parsed = Self::parse(&out)?;
        parsed.check_agent_names()?;
        Ok(out)
    }

    /// `text` with seat `name`'s binding changed as `change` says and the
    /// rest of the file as it was, comments included. Refused when `name`
    /// is not a seat, when no runner adapter has the name of the runner
    /// given, when the seat's tool does not take the reasoning level it
    /// would then name, and when the seat's binding is not written as a
    /// table of its own (`with_key` says how).
    pub fn with_binding(text: &str, name: &str, change: &Change) -> Result<String, String> {
        let Some(seat) = Self::parse(text)?
            .agents
            .into_iter()
            .find_map(|(seat, binding)| (seat == name).then_some(binding))
        else {
            return Err(format!("{name} is not a seat in config.toml"));
        };
        if let Some(runner) = change.runner {
            runner_known(runner)?;
        }
        let string = |s: &str| toml::Value::String(s.to_owned());
        let keys = [
            change.runner.map(|runner| ("runner", Some(string(runner)))),
            change.model.map(|model| ("model", model.map(string))),
            change
                .reasoning
                .map(|level| ("reasoning", Some(string(level)))),
            change
                .person_setup
                .map(|on| ("person_setup", Some(toml::Value::Boolean(on)))),
        ];
        let lists = [
            ("allow_read", &change.read, &seat.allow_read),
            ("allow_write", &change.write, &seat.allow_write),
        ]
        .into_iter()
        .filter(|(_, list, _)| !list.is_empty())
        .map(|(key, list, now)| (key, list_value(list.applied(now))));
        let thresholds =
            (!change.hold_back.is_empty() || !change.clear_hold_back.is_empty()).then(|| {
                (
                    "hold_back",
                    thresholds_value(&change.thresholds(&seat.hold_back)),
                )
            });
        let out = keys
            .into_iter()
            .flatten()
            .chain(lists)
            .chain(thresholds)
            .try_fold(text.to_owned(), |out, (key, value)| {
                with_key(&out, name, key, value)
            })?;
        Self::parse(&out)?;
        Ok(out)
    }

    /// `text` with the project-wide allow lists changed (`[runner.allow]`
    /// `read`, which every seat gets, and `write`, which every writing
    /// seat gets), and the rest of the file as it was, comments included.
    /// A `[runner.allow]` table the file does not have is added at its
    /// end; a list left empty is taken out.
    pub fn with_allowed(
        text: &str,
        read: &ListChange,
        write: &ListChange,
    ) -> Result<String, String> {
        let runner = Self::parse(text)?.runner;
        let none = Vec::new();
        let out = [(ALLOW_READ, read), (ALLOW_WRITE, write)]
            .into_iter()
            .filter(|(_, list)| !list.is_empty())
            .try_fold(text.to_owned(), |out, (key, list)| {
                let now = runner.allow.get(key).unwrap_or(&none);
                with_table_key(
                    &out,
                    &["runner", "allow"],
                    key,
                    list_value(list.applied(now)),
                    &|| {
                        format!(
                            "[runner.allow] in config.toml is not a table with one key a line; \
                             change its {key} by hand"
                        )
                    },
                )
            })?;
        Self::parse(&out)?;
        Ok(out)
    }

    /// `text` with a `runner` line giving `crate::adapter::default`, the
    /// runner a binding with none is read as, written into every seat's
    /// binding that gives no runner, and the seats it was written for, in
    /// name order.
    /// A seat that gives one is left as it is, and
    /// so is the rest of the file, comments included.
    pub fn with_runners_named(text: &str) -> Result<(String, Vec<String>), String> {
        let unnamed: Vec<String> = Self::parse(text)?
            .agents
            .into_iter()
            .filter(|(_, a)| a.runner.is_none())
            .map(|(name, _)| name)
            .collect();
        let first = toml::Value::String(crate::adapter::default().name().to_owned());
        let out = unnamed.iter().try_fold(text.to_owned(), |out, name| {
            with_key(&out, name, "runner", Some(first.clone()))
        })?;
        Self::parse(&out)?;
        Ok((out, unnamed))
    }

    /// The template `ris init` writes.
    pub const TEMPLATE: &'static str = "\
# osiris configuration. Local to this machine; never exported.

# Terms that must never appear in harness state or commits: your name,
# client names, your home directory. Matching is case-insensitive.
# (Top-level keys go above the first [table]; below it, TOML reads them
# as part of that table.) `ris phase open` refuses while this is empty:
# fill it first, or set confirm_empty_denylist = true if empty is right.
denylist = []

# The branch each phase's branch merges into when the phase closes.
main_line = \"main\"

# Phase branches: `ris phase open` creates phase/P-n from main_line and
# switches the main worktree to it; `ris phase close` merges it back and
# deletes it. Set to false to manage branches yourself.
phase_branches = true

# Whether ris merge requires Item: and Agent: trailers in commit
# messages. Off, the log alone maps commits to items and authors.
trailers = true

# Whether ris phase close merges the phase branch into main_line. Off,
# the merge is made on the git server (a pull or merge request): push
# the branch, have it merged, pull main_line, then ris phase close,
# which closes the phase once its work is on main_line and not before.
merge_on_close = true

# The reviews of a phase's whole change set an auditor does once the
# phase's items have merged, each by the word `ris audit --review` takes:
# code, the review for defects (`ris skill osiris-review`); simplify, the
# pass for code that could be said more simply (`ris skill
# osiris-simplify`); security, the review of what the change exposes
# (`ris skill osiris-security`). All three when this line is absent. A
# kind left out is not due, starts no auditor, and `ris phase close` does
# not ask for it; a kind listed can still be skipped at one close with
# its flag (--skip-code-review, --skip-simplify, --skip-security-review).
reviews = [\"code\", \"simplify\", \"security\"]

# Where each writing seat's worktree goes: a path template, relative to this
# checkout unless absolute. {repo} is this checkout's directory name and
# {seat} the seat's name, which the template must contain.
worktrees = \"../{repo}-{seat}\"

# How seats' agents are run. `ris status` marks a running seat possibly
# stuck once its output has been quiet for quiet_after_seconds; while
# the checks or merge it handed over run, it is marked instead once the
# check running has run check_stuck_multiple times its usual length, the
# median of that check's passing runs in the open phase. Before
# ris up starts any seat, preflight checks that the writing seats can
# run the checks: each check's program is on PATH, and the build tools
# it uses may write their caches (write) and reach their registries
# (network); it lists any line missing. Set preflight = false if the
# build needs none of that. A seat ris up starts whose run ends with
# nothing left for it waits, while the phase is open, and starts again
# in a fresh session once there is something for its role; set
# wait_for_work = false for one run per ris up. While a seat's run, its
# handed-over checks and merge or the checks after a merge go, ris keeps
# the machine from sleeping for want of input, with the system's own
# tool (caffeinate on macOS; ris up says where it has none); a closed lid
# still sleeps it. Set keep_awake = false to leave the machine to sleep.
# A seat whose run ends on its agent tool's usage limit while it holds an
# item keeps the item until it starts again. Set pass_on_after to a length
# (30m, 2h) and ris returns the item to ready, for another seat to build
# on its checkpoint, where the limit resets further off than that or at a
# time not known; off, the default, never does.
[runner]
quiet_after_seconds = 600
check_stuck_multiple = 3
preflight = true
wait_for_work = true
keep_awake = true
pass_on_after = \"off\"

# What seats may use beyond their role's built-in list and the project's
# checks, in Claude Code's syntax: Bash(command *) for a command, a tool's
# name alone for a tool. read is allowed to every seat, write to every
# writing seat, and a role's name (builder = [...]) to the seats of that
# role; a seat's own lists are below. Nothing is allowed that no list
# holds. A seat on codex reads files with shell commands, and `ris up`
# does not start it until a command is listed for it under read: take
# the comment marks off these to list the usual ones for every seat, or
# use `ris seat allow --add-read ...`. A listed command is allowed with
# any arguments, one that runs a program included (rg --pre): the lists
# are a guardrail, and the sandbox is the boundary.
# [runner.allow]
# read = [\"Bash(cat *)\", \"Bash(ls *)\", \"Bash(head *)\", \"Bash(tail *)\", \"Bash(wc *)\", \"Bash(nl *)\", \"Bash(sed -n *)\", \"Bash(rg *)\", \"Bash(grep *)\"]
# write = []

# Whether ris records when each closed phase's work reached the remote,
# so that metrics can run to the push. off records nothing. reflog reads
# git's own record, reaching no network: when the person next runs a
# command that reads git (ris phase open at the latest), ris looks for
# each closed phase's closing commit on the main line's remote-tracking
# branch and records once when the branch's reflog shows it arrived, by
# a push from this checkout or a fetch. The branch is main_line's
# upstream unless remote and branch name another (both, or neither).
# Where the reflog no longer shows when it arrived, as for a phase
# closed long before the key is turned on, nothing is recorded, and
# metrics give that phase no push: the person or the advisor may record
# one with `ris phase pushed P-n --at <time>`.
[push]
record = \"off\"
# remote = \"origin\"
# branch = \"main\"

# What a million tokens of each kind cost on a model, in US dollars, so
# that `ris metrics` can split a phase's spend by kind of token. ris has
# no price of its own: with no table, or for a model the table leaves
# out, it says the split is not known. One table for each model, by the
# model as `ris metrics` lists it, with all four kinds. The numbers
# below are an example and no model's prices: uncomment and put in what
# your provider charges.
# [prices.\"model-name\"]
# input = 1.00
# output = 5.00
# cache_read = 0.10
# cache_write = 1.25

# The person's ris, rebuilt from the last merged commit (which passed
# every check) and installed on your PATH, by `ris install` and on your
# next command after a merge. For a project that builds ris itself. The
# build runs in a checkout outside the repository (`dir`, by default in
# your cache directory). Uncomment to turn it on.
# [install]
# build = \"cargo build --release -p ris\"
# artifact = \"target/release/ris\"
# to = \"~/.local/bin/ris\"

# What `ris map` marks as contracts and formats, beside the files it
# finds touching the outside for itself: path patterns relative to the
# repository root, where * matches within a path segment and ** any
# number of segments. Uncomment and list your own. `tests` lists the
# test files, which the map leaves out and counts instead; by default,
# every file under a tests, test or __tests__ directory, and every file
# named as a test: *_test.go, *.test.ts, *.spec.ts (and .tsx, .js,
# .jsx), *_test.clj (and .cljs, .cljc).
# [map]
# contracts = [\"docs/api.md\", \"src/wire/**\", \"**/*.proto\"]
# tests = [\"**/tests/**\", \"**/*_test.go\"]
#
# Inside Rust, TypeScript, Go and Clojure files the map marks each line
# that touches a database, the filesystem, the network or a process,
# by the names the code uses (std::fs::read, fs.readFile, os.ReadFile,
# clojure.java.io/file). It ships a list per language; add your own
# names, or the prefixes they lie under, by language and kind.
# [map.effects.rust]
# database = [\"crate::db\"]

# Agent seats. A name is a durable pseudonym for a seat, never a real
# person's name. Set RIS_AGENT=<name> in an agent's environment,
# and RIS_AGENT=person in the person's; unset is refused. A seat
# started by `ris up` also has RIS_SEAT, its run's mark, which ris
# reads first; never set it by hand.
#
# runner gives the agent tool that runs a seat: claude (Claude Code) or
# codex (the OpenAI agent CLI). model, where given, is the model that
# tool is asked for, in its own naming; without one the seat runs on the
# tool's default. reasoning, where given, is the reasoning level it runs
# at (for claude: low, medium, high, xhigh or max); without one, medium
# is passed. person_setup says whether the seat's tool loads your own
# setup for that tool (your settings, plugins, hooks, MCP servers and
# skills); without it, [runner] person_setup decides for every seat, and
# with neither it is loaded, so a hook or plugin of yours acts on the
# seat's session. A seat's own allow lists are for that seat alone, in
# the syntax of [runner.allow]:
#   allow_read = [\"Bash(cat *)\", \"Bash(rg *)\"]
#   allow_write = [\"Bash(make *)\"]
# (allow_write on a writing seat only). hold_back, where given, has the
# seat finish what it holds and take nothing new once a usage window of
# its account reaches a share, until that window resets; each window is
# named as the seat's tool reports it, which `ris status` shows:
#   hold_back = { five_hour = \"90%\", seven_day = \"40%\" }
# Without it, nothing holds the seat back: it claims until its tool
# stops it. `ris seat add` writes a seat's
# binding and `ris seat set` changes it, leaving the rest of this file as
# it is.
[agents.heron]
role = \"lead\"
runner = \"claude\"

[agents.wren]
role = \"auditor\"
runner = \"claude\"
";
}

/// What `ris seat add` writes for a new seat: its role, the runner
/// adapter that drives it, by name, and the model it asks for and the
/// reasoning level it runs at, in the tool's own naming, where it gives
/// them.
pub struct Binding<'a> {
    pub role: Role,
    pub runner: &'a str,
    pub model: Option<&'a str>,
    pub reasoning: Option<&'a str>,
    /// Whether it loads the person's own setup for its tool; `None`
    /// writes nothing, and `[runner]` or the default decides.
    pub person_setup: Option<bool>,
}

/// A change to a seat's binding, as `ris seat set` gives it: each part
/// that is `Some` or not empty is changed, and the rest of the binding
/// is left as it is.
#[derive(Clone, Debug, Default)]
pub struct Change<'a> {
    /// The runner adapter, by name.
    pub runner: Option<&'a str>,
    /// The model; `Some(None)` takes it out, so the seat runs on the
    /// tool's default.
    pub model: Option<Option<&'a str>>,
    /// The reasoning level.
    pub reasoning: Option<&'a str>,
    /// Whether it loads the person's own setup for its tool.
    pub person_setup: Option<bool>,
    /// Entries added to and taken from its own read list.
    pub read: ListChange<'a>,
    /// Entries added to and taken from its own write list.
    pub write: ListChange<'a>,
    /// Thresholds set, each a window by its tool's name and the share
    /// at which the seat holds back, in place of any it had.
    pub hold_back: Vec<(&'a str, crate::hold_back::Percent)>,
    /// Windows whose threshold is taken out.
    pub clear_hold_back: Vec<&'a str>,
}

impl Change<'_> {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        !self.changes_run() && !self.changes_thresholds()
    }

    /// Whether it changes what reaches the agent only when a run starts:
    /// the runner, the model, the reasoning level, the person's setup or
    /// its own read and write lists.
    pub fn changes_run(&self) -> bool {
        self.runner.is_some()
            || self.model.is_some()
            || self.reasoning.is_some()
            || self.person_setup.is_some()
            || !self.read.is_empty()
            || !self.write.is_empty()
    }

    /// Whether it changes the seat's thresholds, which are read from the
    /// configuration at each claim ([`crate::hold_back::at`]), so a
    /// running seat is held to them from its next claim.
    pub fn changes_thresholds(&self) -> bool {
        !self.hold_back.is_empty() || !self.clear_hold_back.is_empty()
    }

    /// `now`, a seat's thresholds, with this change made: those cleared
    /// taken out, then those set put in, in place of any they replace.
    pub fn thresholds(
        &self,
        now: &BTreeMap<String, crate::hold_back::Percent>,
    ) -> BTreeMap<String, crate::hold_back::Percent> {
        now.iter()
            .filter(|(window, _)| !self.clear_hold_back.contains(&window.as_str()))
            .map(|(window, share)| (window.clone(), *share))
            .chain(
                self.hold_back
                    .iter()
                    .map(|(window, share)| ((*window).to_owned(), *share)),
            )
            .collect()
    }
}

/// Entries added to an allow list and entries taken from it.
#[derive(Clone, Debug, Default)]
pub struct ListChange<'a> {
    pub add: Vec<&'a str>,
    pub remove: Vec<&'a str>,
}

impl ListChange<'_> {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }

    /// `list` with this change made: the entries taken out, then those
    /// added that it does not already hold, at its end. Taking out an
    /// entry the list does not hold changes nothing.
    pub fn applied(&self, list: &[String]) -> Vec<String> {
        let kept: Vec<String> = list
            .iter()
            .filter(|e| !self.remove.contains(&e.as_str()))
            .cloned()
            .collect();
        let added: Vec<String> = self
            .add
            .iter()
            .filter(|e| !kept.iter().any(|o| o == *e))
            .unique()
            .map(|e| (*e).to_owned())
            .collect();
        [kept, added].concat()
    }
}

/// An allow list as the value of its key: `None`, which takes the key
/// out, where it is empty.
fn list_value(list: Vec<String>) -> Option<toml::Value> {
    (!list.is_empty())
        .then(|| toml::Value::Array(list.into_iter().map(toml::Value::String).collect()))
}

/// A seat's thresholds as the value of its `hold_back` key, an inline
/// table of window to percentage: `None`, which takes the key out, where
/// there are none.
fn thresholds_value(
    thresholds: &BTreeMap<String, crate::hold_back::Percent>,
) -> Option<toml::Value> {
    (!thresholds.is_empty()).then(|| {
        toml::Value::Table(
            thresholds
                .iter()
                .map(|(window, share)| (window.clone(), toml::Value::String(share.to_string())))
                .collect(),
        )
    })
}

/// Refused unless a runner adapter has the name `runner`, listing the
/// adapters there are.
pub fn runner_known(runner: &str) -> Result<(), String> {
    let names = crate::adapter::names();
    if names.contains(&runner) {
        return Ok(());
    }
    Err(format!(
        "no runner adapter is named `{runner}`; the runner adapters are: {}",
        names.join(", ")
    ))
}

/// `s` as a TOML string, quoted and escaped.
fn toml_string(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// `text` with the key `key` of seat `name`'s table set to `value`, or
/// removed with `None` (`with_table_key`). A seat written in another
/// form than a table `[agents.<name>]` with one key a line (an inline
/// table, dotted keys, a value over several lines) is left to be changed
/// by hand.
fn with_key(
    text: &str,
    name: &str,
    key: &str,
    value: Option<toml::Value>,
) -> Result<String, String> {
    with_table_key(text, &["agents", name], key, value, &|| {
        format!(
            "seat {name} in config.toml is not a table [agents.{name}] with one key a line; \
             change its {key} by hand"
        )
    })
}

/// `text` with the key `key` of the table at `path` (`["agents",
/// "rook"]`, `["runner", "allow"]`) set to `value`, or removed with
/// `None`, by changing that table's lines alone (`edit_lines`). The
/// result is read back, and refused with `by_hand` unless it is the
/// document `text` holds with that one key changed.
fn with_table_key(
    text: &str,
    path: &[&str],
    key: &str,
    value: Option<toml::Value>,
    by_hand: &dyn Fn() -> String,
) -> Result<String, String> {
    let read: toml::Table = toml::from_str(text).map_err(|e| format!("{CONFIG_FILE}: {e}"))?;
    let line = value.as_ref().map(toml::Value::to_string);
    let want = table_with(read, path, key, value).ok_or_else(by_hand)?;
    let out = edit_lines(text, &path.join("."), key, line.as_deref());
    match toml::from_str::<toml::Table>(&out) {
        Ok(got) if got == want => Ok(out),
        _ => Err(by_hand()),
    }
}

/// `table` with the key `key` of the table at `path` within it set to
/// `value`, or removed with `None`; a table on the path that is not
/// there is made. `None` where something on the path is not a table.
fn table_with(
    table: toml::Table,
    path: &[&str],
    key: &str,
    value: Option<toml::Value>,
) -> Option<toml::Table> {
    let (name, set) = match path.split_first() {
        None => (key, value),
        Some((first, rest)) => {
            let inner = match table.get(*first) {
                None => toml::Table::new(),
                Some(toml::Value::Table(inner)) => inner.clone(),
                Some(_) => return None,
            };
            let inner = table_with(inner, rest, key, value)?;
            (*first, Some(toml::Value::Table(inner)))
        }
    };
    let others = table.into_iter().filter(|(k, _)| k != name);
    Some(others.chain(set.map(|v| (name.to_owned(), v))).collect())
}

/// `text` with the key `key` of the table `[<table>]` set to the TOML
/// value `value`, as a line `key = value`, or its line taken out with
/// `None`. The key's line is replaced where the table has one; otherwise
/// the line goes after the table's last key, before any blank line or
/// comment leading into the next table. A table with no header in the
/// text is added at its end, holding that line alone. Every other line
/// stays as it was.
fn edit_lines(text: &str, table: &str, key: &str, value: Option<&str>) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let Some(start) = lines
        .iter()
        .position(|l| table_of(l).as_deref() == Some(table))
    else {
        return match value {
            Some(v) => format!("{}\n\n[{table}]\n{key} = {v}\n", text.trim_end()),
            None => text.to_owned(),
        };
    };
    let end = lines[start + 1..]
        .iter()
        .position(|l| table_of(l).is_some())
        .map_or(lines.len(), |i| start + 1 + i);
    let at = (start + 1..end).find(|&i| key_of(lines[i]) == Some(key));
    let set = |v: &str| format!("{key} = {v}\n");
    match (at, value) {
        (Some(i), Some(v)) => [lines[..i].concat(), set(v), lines[i + 1..].concat()].concat(),
        (Some(i), None) => [lines[..i].concat(), lines[i + 1..].concat()].concat(),
        (None, Some(v)) => {
            let last = (start + 1..end)
                .rev()
                .find(|&i| key_of(lines[i]).is_some())
                .unwrap_or(start);
            let ended = if lines[last].ends_with('\n') {
                ""
            } else {
                "\n"
            };
            [
                lines[..=last].concat(),
                ended.to_owned(),
                set(v),
                lines[last + 1..].concat(),
            ]
            .concat()
        }
        (None, None) => text.to_owned(),
    }
}

/// The name of the table a header line opens (`[agents.rook]` gives
/// `agents.rook`), with the spaces around its dots and the quotes
/// around its keys taken off; `None` for any other line. An array of
/// tables (`[[x]]`) opens one too.
fn table_of(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix('[')?;
    let rest = rest.strip_prefix('[').unwrap_or(rest);
    let inside = &rest[..rest.find(']')?];
    Some(
        inside
            .split('.')
            .map(|k| k.trim().trim_matches('"'))
            .collect::<Vec<_>>()
            .join("."),
    )
}

/// The key a line sets (`runner = "codex"` gives `runner`), with the
/// quotes around a quoted key taken off; `None` for a blank line, a
/// comment and a header.
fn key_of(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let (key, _) = t.split_once('=')?;
    Some(key.trim().trim_matches('"'))
}

/// Why a seat may not be called `name`, where it is the name that stands
/// for the person.
fn person_named(name: &str) -> Option<String> {
    (name == crate::project::PERSON)
        .then(|| format!("`{name}` means the person in RIS_AGENT and cannot be a seat"))
}

/// The name of the repository whose main checkout is at `root`: the
/// checkout's directory name, or `repo` where it has none.
pub fn repo_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repo".into())
}

/// `path` with `.` dropped and each `..` taking off the name before it,
/// without touching the filesystem (the path may not exist). A `..` at
/// the root stays at the root, as the filesystem has it; a `..` with no
/// name before it, at the start of a relative path or after another
/// `..`, is kept.
pub fn normalize(path: &Path) -> PathBuf {
    path.components().fold(PathBuf::new(), |out, c| {
        match (c, out.components().next_back()) {
            (Component::CurDir, _) => out,
            (Component::ParentDir, Some(Component::Normal(_))) => {
                out.parent().map(Path::to_path_buf).unwrap_or_default()
            }
            (Component::ParentDir, Some(Component::RootDir | Component::Prefix(_))) => out,
            (other, _) => out.join(other),
        }
    })
}

/// `path` relative to `from`, both absolute, as `../x` or `x/y`; `.`
/// when they are the same. Shown on screen in place of an absolute
/// path, which would carry a username.
pub fn relative(from: &Path, path: &Path) -> PathBuf {
    let from = normalize(from);
    let path = normalize(path);
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = path.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let out: PathBuf = std::iter::repeat_n(Component::ParentDir, a.len() - common)
        .chain(b[common..].iter().copied())
        .collect();
    if out.as_os_str().is_empty() {
        return PathBuf::from(".");
    }
    out
}

/// What `checks.toml` holds.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChecksConfig {
    #[serde(default)]
    pub checks: BTreeMap<String, CheckConfig>,
}

impl ChecksConfig {
    /// The checks an item is held to: the ones it lists, or every
    /// declared check when it lists none (`None`). `Some(&[])` is an
    /// item with no checks, which needs attached evidence to be done.
    pub fn for_item(&self, named: Option<&[String]>) -> Vec<ris_core::ids::CheckId> {
        match named {
            Some(names) => names.iter().cloned().map(ris_core::ids::CheckId).collect(),
            None => self
                .checks
                .keys()
                .cloned()
                .map(ris_core::ids::CheckId)
                .collect(),
        }
    }
}

impl ChecksConfig {
    /// The checks of `names` that `ris done` and `ris merge` run, and,
    /// apart, those left for after the merge ([`When::AfterMerge`]), each
    /// in the order given. A name the file does not declare is run now,
    /// where running it reports that it is not declared.
    pub fn split(&self, names: &[String]) -> (Vec<String>, Vec<String>) {
        names.iter().cloned().partition(|name| {
            self.checks
                .get(name)
                .is_none_or(|check| check.when != When::AfterMerge)
        })
    }

    /// The checks that run after a merge lands, by name, in the file's
    /// order.
    pub fn after_merge(&self) -> Vec<String> {
        self.checks
            .iter()
            .filter(|(_, check)| check.when == When::AfterMerge)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// One check: a shell command, passing on exit status zero, and when it
/// runs.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CheckConfig {
    pub command: String,
    /// When it runs: with no `when` line, at `ris done` and `ris merge`;
    /// with `when = "after-merge"`, by ris on the phase branch after a
    /// merge lands, and not in either command.
    #[serde(default, skip_serializing_if = "When::is_with_the_item")]
    pub when: When,
}

/// When a check runs.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    /// At `ris done` and `ris merge`, on the item's work: what a check
    /// with no `when` line does.
    #[default]
    WithTheItem,
    /// After a merge lands, by ris on the phase branch with no agent;
    /// `ris phase close` waits for it to pass on the phase's last merge.
    AfterMerge,
}

impl When {
    fn is_with_the_item(&self) -> bool {
        *self == Self::WithTheItem
    }
}

impl ChecksConfig {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("{CHECKS_FILE}: {e}"))
    }

    /// The check called `name`, or why it cannot be asked for: the file
    /// declares no check of that name.
    pub fn named(&self, name: &str) -> Result<&CheckConfig, String> {
        self.checks.get(name).ok_or_else(|| {
            format!(
                "check `{name}` is not in {}/{CHECKS_FILE}",
                crate::project::DIR
            )
        })
    }

    /// Why `name` cannot be asked for as a check ([`Self::named`]), or
    /// `None` where it can.
    pub fn unknown(&self, name: &str) -> Option<String> {
        self.named(name).err()
    }

    /// The template `ris init` writes.
    pub const TEMPLATE: &'static str = "\
# Project checks: a command and its pass condition (exit status zero).
# Name them on items with `ris item add --check <name>`.
# A check runs at `ris done` and `ris merge`. One with the line
# `when = \"after-merge\"` is left out of both and run by ris on the
# phase's branch once a merge lands; `ris phase close` waits for it to
# pass on the phase's last commit.

[checks.test]
command = \"cargo test --workspace\"
";
}

#[cfg(test)]
#[path = "tests/config.rs"]
mod tests;
