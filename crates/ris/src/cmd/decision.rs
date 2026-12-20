//! Decisions: `ris decision raise`, `explain` and `rewrite`, `ris
//! eli5`, and the person's `ris decide` and `ris decision send-back`.

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::command::{Choice, Command};
use ris_core::ids::{Actor, DecisionId, ItemId};
use ris_core::primitives::{DecisionClass, FollowUp};
use ris_core::text::Text;

use super::id_list;
use crate::{
    DecisionCase, DecisionExplain, DecisionFollowed, DecisionRaise, DecisionRewrite,
    DecisionWording,
};

/// `ris eli5`: a decision's full case.
pub(crate) fn eli5(p: &Project, decision: DecisionId) -> Result<Output, CliError> {
    let l = p.load()?;
    let d = l.state.decisions.get(&decision).ok_or(CliError::Refused(
        ris_core::Refusal::UnknownDecision(decision),
    ))?;
    Ok(render::eli5(&l, d))
}

/// `ris decision explain`: attach the full case to an open decision.
pub(crate) fn explain(
    p: &mut Project,
    actor: &Actor,
    e: &DecisionExplain,
) -> Result<Output, CliError> {
    let case = case(p, &e.case)?;
    p.run(&Command::Explain {
        decision: e.decision,
        by: actor.clone(),
        summary: case.summary,
        pros: case.pros,
        cons: case.cons,
        why: case.why,
    })?;
    Ok(Output::of(
        format!(
            "{} explained\n  next: `ris eli5 {}` shows it",
            e.decision, e.decision
        ),
        &schema::DecisionRef {
            decision: e.decision,
        },
    ))
}

/// A decision's case as typed, its text checked: what the core's
/// `Explain` and `Rewrite` take.
struct Case {
    summary: Text,
    pros: Vec<(usize, Text)>,
    cons: Vec<(usize, Text)>,
    why: Text,
}

fn case(p: &Project, c: &DecisionCase) -> Result<Case, CliError> {
    Ok(Case {
        summary: p.text("summary", &c.summary)?,
        pros: points(p, "pro", &c.pros)?,
        cons: points(p, "con", &c.cons)?,
        why: p.text("why", &c.why)?,
    })
}

/// A decision's question and options as typed, their text checked.
fn wording(p: &Project, w: &DecisionWording) -> Result<(Text, Vec<Text>), CliError> {
    let question = p.text("question", &w.question)?;
    let options = w
        .options
        .iter()
        .enumerate()
        .map(|(n, o)| p.text(&format!("option.{n}"), o))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((question, options))
}

/// `ris decision send-back`: the person sends an open decision back to
/// its raiser as unclear.
pub(crate) fn send_back(
    p: &mut Project,
    actor: &Actor,
    decision: DecisionId,
    unclear: &str,
) -> Result<Output, CliError> {
    let why = p.text("why", unclear)?;
    let (l, _) = p.run(&Command::SendBack {
        decision,
        by: actor.clone(),
        why,
    })?;
    let raiser = &l.state.decisions[&decision].by;
    Ok(Output::of(
        format!(
            "{decision} sent back to {raiser}, out of your queue until it is written again; \
             what it set aside stays aside"
        ),
        &schema::DecisionRef { decision },
    ))
}

/// `ris decision rewrite`: the raiser writes a decision sent back to it
/// again, and it is back in the person's queue.
pub(crate) fn rewrite(
    p: &mut Project,
    actor: &Actor,
    r: &DecisionRewrite,
) -> Result<Output, CliError> {
    let (question, options) = wording(p, &r.wording)?;
    let case = case(p, &r.case)?;
    p.run(&Command::Rewrite {
        decision: r.decision,
        by: actor.clone(),
        question,
        options,
        recommended: r.wording.recommend,
        summary: case.summary,
        pros: case.pros,
        cons: case.cons,
        why: case.why,
    })?;
    Ok(Output::of(
        format!(
            "{} written again and back in the person's queue\n  next: `ris eli5 {}` shows it",
            r.decision, r.decision
        ),
        &schema::DecisionRef {
            decision: r.decision,
        },
    ))
}

/// The points for or against (`field` is `pro` or `con`) as they are
/// typed, each "<option number>: <text>", as the option and its text.
fn points(p: &Project, field: &str, list: &[String]) -> Result<Vec<(usize, Text)>, CliError> {
    list.iter()
        .map(|raw| {
            let (n, text) = raw
                .split_once(':')
                .and_then(|(n, t)| Some((n.trim().parse::<usize>().ok()?, t.trim())))
                .ok_or_else(|| {
                    CliError::Other(format!(
                        "--{field} takes \"<option number>: <text>\", as in --{field} \"0: cheaper to reverse\""
                    ))
                })?;
            Ok((n, p.text(&format!("option.{n}.{field}"), text)?))
        })
        .collect()
}

/// `ris decision raise`: a mechanical decision is taken at once; a
/// substantive one is queued for the person and sets its item aside.
pub(crate) fn raise(p: &mut Project, actor: &Actor, d: &DecisionRaise) -> Result<Output, CliError> {
    let class = if d.substantive {
        DecisionClass::Substantive
    } else {
        DecisionClass::Mechanical
    };
    if class == DecisionClass::Mechanical && d.rationale.trim().is_empty() {
        return Err(CliError::Other(
            "a mechanical decision needs --rationale: it is taken at once".into(),
        ));
    }
    let (question, options) = wording(p, &d.wording)?;
    let rationale = p.text("rationale", &d.rationale)?;
    let (l, _) = p.run(&Command::DecisionRaise {
        by: actor.clone(),
        about: d.about,
        class,
        question,
        options,
        recommended: d.wording.recommend,
        rationale,
    })?;
    let id = *l.state.decisions.keys().last().expect("just raised");
    let text = match class {
        DecisionClass::Mechanical => format!("{id} taken: option {}", d.wording.recommend),
        DecisionClass::Substantive => format!(
            "{id} queued for the person's review{}",
            d.about
                .map(|i| format!("; {i} is set aside, take another"))
                .unwrap_or_default()
        ),
    };
    Ok(Output::of(text, &schema::DecisionRef { decision: id }))
}

/// `ris decision follow-ups`: the queue of taken decisions nothing is
/// recorded as following from yet.
pub(crate) fn follow_ups(p: &Project) -> Result<Output, CliError> {
    Ok(render::follow_ups(&p.load()?))
}

/// `ris decision follow`: take a decision's follow-up.
pub(crate) fn follow(
    p: &mut Project,
    actor: &Actor,
    decision: DecisionId,
) -> Result<Output, CliError> {
    let (l, _) = p.run(&Command::FollowUpTake {
        decision,
        by: actor.clone(),
    })?;
    Ok(render::follow_up_ref(
        &l,
        &l.state.decisions[&decision],
        format!(
            "{decision} follow-up taken; `ris eli5 {decision}` gives it in full\n  \
             next: add what carries it out with `ris item add --carries {decision}`, then \
             `ris decision followed {decision} --item I-n`, or `--none \"<why>\"`"
        ),
    ))
}

/// `ris decision unfollow`: give a held follow-up back to the queue.
pub(crate) fn unfollow(
    p: &mut Project,
    actor: &Actor,
    decision: DecisionId,
) -> Result<Output, CliError> {
    let (l, _) = p.run(&Command::FollowUpReturn {
        decision,
        by: actor.clone(),
    })?;
    Ok(render::follow_up_ref(
        &l,
        &l.state.decisions[&decision],
        format!("{decision} follow-up given back to the queue"),
    ))
}

/// `ris decision followed`: record the items that carry a decision
/// out, or that none is needed and why.
pub(crate) fn followed(
    p: &mut Project,
    actor: &Actor,
    f: &DecisionFollowed,
) -> Result<Output, CliError> {
    let why = f.none.as_deref().map(|w| p.text("why", w)).transpose()?;
    let (l, _) = p.run(&Command::FollowUpRecord {
        decision: f.decision,
        by: actor.clone(),
        items: f.items.clone(),
        why,
    })?;
    let text = if f.items.is_empty() {
        format!("{} followed up: none needed", f.decision)
    } else {
        format!("{} followed up by {}", f.decision, id_list(&f.items))
    };
    Ok(render::follow_up_ref(
        &l,
        &l.state.decisions[&f.decision],
        text,
    ))
}

/// `ris decide` with no decision: walk the queue of open substantive
/// decisions, or with `json` print it.
pub(crate) fn queue(p: &mut Project, actor: &Actor, json: bool) -> Result<Output, CliError> {
    if json {
        Ok(ris::decide::queue_output(&p.load()?))
    } else {
        ris::decide::walk_stdin(p, actor)
    }
}

/// `ris decide <decision>`: take it, as one of its options (`choose`)
/// or as an answer of the person's own (`other`).
pub(crate) fn decide(
    p: &mut Project,
    actor: &Actor,
    decision: DecisionId,
    choose: Option<usize>,
    other: Option<&str>,
    rationale: &str,
) -> Result<Output, CliError> {
    let rationale = p.text("rationale", rationale)?;
    let chosen = match (choose, other) {
        (Some(n), None) => Choice::Option(n),
        (None, Some(answer)) => Choice::Other(p.text("other", answer)?),
        (None, None) => {
            return Err(CliError::Other(format!(
                "ris decide {decision} needs --choose <option number> or --other \"your own answer\"; `ris decide` alone walks the queue"
            )));
        }
        (Some(_), Some(_)) => unreachable!("clap refuses --choose with --other"),
    };
    let (l, events) = p.run(&Command::Decide {
        decision,
        by: actor.clone(),
        chosen,
        rationale,
    })?;
    let unblocked: Vec<ItemId> = events
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::ItemReady { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    let d = &l.state.decisions[&decision];
    let queued = matches!(d.follow_up, FollowUp::Queued);
    let picked = match choose {
        Some(n) => format!("option {n}"),
        None => "your own answer, recorded as a new option".to_owned(),
    };
    let follow_up = render::taken_follow_up(&l, d, ris::status::follower_running(p, &l));
    Ok(Output::of(
        format!(
            "{decision} taken: {picked}{}{follow_up}",
            if unblocked.is_empty() {
                String::new()
            } else {
                format!("; ready again: {}", id_list(&unblocked))
            },
        ),
        &schema::Decide::Taken {
            decision,
            unblocked,
            carried_by: l.state.carried_by(decision).to_vec(),
            queued,
        },
    ))
}

#[cfg(test)]
#[path = "tests/decision.rs"]
mod tests;
