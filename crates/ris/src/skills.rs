//! The skills osiris ships, compiled into `ris` so that a seat on any
//! agent tool reads one the same way, with `ris skill <name>`, whatever
//! its tool has loaded. Each is a folder under `skills/` in the osiris
//! repository holding a `SKILL.md`: front matter with a `name` and a
//! `description`, then the procedure. A test lists the folders and
//! fails when one with a `SKILL.md` is missing here.
//!
//! For the person's own sessions, and a seat that loads the person's
//! setup, `ris skill --install` also writes them into the user skills
//! folder of each agent tool found on PATH, the folder its adapter
//! names (`Adapter::skills_dir`); `ris skill --install --check` and `ris
//! up` say what is missing there or differs, writing nothing.

use std::fs;
use std::io;
use std::path::Path;

use crate::adapter::{self, Adapter};
use crate::config::{Role, RunnerConfig};

/// A skill as shipped: the name of its folder, the text of its
/// `SKILL.md`, and the roles whose seats can follow it. Every `ris` and
/// `git` command the text names is one each of those roles may run,
/// which a test holds against the seats' allow rules.
#[derive(Clone, Copy, Debug)]
pub struct Skill {
    pub name: &'static str,
    pub text: &'static str,
    pub roles: &'static [Role],
}

/// The roles that read history with git: the writing seats, which may
/// run any git command, and the auditor, which may only read with it.
/// An advisor runs `ris` alone, so a skill that reads a change set is
/// not one it can follow.
const READS_GIT: &[Role] = &[Role::Lead, Role::Builder, Role::Auditor];

/// The skills the three reviews of a phase follow, as `ris skill` names
/// them (`crate::reviews::skill`).
pub const REVIEW: &str = "osiris-review";
pub const SECURITY: &str = "osiris-security";
pub const SIMPLIFY: &str = "osiris-simplify";

/// Every skill osiris ships, by name.
pub const SHIPPED: &[Skill] = &[
    Skill {
        name: ris_core::standard::SKILL,
        text: include_str!("../../../skills/osiris-decide/SKILL.md"),
        roles: Role::ALL,
    },
    Skill {
        name: "osiris-onboard",
        text: include_str!("../../../skills/osiris-onboard/SKILL.md"),
        roles: &[Role::Lead, Role::Builder],
    },
    Skill {
        name: REVIEW,
        text: include_str!("../../../skills/osiris-review/SKILL.md"),
        roles: READS_GIT,
    },
    Skill {
        name: SECURITY,
        text: include_str!("../../../skills/osiris-security/SKILL.md"),
        roles: READS_GIT,
    },
    Skill {
        name: SIMPLIFY,
        text: include_str!("../../../skills/osiris-simplify/SKILL.md"),
        roles: READS_GIT,
    },
];

/// Those of `tools`, the names of one agent tool's own tools, that
/// `text` names as tools: a name as a code span of its own, or one
/// followed by the word tool. The names are common words (`Read`,
/// `Write`), so the word alone, as in "Read the diff", names nothing.
pub fn tools_named<'a>(text: &str, tools: &[&'a str]) -> Vec<&'a str> {
    let said = text.split_whitespace().collect::<Vec<_>>().join(" ");
    tools
        .iter()
        .copied()
        .filter(|tool| {
            said.contains(&format!("`{tool}`")) || said.contains(&format!("{tool} tool"))
        })
        .collect()
}

/// The commands of `program` that `text` names: each code span, and
/// each line of a fenced block, that starts with the program's name and
/// a space, without a trailing `#` comment. A span that wraps over a
/// line end is read as one line.
pub fn commands_named(text: &str, program: &str) -> Vec<String> {
    let lead = format!("{program} ");
    let lines: Vec<&str> = text.lines().collect();
    // The lines between fence lines: the first piece and every second
    // after it are prose, the others fenced blocks.
    let pieces: Vec<(usize, &[&str])> = lines
        .split(|line| line.trim_start().starts_with("```"))
        .enumerate()
        .collect();
    let in_pieces = |fenced: bool| {
        pieces
            .iter()
            .filter(move |(n, _)| (n % 2 == 1) == fenced)
            .flat_map(|(_, piece)| piece.iter())
    };
    let fenced = in_pieces(true)
        .map(|line| line.split(" #").next().unwrap_or("").trim())
        .filter(|command| command.starts_with(&lead))
        .map(str::to_owned);
    let prose: String = in_pieces(false)
        .map(|line| format!("{} ", line.trim()))
        .collect();
    // Outside the fences, every second piece between backticks is a span.
    let spans = prose
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| span.starts_with(&lead))
        .map(|span| span.trim().to_owned());
    fenced.chain(spans).collect()
}

impl Skill {
    /// The value of `key` in the front matter: the lines between a
    /// first line of `---` and the next. Each value the skills use is a
    /// plain one on its own line, so no YAML parser is needed; a key
    /// absent, or no front matter at all, gives `None`.
    pub fn front(&self, key: &str) -> Option<&'static str> {
        if self.text.lines().next()?.trim_end() != "---" {
            return None;
        }
        self.text
            .lines()
            .skip(1)
            .take_while(|l| l.trim_end() != "---")
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .map(str::trim)
    }

    /// What the skill is for, from its front matter; empty where it
    /// gives none, which a test refuses for every shipped skill.
    pub fn description(&self) -> &'static str {
        self.front("description").unwrap_or("")
    }
}

/// The shipped skill named `name`.
pub fn named(name: &str) -> Option<&'static Skill> {
    SHIPPED.iter().find(|s| s.name == name)
}

/// The names of the shipped skills, in order, as a refusal lists them.
pub fn names() -> Vec<&'static str> {
    SHIPPED.iter().map(|s| s.name).collect()
}

/// A skill's folder in a tool's skills folder, as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnDisk {
    /// Its `SKILL.md`, where it has one that reads as text.
    pub skill_md: Option<String>,
    /// Whether it holds anything besides `SKILL.md`.
    pub others: bool,
    /// Whether what has the skill's name is not a folder: a plain file,
    /// or a link to one or to nothing.
    pub not_a_folder: bool,
}

/// Where a shipped skill stands in a tool's skills folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// No folder of its name.
    Missing,
    /// A folder of its name that is not the skill as shipped: another
    /// `SKILL.md`, none, or files beside it.
    Differs,
    /// The skill as shipped, and nothing else.
    Current,
    /// Something of its name that is not a folder, which an install
    /// never replaces: it may be the person's own.
    NotAFolder,
}

/// Where `skill` stands, from its folder as read (`None`: no folder).
pub fn standing(skill: &Skill, on_disk: Option<&OnDisk>) -> Standing {
    match on_disk {
        None => Standing::Missing,
        Some(d) if d.not_a_folder => Standing::NotAFolder,
        Some(d) if !d.others && d.skill_md.as_deref() == Some(skill.text) => Standing::Current,
        Some(_) => Standing::Differs,
    }
}

/// One agent tool's skills folder, as the check finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolSkills {
    /// The adapter's name.
    pub tool: &'static str,
    /// The program looked for on PATH.
    pub program: String,
    pub found: bool,
    /// Its user skills folder, under the home directory.
    pub folder: &'static str,
    /// The shipped skills with no folder there; empty when not found.
    pub missing: Vec<&'static str>,
    /// The shipped skills whose folder there is not as shipped.
    pub differs: Vec<&'static str>,
    /// The shipped skills whose name there is held by something that is
    /// not a folder; an install leaves each alone and says so.
    pub blocked: Vec<&'static str>,
}

impl ToolSkills {
    /// Whether every shipped skill is there as shipped (or the tool was
    /// not found, so there is nothing to keep current).
    pub fn current(&self) -> bool {
        self.missing.is_empty() && self.differs.is_empty() && self.blocked.is_empty()
    }

    /// The skills to write: those missing, then those that differ.
    pub fn behind(&self) -> Vec<&'static str> {
        self.missing.iter().chain(&self.differs).copied().collect()
    }
}

/// Read a skill's folder: `None` when nothing has its name.
fn read_folder(dir: &Path) -> io::Result<Option<OnDisk>> {
    if !dir.is_dir() {
        let taken = fs::symlink_metadata(dir).is_ok();
        return Ok(taken.then(|| OnDisk {
            not_a_folder: true,
            ..OnDisk::default()
        }));
    }
    let entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    let skill_md = entries
        .iter()
        .filter(|entry| entry.file_name() == "SKILL.md")
        .map(|entry| fs::read_to_string(entry.path()).ok())
        .next_back()
        .flatten();
    Ok(Some(OnDisk {
        skill_md,
        others: entries.iter().any(|entry| entry.file_name() != "SKILL.md"),
        not_a_folder: false,
    }))
}

/// Each adapter's tool, whether its program is on `path`, and where
/// each shipped skill stands in its skills folder under `home`.
pub fn check(
    home: &Path,
    runner: &RunnerConfig,
    path: Option<&str>,
) -> io::Result<Vec<ToolSkills>> {
    adapter::all()
        .iter()
        .map(|a| check_tool(*a, home, runner, path))
        .collect()
}

fn check_tool(
    a: &dyn Adapter,
    home: &Path,
    runner: &RunnerConfig,
    path: Option<&str>,
) -> io::Result<ToolSkills> {
    let program = a.program(runner);
    let found = crate::preflight::on_path(&program, path);
    let folder = home.join(a.skills_dir());
    // Where each shipped skill stands; none is looked for where the tool
    // was not found.
    let standings: Vec<(&'static str, Standing)> = if found {
        SHIPPED
            .iter()
            .map(|skill| {
                let on_disk = read_folder(&folder.join(skill.name))?;
                Ok((skill.name, standing(skill, on_disk.as_ref())))
            })
            .collect::<io::Result<_>>()?
    } else {
        Vec::new()
    };
    let standing_as = |wanted: Standing| -> Vec<&'static str> {
        standings
            .iter()
            .filter(|(_, s)| *s == wanted)
            .map(|(name, _)| *name)
            .collect()
    };
    Ok(ToolSkills {
        tool: a.name(),
        program,
        found,
        folder: a.skills_dir(),
        missing: standing_as(Standing::Missing),
        differs: standing_as(Standing::Differs),
        blocked: standing_as(Standing::NotAFolder),
    })
}

/// Write the shipped skill `name` into `tool`'s folder under `home`,
/// replacing a folder of its name and leaving every other there alone.
/// The check has already set aside a name held by something that is
/// not a folder, so what is replaced here is only ever a folder.
pub fn install(home: &Path, tool: &ToolSkills, name: &str) -> io::Result<()> {
    let skill = named(name).expect("a shipped skill");
    let dir = home.join(tool.folder).join(name);
    if dir.is_dir() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("SKILL.md"), skill.text)
}

/// The line `ris up` gives when a tool found on PATH is behind on the
/// shipped skills, with the command that puts it right; `None` when
/// none is.
pub fn behind_line(tools: &[ToolSkills]) -> Option<String> {
    let behind: Vec<String> = tools
        .iter()
        .filter(|t| t.found && !t.current())
        .map(|t| format!("{} ({}: {})", t.tool, t.folder, standing_said(t)))
        .collect();
    (!behind.is_empty()).then(|| {
        format!(
            "skills osiris ships are missing or differ for {}\n  next: `ris skill --install` writes them",
            behind.join(", ")
        )
    })
}

/// What is missing and what differs in a tool's folder, in words.
pub fn standing_said(t: &ToolSkills) -> String {
    let part = |names: &[&str], said: &str| {
        (!names.is_empty()).then(|| format!("{} {said}", names.join(", ")))
    };
    [
        part(&t.missing, "missing"),
        part(&t.differs, "not as shipped"),
        part(&t.blocked, "held by something that is not a folder"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("; ")
}

#[cfg(test)]
#[path = "tests/skills.rs"]
mod tests;
