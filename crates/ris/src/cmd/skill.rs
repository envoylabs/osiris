//! `ris skill`: the skills osiris ships, listed, or one printed. It
//! reads no state and changes nothing, so it runs in a project or not
//! and every role may run it.

use ris::project::CliError;
use ris::render::Output;
use ris::schema;
use ris::skills::{self, Skill};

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
