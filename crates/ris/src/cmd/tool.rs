//! `ris tool`: the project's own tools (`ris::tools`), listed, or one
//! run by name in the caller's worktree.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris::tools::ToolsConfig;
use ris_core::ids::Actor;

/// `ris tool`: each tool `.osiris/tools.toml` declares, with what it is
/// for. Any role may list them.
pub(crate) fn list(p: &Project) -> Result<Output, CliError> {
    let tools: Vec<schema::ToolEntry> = ToolsConfig::read(&p.root)?
        .tools
        .into_iter()
        .map(|(name, t)| schema::ToolEntry {
            name,
            about: t.about,
            command: t.command,
            reads_only: t.reads_only,
        })
        .collect();
    Ok(Output::of(
        ris::render::tools::list(&tools),
        &schema::Tools::List { tools },
    ))
}

/// `ris tool <name> [arguments]`: run the tool in the caller's worktree
/// and print what it printed. A name the file does not declare is
/// refused with the names it does; a seat whose role never writes to the
/// tree is refused a tool not declared to only read
/// (`ris::tools::refused`); a seat is refused a tool while a file it
/// `runs` differs in its worktree from the branch merges land on
/// (`ris::tools::differing`); a tool that exits other than zero fails,
/// with what it printed.
pub(crate) fn run(
    p: &Project,
    actor: &Actor,
    name: &str,
    args: &[String],
) -> Result<Output, CliError> {
    let tools = ToolsConfig::read(&p.root)?;
    let tool = tools.named(name)?;
    if let Actor::Agent(seat) = actor
        && let Some(role) = p.config.agents.get(&seat.0).map(|a| a.role)
        && let Some(what) = ris::tools::refused(role, tool)
    {
        return Err(CliError::RoleForbids {
            seat: seat.0.clone(),
            role,
            what,
        });
    }
    if matches!(actor, Actor::Agent(_)) && !tool.runs.is_empty() {
        let base = ris::status::landing_branch(p, &p.load()?)?;
        let files = run_files(p, &base, &tool.runs);
        let differing = ris::tools::differing(&files);
        if !differing.is_empty() {
            return Err(ris::tools::differs_refusal(name, &base, &differing));
        }
    }
    let (status, output) = ris::checks::run_sh(&p.work, &ris::tools::sh_args(name, tool, args))?;
    if !status.success() {
        let exit = status.code().map_or_else(
            || "was ended by a signal".to_owned(),
            |c| format!("exited {c}"),
        );
        return Err(CliError::Other(format!(
            "tool {name} {exit}; what it printed:\n{}",
            output.trim_end()
        )));
    }
    let text = output.trim_end().to_owned();
    Ok(Output::of(
        text,
        &schema::Tools::Ran {
            tool: name.to_owned(),
            output,
        },
    ))
}

/// Each of the files a tool `runs`, as git sees it on `base` and in the
/// caller's worktree. Where git cannot say, the file is taken as not
/// there, so it is refused rather than run.
fn run_files(p: &Project, base: &str, runs: &[String]) -> Vec<ris::tools::RunFile> {
    runs.iter()
        .map(|path| ris::tools::RunFile {
            path: path.clone(),
            landed: ris::git::git(
                &p.work,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{base}:{path}"),
                ],
            )
            .ok(),
            here: ris::git::git(&p.work, &["hash-object", "--", path]).ok(),
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/tool.rs"]
mod tests;
