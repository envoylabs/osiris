//! `ris audit`: the review queue, a review recorded, and an auditor's
//! judgement of how closely a changed file should be read.

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId};
use ris_core::primitives::RiskLevel;

use super::agent_only;

/// `ris audit`: the review queue, the open phase's items or with `all`
/// every phase's.
pub(crate) fn queue(p: &Project, actor: &Actor, all: bool) -> Result<Output, CliError> {
    let l = p.load()?;
    let scope = render::Scope::of(&l, all);
    Ok(render::audit_queue(&l, actor, scope))
}

/// `ris audit <item>`: record that the seat reviewed it.
pub(crate) fn record(p: &mut Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    p.run(&Command::Audit {
        item,
        by: by.clone(),
    })?;
    Ok(Output::of(
        format!("{item} reviewed by {by}"),
        &schema::Audit::Recorded(schema::Audited { item, by }),
    ))
}

/// `ris audit --file <path> --risk <level> --why <reason>`: record the
/// seat's judgement of a file the open phase changed, for the map.
pub(crate) fn risk(
    p: &mut Project,
    actor: &Actor,
    path: &str,
    level: Option<RiskLevel>,
    why: Option<&str>,
) -> Result<Output, CliError> {
    let (Some(level), Some(why)) = (level, why) else {
        return Err(CliError::Other(
            "a risk judgement needs a level and a reason\n  \
             next: `ris audit --file <path> --risk <low|medium|high> --why \"<one line>\"`"
                .into(),
        ));
    };
    let by = agent_only(actor)?;
    let l = p.load()?;
    let open = l
        .state
        .open_phase()
        .ok_or(ris_core::refusal::Refusal::NoOpenPhase)?
        .id;
    // The judgement is of a change, so the file must be one the
    // open phase changed and the map shows.
    let range = ris::map::range(p, &l, Some(open))?;
    let map = ris::map::survey(p, &l, &range)?;
    if !map
        .nodes
        .iter()
        .any(|n| n.path == *path && n.status != "unchanged")
    {
        return Err(CliError::Other(format!(
            "{open} has no changed file on the map at that path\n  \
             next: `ris map` lists the changed files; give the path as it is written there"
        )));
    }
    p.run(&Command::JudgeRisk {
        by: by.clone(),
        level,
        path: p.text("path", path)?,
        why: p.text("why", why)?,
    })?;
    let word = ris::map::level_word(level);
    Ok(Output::of(
        format!("{path} judged {word} by {by}; `ris map` shows it to the person"),
        &schema::Audit::Risk(schema::RiskRecorded {
            phase: open,
            path: path.to_owned(),
            level,
            seat: by.0,
        }),
    ))
}
