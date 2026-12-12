//! Items: `ris item add`, `phase`, `supersede`, `retire` and
//! `bring-in`, and a seat's `ris claim` and `ris release`.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, ItemId, PhaseId};

use super::agent_only;
use crate::{ItemAdd, PhaseTag};

/// `ris item add`: a new item in the open phase, in a named phase, or
/// in the backlog, with the checks it must pass.
pub(crate) fn add(p: &mut Project, actor: &Actor, a: &ItemAdd) -> Result<Output, CliError> {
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
    let (l, _) = p.run(&Command::ItemAdd {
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
    })?;
    let id = *l.state.items.keys().last().expect("just added");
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
    p: &mut Project,
    actor: &Actor,
    item: ItemId,
    phase: Option<PhaseId>,
) -> Result<Output, CliError> {
    let (l, _) = p.run(&Command::Tag {
        item,
        phase,
        actor: actor.clone(),
    })?;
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
    p: &mut Project,
    actor: &Actor,
    item: ItemId,
    by: ItemId,
) -> Result<Output, CliError> {
    p.run(&Command::Supersede {
        item,
        by,
        actor: actor.clone(),
    })?;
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
    p: &mut Project,
    actor: &Actor,
    items: &[ItemId],
    reason: &str,
) -> Result<Output, CliError> {
    let reason = p.text("reason", reason)?;
    p.run(&Command::Retire {
        items: items.to_vec(),
        reason,
        actor: actor.clone(),
    })?;
    let mut named: Vec<ItemId> = Vec::new();
    for i in items {
        if !named.contains(i) {
            named.push(*i);
        }
    }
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
pub(crate) fn bring_in(p: &mut Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let (l, _) = p.run(&Command::BringIn {
        item,
        actor: actor.clone(),
    })?;
    let phase = l.state.open_phase().expect("bring-in needs one").id;
    Ok(Output::of(
        format!("{item} brought into {phase}"),
        &schema::BroughtIn { item, phase },
    ))
}

/// `ris claim`: take an item; what it prints is the seat's brief.
pub(crate) fn claim(p: &mut Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let agent = agent_only(actor)?;
    let (l, _) = p.run(&Command::Claim {
        item,
        agent: agent.clone(),
    })?;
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
pub(crate) fn release(p: &mut Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    p.run(&Command::Release {
        item,
        by: actor.clone(),
    })?;
    Ok(Output::of(
        format!("released {item}; it is ready again"),
        &schema::ItemRef { item },
    ))
}
