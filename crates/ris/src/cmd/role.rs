//! What a seat's role rules out, checked before a command runs.

use ris::project::{CliError, Project};
use ris_core::ids::Actor;

use crate::{Cmd, DecisionCmd, ItemCmd, PhaseCmd, SeatCmd};

/// What a seat's role rules out, checked before anything runs. An
/// auditor reviews and never writes to the tree, so it cannot take,
/// finish or merge an item, and has no worktree. An advisor works
/// beside the person: it reads, adds items, sends messages and raises
/// decisions for the person, follows taken decisions up, and is refused
/// everything else, by a list
/// of what it may do rather than of what it may not, so a command added
/// later is refused to it until it is listed. A lead and a builder may
/// do everything; the core separately refuses anyone auditing an item
/// they authored.
pub(crate) fn forbidden_by_role(p: &Project, actor: &Actor, command: &Cmd) -> Result<(), CliError> {
    use ris::config::Role;
    let role_of = |seat: &str| p.config.agents.get(seat).map(|a| a.role);
    let refuse = |seat: &str, role: Role, what: &'static str| {
        Err(CliError::RoleForbids {
            seat: seat.to_owned(),
            role,
            what,
        })
    };
    if let Cmd::Worktree { seat } = command
        && let Some(role) = role_of(seat)
        && !role.writes()
    {
        return refuse(
            seat,
            role,
            "need a worktree: it reads the main checkout and never writes",
        );
    }
    let Actor::Agent(name) = actor else {
        return Ok(());
    };
    if matches!(
        command,
        Cmd::Audit {
            spot_check: true,
            ..
        } | Cmd::Audit {
            finding: Some(_),
            ..
        }
    ) && let Some(role) = role_of(&name.0)
        && role != Role::Auditor
    {
        return refuse(&name.0, role, "record a spot check or its findings");
    }
    // A risk judgement is the reviewer's: a seat that writes the change
    // does not grade it.
    if let (Cmd::Audit { file: Some(_), .. }, Some(role)) = (command, role_of(&name.0))
        && role != Role::Auditor
    {
        return refuse(
            &name.0,
            role,
            "record a risk judgement: an auditor does, as it reviews the phase",
        );
    }
    // A review of a kind over the phase is the reviewer's too.
    if let (
        Cmd::Audit {
            review: Some(_), ..
        },
        Some(role),
    ) = (command, role_of(&name.0))
        && role != Role::Auditor
    {
        return refuse(
            &name.0,
            role,
            "record a review of the phase: an auditor does, once for each kind",
        );
    }
    // So is the reading of a decision written for the person: the seats
    // that write decisions do not grade them.
    if let (
        Cmd::Decision {
            action: DecisionCmd::Read(_),
        },
        Some(role),
    ) = (command, role_of(&name.0))
        && role != Role::Auditor
    {
        return refuse(
            &name.0,
            role,
            "record the reading of a decision: an auditor does, as it reads the phase's queue",
        );
    }
    // Tagging an item for a phase is planning: the person's, and the
    // advisor's beside them.
    if let (
        Cmd::Item {
            action: ItemCmd::Phase { .. },
        },
        Some(role),
    ) = (command, role_of(&name.0))
        && role != Role::Advisor
    {
        return refuse(&name.0, role, ris::project::PLANS_PHASES);
    }
    // When a phase's work was pushed is the person's to say, and the
    // advisor's beside them: no seat pushes.
    if let (
        Cmd::Phase {
            action: PhaseCmd::Pushed { .. },
        },
        Some(role),
    ) = (command, role_of(&name.0))
        && role != Role::Advisor
    {
        return refuse(
            &name.0,
            role,
            "record a phase's push: the person or the advisor does",
        );
    }
    match role_of(&name.0) {
        Some(Role::Auditor) => match item_work(command) {
            Some(what) => refuse(&name.0, Role::Auditor, what),
            None => Ok(()),
        },
        Some(Role::Advisor) => match advisor_forbids(command) {
            Some(what) => refuse(&name.0, Role::Advisor, what),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn item_work(command: &Cmd) -> Option<&'static str> {
    match command {
        Cmd::Claim { .. } => Some("claim items"),
        Cmd::Done { .. } => Some("finish items"),
        Cmd::Merge { .. } => Some("merge items"),
        Cmd::Checkpoint { .. } => Some("take a checkpoint in: it has no worktree"),
        _ => None,
    }
}

/// What an advisor may not do with `command`, or `None` when it may:
/// read, add an item, record what an item waits on, send a message,
/// raise a substantive decision, explain it and write it again when the
/// person sends it back, follow a taken decision up, as anyone who may
/// add an item may, record a phase's push, and run a tool that only
/// reads. A mechanical decision is taken as it is raised, which is
/// deciding, so an advisor raises only substantive ones.
fn advisor_forbids(command: &Cmd) -> Option<&'static str> {
    if let Some(what) = item_work(command) {
        return Some(what);
    }
    match command {
        Cmd::Ready
        | Cmd::Inbox { .. }
        | Cmd::Show { .. }
        | Cmd::Metrics { .. }
        | Cmd::Summary { .. }
        | Cmd::Report
        | Cmd::Map { html: None, .. }
        | Cmd::Status
        | Cmd::Verify
        | Cmd::Eli5 { .. }
        | Cmd::Rules {
            render: None,
            starter: None,
            ..
        }
        | Cmd::Rules { check: true, .. }
        | Cmd::Skill { install: false, .. }
        | Cmd::Skill { check: true, .. }
        | Cmd::Logs { .. }
        | Cmd::Log { .. }
        | Cmd::Watch { .. }
        | Cmd::Scan { .. }
        // Which tools it may run is the tool's declaration's to say
        // (`ris::tools::refused`), read as the command runs.
        | Cmd::Tool { .. }
        | Cmd::Audit {
            item: None,
            file: None,
            review: None,
            ..
        }
        | Cmd::Send { .. }
        | Cmd::Phase {
            action: PhaseCmd::Pushed { .. },
        }
        | Cmd::Seat {
            action: SeatCmd::Fault { .. },
        }
        | Cmd::Item {
            action:
                ItemCmd::Add(_)
                | ItemCmd::Phase { .. }
                | ItemCmd::Changed { .. }
                | ItemCmd::Depend { .. },
        }
        | Cmd::Decision {
            action:
                DecisionCmd::Explain(_)
                | DecisionCmd::Rewrite(_)
                | DecisionCmd::FollowUps
                | DecisionCmd::Follow { .. }
                | DecisionCmd::Unfollow { .. }
                | DecisionCmd::Followed(_),
        } => None,
        Cmd::Decision {
            action: DecisionCmd::Raise(d),
        } => (!d.substantive)
            .then_some("take a decision: raise it with --substantive, for the person to take"),

        Cmd::Decide { .. } => Some("take decisions"),
        Cmd::Item {
            action: ItemCmd::RetireRequest { .. },
        } => Some("ask for an item's retirement: a writing seat or an auditor does"),
        Cmd::Release { .. } => Some("release items"),
        Cmd::Audit { item: Some(_), .. } => Some("record reviews"),
        Cmd::Audit { file: Some(_), .. } => Some("record risk judgements"),
        Cmd::Check { .. } => Some("run checks"),
        _ => Some("change the harness"),
    }
}

#[cfg(test)]
#[path = "tests/role.rs"]
mod tests;
