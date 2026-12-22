//! `ris skill`: the skills osiris ships, listed, or one printed. It
//! reads no state and changes nothing, so it runs in a project or not
//! and every role may run it. With `--install`, the person's, it writes
//! them into the user skills folder of each agent tool found on PATH;
//! with `--check` added, anyone's, it says what that would write.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris::skills::{self, Skill, ToolSkills};
use ris_core::ids::Actor;

/// `ris skill`: each shipped skill with what it is for.
pub(crate) fn list() -> Output {
    let mut text = String::from("the skills osiris ships; read one with `ris skill <name>`\n");
    for s in skills::SHIPPED {
        text.push_str(&format!("  {}  {}\n", s.name, s.description()));
    }
    Output::of(
        text.trim_end(),
        &schema::Skills::List {
            skills: skills::SHIPPED
                .iter()
                .map(|s| schema::SkillEntry {
                    name: s.name.to_owned(),
                    description: s.description().to_owned(),
                })
                .collect(),
        },
    )
}

/// `ris skill <name>`: the skill's text as shipped. A name that is no
/// skill is refused, naming the skills there are.
pub(crate) fn show(name: &str) -> Result<Output, CliError> {
    let Some(skill) = skills::named(name) else {
        return Err(CliError::Other(format!(
            "refused: osiris ships no skill named {name}; the skills are {}\n  \
             next: `ris skill` lists them with what each is for",
            skills::names().join(", ")
        )));
    };
    Ok(text(skill))
}

/// `ris skill --install [--check]`: for each agent tool, whether its
/// program is on PATH, and for each found what is missing from its
/// user skills folder or differs; without `--check`, those are written.
pub(crate) fn install(p: &Project, actor: &Actor, check: bool) -> Result<Output, CliError> {
    let path = std::env::var("PATH").ok();
    install_in(p, actor, check, &home()?, path.as_deref())
}

/// [`install`], for the agent tools whose programs are on `path` and the
/// skills folders under `home`.
fn install_in(
    p: &Project,
    actor: &Actor,
    check: bool,
    home: &Path,
    path: Option<&str>,
) -> Result<Output, CliError> {
    if !check && *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: only the person installs skills into an agent tool's folder\n  \
             next: `ris skill <name>` prints a skill for a seat to read"
                .into(),
        ));
    }
    let tools = skills::check(home, &p.config.runner, path)?;
    let done: Vec<Done> = tools
        .iter()
        .map(|t| {
            if check || !t.found {
                Done::nothing(t)
            } else {
                write_skills(home, t)
            }
        })
        .collect();
    let said = installed_said(&done, check);
    if !check
        && done
            .iter()
            .any(|d| d.failed.is_some() || !d.tool.blocked.is_empty())
    {
        return Err(CliError::Other(format!(
            "{said}\nrefused: not every skill was written; each tool's line above says what was\n  \
             next: move aside each name said to be held by something that is not a folder \
             (it may be yours), put right what could not be written, then run \
             `ris skill --install` again"
        )));
    }
    Ok(Output::of(
        said,
        &schema::Skills::Tools {
            check,
            tools: done
                .iter()
                .map(|d| schema::SkillTool::of(d.tool, &d.wrote))
                .collect(),
        },
    ))
}

/// What an install did for one tool.
struct Done<'a> {
    tool: &'a ToolSkills,
    /// The skills written, in order.
    wrote: Vec<&'static str>,
    /// The first write that failed, with the skill's path under the
    /// home directory; the skills after it were not tried.
    failed: Option<String>,
}

impl<'a> Done<'a> {
    fn nothing(tool: &'a ToolSkills) -> Self {
        Done {
            tool,
            wrote: Vec::new(),
            failed: None,
        }
    }
}

/// Write each skill `t` is behind on, one at a time, stopping at the
/// first that fails, so what was written is known exactly.
fn write_skills<'a>(home: &Path, t: &'a ToolSkills) -> Done<'a> {
    let mut done = Done::nothing(t);
    for name in t.behind() {
        if let Err(e) = skills::install(home, t, name) {
            done.failed = Some(format!("could not write ~/{}/{name}: {e}", t.folder));
            break;
        }
        done.wrote.push(name);
    }
    done
}

/// The home directory, under which each tool's skills folder is.
fn home() -> Result<PathBuf, CliError> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            CliError::Config(
                "HOME is not set, so no agent tool's skills folder can be found\n  \
                 next: run it again with HOME set to your home directory"
                    .into(),
            )
        })
}

/// What `ris skill --install` says: a line for each tool, then with
/// `--check` the command that writes what is missing.
fn installed_said(done: &[Done], check: bool) -> String {
    let mut lines = Vec::new();
    for d in done {
        let t = d.tool;
        let line = if !t.found {
            format!(
                "{}: {} not found on PATH, nothing written",
                t.tool, t.program
            )
        } else if t.current() {
            format!(
                "{}: every skill in ~/{} is as shipped, nothing written",
                t.tool, t.folder
            )
        } else if check {
            format!(
                "{}: in ~/{}, {}",
                t.tool,
                t.folder,
                skills::standing_said(t)
            )
        } else {
            format!("{}: {}", t.tool, install_said(d))
        };
        lines.push(line);
    }
    if check && done.iter().any(|d| !d.tool.behind().is_empty()) {
        lines.push("  next: `ris skill --install` writes them".into());
    }
    if check && done.iter().any(|d| !d.tool.blocked.is_empty()) {
        lines.push(
            "  next: an install leaves a name held by something that is not a folder alone; \
             move it aside first"
                .into(),
        );
    }
    lines.join("\n")
}

/// What an install did for one tool found and behind: what it wrote,
/// each name it left alone and why, and the write that failed.
fn install_said(d: &Done) -> String {
    let t = d.tool;
    let mut parts = Vec::new();
    if !d.wrote.is_empty() {
        parts.push(format!("wrote {} to ~/{}", d.wrote.join(", "), t.folder));
    }
    for name in &t.blocked {
        parts.push(format!(
            "left ~/{}/{name} alone: it is not a folder",
            t.folder
        ));
    }
    if let Some(failed) = &d.failed {
        parts.push(failed.clone());
    }
    parts.join("; ")
}

fn text(skill: &Skill) -> Output {
    Output::of(
        skill.text.trim_end(),
        &schema::Skills::Text {
            name: skill.name.to_owned(),
            description: skill.description().to_owned(),
            text: skill.text.to_owned(),
        },
    )
}

#[cfg(test)]
#[path = "tests/skill.rs"]
mod tests;
