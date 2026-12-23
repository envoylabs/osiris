//! Items: `ris item add`, `phase`, `supersede`, `retire` and
//! `bring-in`, and a seat's `ris claim` and `ris release`.

use itertools::Itertools;
use ris::project::{Appended, CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::{Command, Rework, Tag};
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::ItemState;

use super::agent_only;
use super::git::git;
use crate::{ItemAdd, PhaseTag};

/// `ris item add`: a new item in the open phase, in a named phase, or
/// in the backlog, with the checks it must pass.
pub(crate) fn add(p: &Project, actor: &Actor, a: &ItemAdd) -> Result<Output, CliError> {
    let goal = p.text("goal", &a.goal)?;
    for c in &a.checks {
        if !p.checks.checks.contains_key(c) {
            return Err(CliError::Config(format!(
                "check `{c}` is not in .osiris/checks.toml"
            )));
        }
    }
    let tag = match a.phase {
        None => Tag::Open,
        Some(PhaseTag(None)) => Tag::None,
        Some(PhaseTag(Some(phase))) => Tag::Phase(phase),
    };
    may_tag(p, actor, tag)?;
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::ItemAdd {
            goal,
            tag,
            checks: p.checks.for_item(if a.no_checks {
                Some(&[])
            } else if a.checks.is_empty() {
                None
            } else {
                Some(&a.checks)
            }),
            depends_on: a.depends_on.clone(),
            carries: a.carries.clone(),
            reworks: match (a.reworks, a.no_rework) {
                (Some(item), _) => Rework::Of(item),
                (None, true) => Rework::Disclaimed,
                (None, false) => Rework::Unstated,
            },
        },
    )?;
    let id = *l.state.items.last().expect("just added").0;
    let phase = l.state.items[&id].phase;
    let open = l.state.open_phase().map(|o| o.id);
    // Where it went is said when that is not the open phase.
    let text = match phase {
        Some(_) if phase == open => format!("added {id}"),
        Some(phase) => {
            format!("added {id}, tagged for {phase}, which has it when it opens")
        }
        None => format!(
            "added {id} with no phase (the backlog)\n  \
             next: tag it for a phase with `ris item phase {id} <P-n>`"
        ),
    };
    Ok(Output::of(text, &schema::ItemAdded { item: id, phase }))
}

/// A writing seat or an auditor adds to the phase in hand or to the
/// backlog; planning a later phase is the person's and the advisor's.
fn may_tag(p: &Project, actor: &Actor, tag: Tag) -> Result<(), CliError> {
    if let (Tag::Phase(phase), Actor::Agent(seat)) = (tag, actor)
        && let Some(role) = p.config.agents.get(&seat.0).map(|a| a.role)
        && role != ris::config::Role::Advisor
        && p.load()?.state.open_phase().map(|o| o.id) != Some(phase)
    {
        return Err(CliError::RoleForbids {
            seat: seat.0.clone(),
            role,
            what: ris::project::PLANS_PHASES,
        });
    }
    Ok(())
}

/// `ris item phase`: tag an item for a phase, or for none.
pub(crate) fn tag(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    phase: Option<PhaseId>,
) -> Result<Output, CliError> {
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::Tag {
            item,
            phase,
            actor: actor.clone(),
        },
    )?;
    let open = l.state.open_phase().map(|o| o.id);
    let text = match phase {
        Some(phase) if Some(phase) == open => {
            format!("{item} is in {phase}, the open phase")
        }
        Some(phase) => {
            format!("{item} tagged for {phase}, which has it when it opens")
        }
        None => format!("{item} has no phase (the backlog)"),
    };
    Ok(Output::of(text, &schema::ItemTagged { item, phase }))
}

/// `ris item supersede`: replace an item nobody has started with
/// another.
pub(crate) fn supersede(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    by: ItemId,
) -> Result<Output, CliError> {
    p.run(
        &Appended::none(),
        &Command::Supersede {
            item,
            by,
            actor: actor.clone(),
        },
    )?;
    Ok(Output::of(
        format!("{item} superseded by {by}"),
        &schema::Superseded {
            item,
            superseded_by: by,
        },
    ))
}

/// `ris item retire`: take items out of the work for good, for one
/// reason.
pub(crate) fn retire(
    p: &Project,
    actor: &Actor,
    items: &[ItemId],
    reason: &str,
) -> Result<Output, CliError> {
    let reason = p.text("reason", reason)?;
    p.run(
        &Appended::none(),
        &Command::Retire {
            items: items.to_vec(),
            reason,
            actor: actor.clone(),
        },
    )?;
    let named: Vec<ItemId> = items.iter().copied().unique().collect();
    Ok(Output::of(
        format!(
            "retired {}",
            named
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        &schema::Retired { items: named },
    ))
}

/// `ris item bring-in`: bring a backlog item into the open phase.
pub(crate) fn bring_in(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::BringIn {
            item,
            actor: actor.clone(),
        },
    )?;
    let phase = l.state.open_phase().expect("bring-in needs one").id;
    Ok(Output::of(
        format!("{item} brought into {phase}"),
        &schema::BroughtIn { item, phase },
    ))
}

/// `ris item changed <path>:<line>`: the item that last changed a line,
/// from the commit `git blame` gives for it in the current checkout.
pub(crate) fn changed(p: &Project, at: &str) -> Result<Output, CliError> {
    changed_in(p, &std::env::current_dir()?, at)
}

/// [`changed`], with `git blame` run in the checkout `here`.
fn changed_in(p: &Project, here: &std::path::Path, at: &str) -> Result<Output, CliError> {
    let (path, line) = file_line(at)?;
    let range = format!("{line},{line}");
    let blame = git(here, &["blame", "--porcelain", "-L", &range, "--", path])
        .map_err(|e| CliError::Other(format!("git blame could not read {at}: {e}")))?;
    let commit = blamed_commit(&blame);
    let trailer = match commit {
        Some(c) => git(
            here,
            &["log", "-1", "--format=%(trailers:key=Item,valueonly)", c],
        )
        .ok(),
        None => None,
    };
    let l = p.load()?;
    let item = commit.and_then(|c| item_of_commit(&l, c, trailer.as_deref()));
    let text = match (commit, item) {
        (None, _) => format!("{at} is not committed yet"),
        (Some(c), Some(item)) => format!("{at} was last changed by {item}, at commit {c}"),
        (Some(c), None) => format!("{at} was last changed at commit {c}, which is no item's"),
    };
    Ok(Output::of(
        text,
        &schema::LineChanged {
            path: path.to_owned(),
            line,
            commit: commit.map(str::to_owned),
            item,
        },
    ))
}

/// A file and a line from `<path>:<line>`, the line counted from 1.
fn file_line(at: &str) -> Result<(&str, u32), CliError> {
    at.rsplit_once(':')
        .and_then(|(path, line)| Some((path, line.parse::<u32>().ok().filter(|n| *n > 0)?)))
        .filter(|(path, _)| !path.is_empty())
        .ok_or_else(|| {
            CliError::Other(format!(
                "`{at}` is not a file and a line\n  next: name them as <path>:<line>, \
                 such as src/main.rs:12"
            ))
        })
}

/// The commit `git blame --porcelain` names for its first line: the
/// first word of its output. `None` where the line is not committed
/// yet, which blame gives as a commit of zeros.
fn blamed_commit(blame: &str) -> Option<&str> {
    blame
        .split_whitespace()
        .next()
        .filter(|c| !c.bytes().all(|b| b == b'0'))
}

/// The item whose work `commit` is: the item the log records as merged
/// at it, or else the item its `Item:` trailer (`trailer`) names, where
/// that item is merged. A trailer naming an item not merged (a done
/// commit in a seat's worktree) names no item: its work is not merged
/// work, which is what an item that reworks it must name.
fn item_of_commit(l: &ris::project::Loaded, commit: &str, trailer: Option<&str>) -> Option<ItemId> {
    let merged_at = l
        .state
        .items
        .values()
        .find(|i| matches!(&i.state, ItemState::Merged { commit: c, .. } if c.0 == commit));
    merged_at.map(|i| i.id).or_else(|| {
        trailer?
            .lines()
            .find_map(|t| t.trim().parse::<ItemId>().ok())
            .filter(|i| {
                l.state
                    .items
                    .get(i)
                    .is_some_and(|item| matches!(item.state, ItemState::Merged { .. }))
            })
    })
}

/// `ris claim`: take an item; what it prints is the seat's brief.
pub(crate) fn claim(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let agent = agent_only(actor)?;
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::Claim {
            item,
            agent: agent.clone(),
        },
    )?;
    let role = p
        .config
        .agents
        .get(&agent.0)
        .map(|a| a.role.to_string())
        .unwrap_or_default();
    let rules_path = p.rules_path();
    let found = std::fs::read_to_string(&rules_path).ok();
    let shown = rules_path
        .strip_prefix(&p.root)
        .unwrap_or(&rules_path)
        .display()
        .to_string();
    let content = found.as_deref().unwrap_or(ris::project::RULES);
    let (text, data) = ris::render::brief::brief(
        &l,
        item,
        actor,
        &role,
        &ris::render::brief::Rules {
            path: found.as_ref().map(|_| shown.as_str()),
            content,
        },
    );
    Ok(Output::of(format!("claimed {item}\n{text}"), &data))
}

/// `ris release`: return a claimed item to ready.
pub(crate) fn release(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    p.run(
        &Appended::none(),
        &Command::Release {
            item,
            by: actor.clone(),
        },
    )?;
    Ok(Output::of(
        format!("released {item}; it is ready again"),
        &schema::ItemRef { item },
    ))
}

#[cfg(test)]
#[path = "tests/item.rs"]
mod tests;
