//! What `ris init` says: what it made, which starter check it wrote and
//! from which file, or that it wrote none, and what to set next.

use crate::config::CONFIG_FILE;
use crate::project::DIR;
use crate::schema;
use crate::starter_check::{self, CHECK, Starter};

use super::Output;

/// `ris init` in `root`, with the rules inside `.osiris/` where `local`,
/// having written the checks file for `starter`.
pub fn init(root: &str, local: bool, starter: &Starter) -> Output {
    let check = check_said(starter);
    let config = format!("{DIR}/{CONFIG_FILE}");
    let checks = starter_check::path();
    let text = if local {
        format!(
            "initialised .osiris with the rules inside it; nothing tracked changed\n  \
             (.osiris/ and CLAUDE.local.md are excluded in .git/info/exclude;\n   \
             CLAUDE.local.md imports .osiris/OSIRIS.md unless it already existed)\n  \
             check: {check}\n  \
             next: set the denylist and seats in {config} and checks in {checks},\n        \
             then `ris phase open <goal>`"
        )
    } else {
        format!(
            "initialised .osiris and wrote OSIRIS.md (the agents' rules)\n  \
             check: {check}\n  \
             next: point your agents' rules file at OSIRIS.md (for example `@OSIRIS.md` in CLAUDE.md),\n        \
             set the denylist and seats in {config} and checks in {checks},\n        \
             then `ris phase open <goal>`"
        )
    };
    Output::of(
        text,
        &schema::Init {
            root: root.to_owned(),
            local,
            check: match starter {
                Starter::Fits(row) => Some(schema::InitCheck {
                    name: CHECK.to_owned(),
                    command: row.command.to_owned(),
                    from: row.file.to_owned(),
                }),
                Starter::NoProjectFile | Starter::Several(_) => None,
            },
            project_files: match starter {
                Starter::Fits(row) => vec![row.file.to_owned()],
                Starter::NoProjectFile => Vec::new(),
                Starter::Several(files) => files.iter().map(|f| (*f).to_owned()).collect(),
            },
        },
    )
}

/// The starter check `ris init` wrote and the file it was chosen from,
/// or that it wrote none, why, and that the person adds one.
fn check_said(starter: &Starter) -> String {
    let path = starter_check::path();
    match starter {
        Starter::Fits(row) => {
            let needs = row
                .needs
                .map(|needs| format!("\n         it needs {needs}"))
                .unwrap_or_default();
            format!(
                "wrote `{CHECK}` in {path} as `{}`, since {} is in this directory;\n         \
                 edit that file to change it{needs}",
                row.command, row.file
            )
        }
        Starter::NoProjectFile => format!(
            "wrote none in {path}: no {} is in this directory;\n         \
             add the project's own check to that file",
            starter_check::files_listed()
        ),
        Starter::Several(files) => format!(
            "wrote none in {path}: more than one project file is in this directory ({}),\n         \
             and nothing says which the project is built with; add the project's own check to that file",
            starter_check::listed(files, "and")
        ),
    }
}

#[cfg(test)]
#[path = "tests/init.rs"]
mod tests;
