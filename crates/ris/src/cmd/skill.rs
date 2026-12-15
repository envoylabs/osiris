//! `ris skill`: the skills osiris ships, listed, or one printed. It
//! reads no state and changes nothing, so it runs in a project or not
//! and every role may run it. With `--install`, the person's, it writes
//! them into the user skills folder of each agent tool found on PATH;
//! with `--check` added, anyone's, it says what that would write.

use std::path::PathBuf;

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
    if !check && *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: only the person installs skills into an agent tool's folder\n  \
             next: `ris skill <name>` prints a skill for a seat to read"
                .into(),
        ));
    }
    let home = home()?;
    let path = std::env::var("PATH").ok();
    let tools = skills::check(&home, &p.config.runner, path.as_deref())?;
    let mut done = Vec::new();
    for t in &tools {
        let wrote = if check || !t.found {
            Vec::new()
        } else {
            t.behind()
        };
        if !wrote.is_empty() {
            skills::install(&home, t)?;
        }
        done.push((t, wrote));
    }
    Ok(Output::of(
        installed_said(&done, check),
        &schema::Skills::Tools {
            check,
            tools: done
                .iter()
                .map(|(t, wrote)| schema::SkillTool::of(t, wrote))
                .collect(),
        },
    ))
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
fn installed_said(done: &[(&ToolSkills, Vec<&str>)], check: bool) -> String {
    let mut lines = Vec::new();
    for (t, wrote) in done {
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
            format!("{}: wrote {} to ~/{}", t.tool, wrote.join(", "), t.folder)
        };
        lines.push(line);
    }
    if check && done.iter().any(|(t, _)| t.found && !t.current()) {
        lines.push("  next: `ris skill --install` writes them".into());
    }
    lines.join("\n")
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
