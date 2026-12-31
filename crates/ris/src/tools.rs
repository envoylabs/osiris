//! A project's own tools: commands a seat runs by name with `ris tool
//! <name> [arguments]`, declared in `.osiris/tools.toml` beside the
//! checks.
//!
//! A seat's allow list holds `ris` and little else, so a command a seat
//! needs (to time a test program, say) is refused to it, and allowing an
//! interpreter on any script would let it run anything. A tool is the
//! project's answer: a named command, kept in the repository as a
//! program or a script so that it is reviewed and merged like any other
//! change, which every seat may then run through `ris`. Nothing is built
//! in: a project with no file has no tools.
//!
//! A tool runs in the caller's worktree, as a child of the `ris` the
//! caller ran, so inside whatever sandbox the caller is in. A seat that
//! never writes to the tree (an auditor, an advisor) runs only a tool
//! whose declaration says it only reads ([`refused`]). Since the command
//! runs the worktree's copy of a script, a seat is refused a tool while
//! a file its declaration says it runs differs there from the branch the
//! seat is held to ([`Held`], [`differing`]): what a seat runs as a tool
//! is what was reviewed and merged. The branch is never one a seat's own
//! commit moves without a merge: the branch merges land on, or the one
//! the main checkout is on.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::Role;
use crate::project::{CliError, DIR};

/// The file that declares the tools, in `.osiris/`.
pub const FILE: &str = "tools.toml";

/// What `tools.toml` holds.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ToolsConfig {
    #[serde(default)]
    pub tools: BTreeMap<String, ToolConfig>,
}

/// One tool: a shell command, a line saying what it is for, and whether
/// it only reads.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ToolConfig {
    /// Run with `sh -c` in the caller's worktree, the arguments given to
    /// `ris tool` after it.
    pub command: String,
    /// What it is for, in one line, as `ris tool` lists it.
    pub about: String,
    /// That it changes no file at all, a build directory included, and
    /// runs nothing of the tree's that might (a tool that builds is not
    /// one): only such a tool may be run by a seat that never writes to
    /// the tree, and so has no worktree of its own. Without the line, it
    /// may change files.
    #[serde(default)]
    pub reads_only: bool,
    /// The files of the repository the command runs (a script, say), as
    /// paths from the repository's root. A seat may run the tool only
    /// while each is in its worktree as it is on the branch the seat is
    /// held to ([`Held`], [`differing`]), so a change to one runs through
    /// `ris tool` once it is reviewed and merged, and not before. `ris` does not
    /// read the command to find them: a file the command runs and this
    /// line does not list is not checked.
    #[serde(default)]
    pub runs: Vec<String>,
}

impl ToolsConfig {
    /// The file `ris init` writes: what a tool is and who declares one,
    /// and one example, commented out, so a new project declares none.
    pub const TEMPLATE: &'static str = "\
# Project tools: commands a seat runs with `ris tool <name> [arguments]`,
# for work its allow list does not reach (timing a program, say).
# Only the person declares a tool; a seat may not write this file, since
# a seat that could declare a tool could run anything as one. Keep what a
# tool runs in the repository as a program or a script, so that it is
# reviewed and merged like any other change. With every entry commented
# out, as below, the project has no tools.

# [tools.example]
# # The shell command, run in the caller's worktree with the arguments
# # given after the tool's name.
# command = \"sh tools/example.sh\"
# # What the tool is for, in one line, as `ris tool` lists it.
# about = \"says what the example does\"
# # The files of the repository the command runs: a seat is refused the
# # tool while one, where the seat runs it, differs from the branch the
# # seat is held to (for a seat that writes, the one merges land on; for
# # an auditor or an advisor, the one the main checkout is on). A file
# # the command runs that is not listed here is not checked.
# runs = [\"tools/example.sh\"]
# # true only where the tool changes no file at all, a build directory
# # included, and runs nothing that might (a tool that builds is not
# # one): only such a tool runs for an auditor or an advisor.
# reads_only = false
";

    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("{FILE}: {e}"))
    }

    /// The tools of the project whose `.osiris/` is in `root`: none where
    /// it has no tools file.
    pub fn read(root: &Path) -> Result<Self, CliError> {
        match std::fs::read_to_string(root.join(DIR).join(FILE)) {
            Ok(text) => Self::parse(&text).map_err(CliError::Config),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// The tool called `name`, or why there is none: the error lists
    /// every tool there is, so the caller can pick one.
    pub fn named(&self, name: &str) -> Result<&ToolConfig, CliError> {
        self.tools.get(name).ok_or_else(|| CliError::Next {
            error: Box::new(CliError::Config(format!(
                "refused: {DIR}/{FILE} declares no tool named {name}"
            ))),
            next: if self.tools.is_empty() {
                "the project declares no tools; ask for one with `ris item add`".to_owned()
            } else {
                format!(
                    "the tools are {}; `ris tool` lists them with what each is for",
                    self.tools.keys().cloned().collect::<Vec<_>>().join(", ")
                )
            },
        })
    }
}

/// What a seat of `role` is refused when it asks for `tool`, as
/// [`CliError::RoleForbids`] words it, or `None` when it may run it. A
/// lead and a builder may run any tool, as the person may; an auditor
/// and an advisor never write to the tree, so they run only a tool
/// declared `reads_only`.
pub fn refused(role: Role, tool: &ToolConfig) -> Option<&'static str> {
    match role {
        Role::Auditor | Role::Advisor if !tool.reads_only => Some(
            "run a tool that may change files: only one declared `reads_only = true` in .osiris/tools.toml",
        ),
        _ => None,
    }
}

/// The branch whose committed copy of a tool's files a seat's own copy
/// is held to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// A seat that writes to the tree, in a worktree of its own: the
    /// branch merges land on, so a change it has made and not merged is
    /// not run.
    Landing(String),
    /// A seat that never writes to the tree, run in the main checkout
    /// (which is the person's): the branch checked out there, or `HEAD`
    /// where it is on none. That checkout stays behind the branch merges
    /// land on until the phase closes, and the seat cannot bring it
    /// forward, so it is held to what is committed there, which was
    /// merged too.
    CheckedOut(String),
    /// A seat that never writes to the tree, run in a worktree other
    /// than the main checkout: the branch the main checkout is on, as
    /// for [`Held::CheckedOut`], and not the one that worktree is on,
    /// which may hold a commit that has not merged.
    Elsewhere(String),
}

impl Held {
    /// The branch, as git calls it.
    pub fn branch(&self) -> &str {
        match self {
            Self::Landing(branch) | Self::CheckedOut(branch) | Self::Elsewhere(branch) => branch,
        }
    }
}

/// One file a tool runs, as git sees it on the branch the caller is held
/// to and in the caller's worktree: the hash of its content in each, or
/// `None` where it is not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunFile {
    pub path: String,
    pub landed: Option<String>,
    pub here: Option<String>,
}

/// The paths of `files` whose worktree copy is not the landed one: one
/// changed, one missing on either side. A seat is refused the tool while
/// any is left.
pub fn differing(files: &[RunFile]) -> Vec<&str> {
    files
        .iter()
        .filter(|f| f.landed.is_none() || f.here.is_none() || f.landed != f.here)
        .map(|f| f.path.as_str())
        .collect()
}

/// The refusal of tool `name` while `paths` differ from the branch the
/// seat is held to, with what the seat does instead: a seat with a
/// worktree puts the files back, and one that never writes to the tree
/// goes on without the tool, or, in a worktree other than the main
/// checkout, runs it in the main checkout.
pub fn differs_refusal(name: &str, held: &Held, paths: &[&str]) -> CliError {
    let paths = paths.join(", ");
    let (error, next) = match held {
        Held::Landing(base) => (
            format!(
                "refused: tool {name} runs {paths}, which your worktree does not hold as {base} does"
            ),
            format!(
                "a change to a tool's files runs through `ris tool` once it has merged; \
                 to run the tool now, put each file back as {base} has it"
            ),
        ),
        Held::CheckedOut(base) => (
            format!(
                "refused: tool {name} runs {paths}, which the checkout you run in does not hold \
                 as {base} has it committed"
            ),
            format!(
                "go on without the tool: you never write to the tree, and that checkout is the \
                 person's; the tool runs for you once each file is there as {base} has it, and \
                 a file the open phase added is there once the phase has closed"
            ),
        ),
        Held::Elsewhere(base) => (
            format!(
                "refused: tool {name} runs {paths}, which the worktree you run in does not hold \
                 as {base}, the branch the main checkout is on, has it committed"
            ),
            "run the tool in the main checkout, or go on without it: you never write to \
             the tree, and a change to a tool's files is not run for you before it has \
             merged and the main checkout holds it"
                .to_owned(),
        ),
    };
    CliError::Next {
        error: Box::new(CliError::Other(error)),
        next,
    }
}

/// The arguments of `sh` that run `tool` as `name` with `args`: the
/// command with `"$@"` after it, so each argument reaches it as one
/// word, whatever it holds, and is never read by the shell.
pub fn sh_args(name: &str, tool: &ToolConfig, args: &[String]) -> Vec<String> {
    [
        "-c".to_owned(),
        format!("{} \"$@\"", tool.command),
        name.to_owned(),
    ]
    .into_iter()
    .chain(args.iter().cloned())
    .collect()
}

#[cfg(test)]
#[path = "tests/tools.rs"]
mod tests;
