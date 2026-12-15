//! The skills osiris ships, compiled into `ris` so that a seat on any
//! agent tool reads one the same way, with `ris skill <name>`, whatever
//! its tool has loaded. Each is a folder under `skills/` in the osiris
//! repository holding a `SKILL.md`: front matter with a `name` and a
//! `description`, then the procedure. A test lists the folders and
//! fails when one with a `SKILL.md` is missing here.

/// A skill as shipped: the name of its folder and the text of its
/// `SKILL.md`.
#[derive(Clone, Copy, Debug)]
pub struct Skill {
    pub name: &'static str,
    pub text: &'static str,
}

/// Every skill osiris ships, by name.
pub const SHIPPED: &[Skill] = &[Skill {
    name: "osiris-onboard",
    text: include_str!("../../../skills/osiris-onboard/SKILL.md"),
}];

impl Skill {
    /// The value of `key` in the front matter: the lines between a
    /// first line of `---` and the next. Each value the skills use is a
    /// plain one on its own line, so no YAML parser is needed; a key
    /// absent, or no front matter at all, gives `None`.
    pub fn front(&self, key: &str) -> Option<&'static str> {
        let mut lines = self.text.lines();
        if lines.next()?.trim_end() != "---" {
            return None;
        }
        lines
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

#[cfg(test)]
#[path = "tests/skills.rs"]
mod tests;
