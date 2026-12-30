//! Items: `ris item add`, `phase`, `depend`, `supersede`, `retire`,
//! `retire-request` and `bring-in`, and a seat's `ris claim` and `ris
//! release`.

use itertools::Itertools;
use ris::project::{Appended, CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::{Command, Rework, Tag};
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::RetireKind;
use ris_core::{Event, State, StoreError};

use super::agent_only;
use crate::{ItemAdd, PhaseTag};

/// `ris item add`: a new item in the open phase, in a named phase, or
/// in the backlog, with the checks it must pass.
pub(crate) fn add(p: &Project, actor: &Actor, a: &ItemAdd) -> Result<Output, CliError> {
    let goal = p.text("goal", &a.goal)?;
    if let Some(why) = a.checks.iter().find_map(|c| p.checks.unknown(c)) {
        return Err(CliError::Config(why));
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
        reworks: match (a.reworks, a.no_rework) {
            (Some(item), _) => Rework::Of(item),
            (None, true) => Rework::Disclaimed,
            (None, false) => Rework::Unstated,
        },
        further: a.further,
        by: actor.clone(),
    })?;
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
    let (cited_line, cited_changed) = cited_changed(p, l, item);
    Ok(Output::of(
        std::iter::once(text).chain(cited_line).join("\n"),
        &schema::ItemTagged {
            item,
            phase,
            cited_changed,
        },
    ))
}

/// The files `item`'s goal cites that merged work has changed since it
/// was written, as git in the project gives them now
/// (`ris::cited::changed_since`), with the line that says so where there
/// are any: what a command that plans the item prints after its own
/// line.
fn cited_changed(
    p: &Project,
    l: ris::project::Loaded,
    item: ItemId,
) -> (Option<String>, Option<Vec<schema::CitedChange>>) {
    let l = ris::cited::looked_up(l, &p.root);
    let changed = ris::cited::changed_since(&l, &l.state.items[&item]);
    let line = changed
        .as_deref()
        .and_then(ris::render::cited_line)
        .map(|line| format!("  {line}"));
    (line, changed)
}

/// `ris item depend`: record that an item waits on others, found after
/// it was added.
pub(crate) fn depend(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    on: &[ItemId],
) -> Result<Output, CliError> {
    let (l, events) = p.run(&Command::Depend {
        item,
        on: on.to_vec(),
        by: actor.clone(),
    })?;
    let added = events
        .iter()
        .find_map(|e| match &e.structure {
            Structure::ItemDependencyAdded { depends_on, .. } => Some(depends_on.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let i = &l.state.items[&item];
    let recorded = schema::ItemDepends {
        item,
        added,
        depends_on: i.depends_on.clone(),
        waiting_on: l.state.unlanded_dependencies(i),
        holder: i.state.claimant().cloned(),
    };
    Ok(Output::of(
        ris::render::depend::recorded(&recorded),
        &recorded,
    ))
}

/// `ris item supersede`: replace an item nobody has started with
/// another, and remove the branch of its checkpoint where it has one
/// (`ris::checkpoint::remove`), since no seat will take that work up.
pub(crate) fn supersede(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    by: ItemId,
) -> Result<Output, CliError> {
    p.run(&Command::Supersede {
        item,
        by,
        actor: actor.clone(),
    })?;
    ris::checkpoint::remove(&p.root, item);
    Ok(Output::of(
        format!("{item} superseded by {by}"),
        &schema::Superseded {
            item,
            superseded_by: by,
        },
    ))
}

/// `ris item retire`: take items out of the work for good, for one
/// reason, and remove the branch of each one's checkpoint where it has
/// one (`ris::checkpoint::remove`), since no seat will take that work up.
/// A seat whose claim the retire ends is told by a handoff
/// (`ris::retired`).
pub(crate) fn retire(
    p: &Project,
    actor: &Actor,
    items: &[ItemId],
    reason: &str,
    kind: Option<RetireKind>,
) -> Result<Output, CliError> {
    let reason = p.text("reason", reason)?;
    let (l, events) = p.run(&Command::Retire {
        items: items.to_vec(),
        reason,
        kind,
        actor: actor.clone(),
    })?;
    let named: Vec<ItemId> = items.iter().copied().unique().collect();
    named
        .iter()
        .for_each(|item| ris::checkpoint::remove(&p.root, *item));
    let landing = ris::status::landing_branch(p, &l).ok();
    let told: Vec<String> = ris::retired::claims_ended(&state_before(&l, &events)?, &named)
        .iter()
        .map(|(item, seat)| tell_retired(p, *item, seat, landing.as_deref()))
        .collect();
    Ok(Output::of(
        std::iter::once(format!("retired {}", ris::render::comma_list(&named)))
            .chain(told)
            .join("\n"),
        &schema::Retired { items: named },
    ))
}

/// The state as the log `l` stood before `events`, which a command
/// appended to it.
fn state_before(l: &ris::project::Loaded, events: &[Event]) -> Result<State, CliError> {
    let before = events
        .first()
        .and_then(|first| l.log.iter().position(|e| e.seq == first.seq))
        .unwrap_or(l.log.len());
    State::fold(&l.log[..before]).map_err(|e| StoreError::Inconsistent(e).into())
}

/// Send `seat`, whose claim of `item` a retire ended, the handoff that
/// says so, with `landing`, the branch merges land on where it is known;
/// what `ris item retire` prints of it, or of its failure
/// (`ris::render::retire::claim_ended`).
fn tell_retired(p: &Project, item: ItemId, seat: &AgentName, landing: Option<&str>) -> String {
    let sent = super::message::hand_off(
        p,
        &Appended::none(),
        seat,
        Some(item),
        &ris::retired::handoff(item, landing),
    );
    ris::render::retire::claim_ended(seat, item, sent.map(drop).map_err(|e| e.to_string()))
}

/// `ris item retire-request`: a seat asks the person to retire an item
/// it found nothing left to build in, or with `refuse`, the person
/// refuses that request and its reason goes to the seat. `kind` is why
/// the seat says the item leaves the work; a refusal has none.
pub(crate) fn retire_request(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    reason: &str,
    kind: Option<RetireKind>,
    refuse: bool,
) -> Result<Output, CliError> {
    let reason = p.text("reason", reason)?;
    let actor = actor.clone();
    let command = if refuse {
        Command::RetireRefuse {
            item,
            reason,
            actor,
        }
    } else {
        Command::RetireRequest {
            item,
            reason,
            kind,
            actor,
        }
    };
    let (l, events) = p.run(&command)?;
    let seat = events
        .iter()
        .find_map(|e| match &e.structure {
            Structure::RetireRequested { by, .. } => Some(by.clone()),
            Structure::MessageSent { to, .. } => Some(to.clone()),
            _ => None,
        })
        .expect("a request cites its seat, and a refusal sends it a message");
    let state = l.state.items[&item].state.name();
    let text = if refuse {
        ris::render::retire::refused(&seat, item, state)
    } else {
        ris::render::retire::asked(item)
    };
    Ok(Output::of(
        text,
        &schema::RetireRequestAnswered {
            item,
            refused: refuse,
            seat,
            state: state.to_owned(),
        },
    ))
}

/// `ris item bring-in`: bring a backlog item into the open phase.
pub(crate) fn bring_in(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let (l, _) = p.run(&Command::BringIn {
        item,
        actor: actor.clone(),
    })?;
    let phase = l.state.open_phase().expect("bring-in needs one").id;
    let (cited_line, cited_changed) = cited_changed(p, l, item);
    Ok(Output::of(
        std::iter::once(format!("{item} brought into {phase}"))
            .chain(cited_line)
            .join("\n"),
        &schema::BroughtIn {
            item,
            phase,
            cited_changed,
        },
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
    let l = p.load()?;
    let blamed = ris::blame::last_changed(&l, here, None, path, line.into()..=line.into())
        .map_err(|e| CliError::Other(format!("git blame could not read {at}: {e}")))?;
    let text = match &blamed {
        None => format!("{at} is not committed yet"),
        Some((c, Some(item))) => format!("{at} was last changed by {item}, at commit {c}"),
        Some((c, None)) => format!("{at} was last changed at commit {c}, which is no item's"),
    };
    let (commit, item) = blamed.map_or((None, None), |(c, item)| (Some(c), item));
    Ok(Output::of(
        text,
        &schema::LineChanged {
            path: path.to_owned(),
            line,
            commit,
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
                "`{at}` is not a file and a line\n  next: give them as <path>:<line>, \
                 such as src/main.rs:12"
            ))
        })
}

/// `ris claim`: take an item; what it prints is the seat's brief.
pub(crate) fn claim(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    let agent = agent_only(actor)?;
    ris::hold_back::takes_new_work(p, actor)?;
    let (l, _) = p.run(&Command::Claim {
        item,
        agent: agent.clone(),
    })?;
    let l = ris::cited::looked_up(l, &p.root);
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
    // A record for `ris metrics` to count by. The claim stands and its
    // brief is printed whether or not the record is written; where it is
    // not, what is printed says so.
    let not_recorded = data
        .cited_changed
        .as_ref()
        .filter(|c| !c.is_empty())
        .and_then(|_| {
            p.run(&Command::CitedChangeShow {
                item,
                to: agent.clone(),
            })
            .err()
        })
        .map(|e| e.to_string());
    Ok(Output::of(
        ris::render::item_calls::claim_printed(item, &text, not_recorded.as_deref()),
        &data,
    ))
}

/// `ris release`: return a claimed item to ready.
pub(crate) fn release(p: &Project, actor: &Actor, item: ItemId) -> Result<Output, CliError> {
    p.run(&Command::Release {
        item,
        by: actor.clone(),
    })?;
    Ok(Output::of(
        ris::render::item_calls::released(item),
        &schema::ItemRef { item },
    ))
}

#[cfg(test)]
#[path = "tests/item.rs"]
mod tests;
