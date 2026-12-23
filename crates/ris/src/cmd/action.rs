//! Person actions: `ris action raise`, `done` and `check`, and the
//! checks that close an action by themselves.

use std::path::PathBuf;

use ris::checks;
use ris::project::{Appended, CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::command::Command;
use ris_core::ids::{ActionId, Actor, ItemId};

use super::id_list;

/// `ris action raise`: something only the person can do, linked to the
/// items it blocks or informs, with a check that closes it if one is
/// given.
pub(crate) fn raise(
    p: &Project,
    actor: &Actor,
    what: &str,
    done_when: &str,
    blocks: &[ItemId],
    informs: &[ItemId],
    check: Option<&str>,
) -> Result<Output, CliError> {
    // An action is the person's own to-do; the core refuses an
    // agent too, but refusing here first scans no text for it.
    if *actor != Actor::Person {
        return Err(CliError::Refused(
            ris_core::Refusal::RaiseActionIsForThePerson,
        ));
    }
    let check = check.map(|c| p.text("check", c)).transpose()?;
    let (l, events, raised) = p.run(
        &Appended::none(),
        &Command::RaiseAction {
            by: actor.clone(),
            what: p.text("what", what)?,
            done_when: p.text("done_when", done_when)?,
            blocks: blocks.to_vec(),
            informs: informs.to_vec(),
        },
    )?;
    let id = *l.state.actions.last().expect("just raised").0;
    if let Some(check) = check {
        p.run(
            &raised,
            &Command::SetActionCheck {
                action: id,
                by: actor.clone(),
                check,
            },
        )?;
    }
    let blocked: Vec<String> = events
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::ItemBlocked { item, .. } => Some(item.to_string()),
            _ => None,
        })
        .collect();
    let aside = if blocked.is_empty() {
        String::new()
    } else {
        format!("; {} set aside until it is done", blocked.join(", "))
    };
    let text = format!("{id} raised for the person{aside}");
    Ok(Output::of(
        text,
        &schema::ActionRaised {
            action: id,
            blocked,
        },
    ))
}

/// `ris action done`: record a person action done, with evidence or a
/// note.
pub(crate) fn done(
    p: &Project,
    actor: &Actor,
    action: ActionId,
    evidence: &[PathBuf],
    note: Option<&str>,
) -> Result<Output, CliError> {
    let note = note.map(|n| p.text("note", n)).transpose()?;
    let ids = evidence
        .iter()
        .map(|file| p.evidence.put_file(file))
        .collect::<Result<Vec<_>, _>>()?;
    let (_, events, _) = p.run(
        &Appended::none(),
        &Command::ActionDone {
            action,
            by: actor.clone(),
            evidence: ids,
            note,
        },
    )?;
    let ready: Vec<ItemId> = events
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::ItemReady { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    let again = if ready.is_empty() {
        String::new()
    } else {
        format!("; ready again: {}", id_list(&ready))
    };
    let text = format!("{action} done{again}");
    Ok(Output::of(text, &schema::ActionDone { action, ready }))
}

/// `ris action check`: give an open action a check, and run it.
pub(crate) fn check(
    p: &Project,
    actor: &Actor,
    action: ActionId,
    command: &str,
) -> Result<Output, CliError> {
    let (_, _, set) = p.run(
        &Appended::none(),
        &Command::SetActionCheck {
            action,
            by: actor.clone(),
            check: p.text("check", command)?,
        },
    )?;
    let (runs, _) = close_checked(p, &set, actor)?;
    let closed = lines(runs);
    Ok(Output::of(
        if closed.is_empty() {
            format!("{action} has a check now")
        } else {
            closed.join("\n")
        },
        &schema::ActionChecked {
            action,
            checks: closed,
        },
    ))
}

/// What came of running an open action's check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It passed, and the action is recorded done.
    Closed,
    /// It finished and did not pass; the action stays open.
    NotYet,
    /// It ran past the configured limit and was stopped; the action
    /// stays open.
    PastLimit,
}

/// One action's check run: what came of it, and the line that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checked {
    pub(crate) outcome: Outcome,
    pub(crate) line: String,
}

/// The lines of `runs`, in order, for a command that prints what each
/// check did.
pub(crate) fn lines(runs: Vec<Checked>) -> Vec<String> {
    runs.into_iter().map(|c| c.line).collect()
}

/// Run the checks of open person actions, for the person only: their
/// commands are the person's, run with the person's access. A passing
/// check records the action done with its output as evidence; one that
/// fails changes nothing. What came of each, one for each action, and
/// what the process has appended once they ran, `appended` being what
/// it had before.
pub(crate) fn close_checked(
    p: &Project,
    appended: &Appended,
    actor: &Actor,
) -> Result<(Vec<Checked>, Appended), CliError> {
    if *actor != Actor::Person {
        return Ok((Vec::new(), appended.clone()));
    }
    let l = p.load_after(appended)?;
    let open: Vec<(ActionId, String)> = l
        .state
        .actions
        .values()
        .filter(|a| a.state == ris_core::primitives::ActionState::Open)
        .filter_map(|a| a.check.map(|at| (a.id, l.text(at, "check").to_owned())))
        .collect();
    let limit = std::time::Duration::from_secs(p.config.action_check_seconds);
    open.iter().try_fold(
        (Vec::new(), appended.clone()),
        |(runs, appended), (id, check)| {
            let (run, appended) = check_one(p, &appended, *id, check, limit)?;
            Ok((runs.into_iter().chain([run]).collect(), appended))
        },
    )
}

/// Run action `id`'s check, `check`, within `limit`, and record the
/// action done when it passes: what came of it, and what the process
/// has appended after it, `appended` being what it had before.
fn check_one(
    p: &Project,
    appended: &Appended,
    id: ActionId,
    check: &str,
    limit: std::time::Duration,
) -> Result<(Checked, Appended), CliError> {
    match checks::run_limited(&p.root, check, limit)? {
        checks::Limited::TimedOut { kill_fault } => {
            let running = kill_fault.map_or_else(String::new, |fault| {
                format!("\n  what it started may still be running: stopping it failed ({fault})")
            });
            let line = format!(
                "{id}: its check ran past {}s, so it does not pass yet{running}",
                limit.as_secs()
            );
            let outcome = Outcome::PastLimit;
            Ok((Checked { outcome, line }, appended.clone()))
        }
        checks::Limited::Finished(false, _) => Ok((
            Checked {
                outcome: Outcome::NotYet,
                line: format!("{id}: its check does not pass yet"),
            },
            appended.clone(),
        )),
        checks::Limited::Finished(true, output) => {
            let bytes = [format!("$ {check}\n").as_bytes(), &output].concat();
            let evidence = p.evidence.put(&bytes)?;
            let (_, _, appended) = p.run(
                appended,
                &Command::ActionDone {
                    action: id,
                    by: Actor::Person,
                    evidence: vec![evidence],
                    note: Some(p.text("note", "closed by its check")?),
                },
            )?;
            Ok((
                Checked {
                    outcome: Outcome::Closed,
                    line: format!("{id} closed itself: its check passed"),
                },
                appended,
            ))
        }
    }
}

#[cfg(test)]
#[path = "tests/action.rs"]
mod tests;
