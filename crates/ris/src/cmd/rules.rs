//! `ris rules`: the agents' rules printed, and a rules file checked or
//! rendered from them and the project's own part.

use std::path::Path;

use ris::project::CliError;
use ris::render::Output;
use ris::schema;
use ris_core::ids::Actor;

/// `ris rules --starter <source>`: install the starter rules at
/// `source`, a path from the project's `root`, unless a file is there.
pub(crate) fn starter(root: &Path, actor: &Actor, path: &Path) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other("refused: only the person installs starter rules\n  next: the person runs `ris rules --starter <source>`".into()));
    }
    let source = ris::rules_file::named(path)?;
    let created = ris::rules_file::seed(root, path)?;
    let text = if created {
        format!("wrote the starter rules to {source}")
    } else {
        format!("kept the existing project rules at {source}")
    };
    Ok(Output::of(
        text,
        &schema::Rules::Starter { source, created },
    ))
}

/// `ris rules`: the rules as they are, in a project or not.
pub(crate) fn text() -> Output {
    Output::of(
        ris::project::RULES.trim_end(),
        &schema::Rules::Text {
            rules: ris::project::RULES.to_owned(),
        },
    )
}

/// `ris rules --render <source> --to <to> --check`: say whether the
/// rules file is what the rules and the project's part render, writing
/// nothing. Anyone may run it. Both paths are from the project's `root`.
pub(crate) fn check(root: &Path, source: &Path, to: &Path) -> Result<Output, CliError> {
    let stale = ris::rules_file::stale(root, source, to)?;
    let (source, to) = (ris::rules_file::named(source)?, ris::rules_file::named(to)?);
    if let Some(why) = stale {
        return Err(CliError::CheckFailed {
            lines: vec![
                why,
                format!(
                    "  next: the person runs `ris rules --render {source} --to {to}` and commits the result"
                ),
            ],
        });
    }
    Ok(Output::of(
        format!("{to} is what the rules and {source} render"),
        &schema::Rules::Checked {
            source,
            checked: to,
            current: true,
        },
    ))
}

/// `ris rules --render <source> --to <to>`: write the rules file. A
/// seat never writes its own rules: the person renders them, and reads
/// the change before committing it. Both paths are from the project's
/// `root`.
pub(crate) fn render(
    root: &Path,
    actor: &Actor,
    source: &Path,
    to: &Path,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: only the person renders a rules file; a seat never writes its own rules\n  \
             next: merge the change to the rules or to the project's part; `ris phase close` renders the file into the closing merge"
                .into(),
        ));
    }
    let changed = ris::rules_file::write(root, source, to)?;
    let (source, to) = (ris::rules_file::named(source)?, ris::rules_file::named(to)?);
    Ok(Output::of(
        if changed {
            format!(
                "rendered {to} from the rules and {source}\n  next: read the change with `git diff {to}` and commit it"
            )
        } else {
            format!("{to} is already what the rules and {source} render")
        },
        &schema::Rules::Rendered {
            source,
            rendered: to,
            changed,
        },
    ))
}

#[cfg(test)]
#[path = "tests/rules.rs"]
mod tests;
