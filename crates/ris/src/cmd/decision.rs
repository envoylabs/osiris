//! Decisions: `ris decision raise`, `explain` and `rewrite`, `ris
//! eli5`, and the person's `ris decide` and `ris decision send-back`.

use itertools::Itertools;
use ris::project::{Appended, CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::Refusal;
use ris_core::command::{Choice, Command, Verdict};
use ris_core::event::Structure;
use ris_core::ids::{Actor, DecisionId, ItemId};
use ris_core::primitives::{DecisionClass, FollowUp};
use ris_core::standard::{Fault, ReaderPoint};
use ris_core::text::Text;

use super::{agent_only, id_list};
use crate::{
    DecisionCase, DecisionExplain, DecisionFollowed, DecisionRaise, DecisionRead, DecisionRewrite,
    DecisionWording,
};

/// `ris eli5`: a decision's full case, written with `styling`.
pub(crate) fn eli5(
    p: &Project,
    decision: DecisionId,
    styling: ris::style::Styling,
) -> Result<Output, CliError> {
    let l = p.load()?;
    let d = l.state.decisions.get(&decision).ok_or(CliError::Refused(
        ris_core::Refusal::UnknownDecision(decision),
    ))?;
    Ok(render::eli5(&l, d, styling))
}

/// `ris decision explain`: attach the full case to an open decision.
pub(crate) fn explain(p: &Project, actor: &Actor, e: &DecisionExplain) -> Result<Output, CliError> {
    let case = case(p, &e.case)?;
    p.run(
        &Appended::none(),
        &Command::Explain {
            decision: e.decision,
            by: actor.clone(),
            summary: case.summary,
            pros: case.pros,
            cons: case.cons,
            why: case.why,
        },
    )?;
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
        why: p.text("why", &c.reason)?,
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
    p: &Project,
    actor: &Actor,
    decision: DecisionId,
    unclear: &str,
) -> Result<Output, CliError> {
    let why = p.text("why", unclear)?;
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::SendBack {
            decision,
            by: actor.clone(),
            why,
        },
    )?;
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
pub(crate) fn rewrite(p: &Project, actor: &Actor, r: &DecisionRewrite) -> Result<Output, CliError> {
    let (question, options) = wording(p, &r.wording)?;
    let case = case(p, &r.case)?;
    p.run(
        &Appended::none(),
        &Command::Rewrite {
            decision: r.decision,
            by: actor.clone(),
            question,
            options,
            recommended: r.wording.recommend,
            summary: case.summary,
            pros: case.pros,
            cons: case.cons,
            why: case.why,
        },
    )?;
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
pub(crate) fn raise(p: &Project, actor: &Actor, d: &DecisionRaise) -> Result<Output, CliError> {
    let class = if d.substantive {
        DecisionClass::Substantive
    } else {
        DecisionClass::Mechanical
    };
    if class == DecisionClass::Mechanical && d.reason.trim().is_empty() {
        return Err(CliError::Other(
            "a mechanical decision needs --reason: it is taken at once".into(),
        ));
    }
    let (question, options) = wording(p, &d.wording)?;
    let rationale = p.text("rationale", &d.reason)?;
    let raised = p.run(
        &Appended::none(),
        &Command::DecisionRaise {
            by: actor.clone(),
            about: d.about,
            class,
            question,
            options,
            recommended: d.wording.recommend,
            rationale,
        },
    );
    let (l, _, _) = match raised {
        Err(CliError::Refused(Refusal::NotAsADecisionIsWritten { faults })) => {
            return Err(refused_as_written(p, actor, faults));
        }
        raised => raised?,
    };
    let id = *l.state.decisions.last().expect("just raised").0;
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

/// The refusal of a decision `actor` raised, for the `faults` in how it
/// is written, once the log records that it was refused: the record is
/// what `ris metrics` counts. Where the record cannot be written, that
/// failure is the error. The raise was refused, so the process has
/// appended nothing before this write.
fn refused_as_written(p: &Project, actor: &Actor, faults: Vec<Fault>) -> CliError {
    let recorded = p.run(
        &Appended::none(),
        &Command::RaiseRefused {
            by: actor.clone(),
            points: faults.iter().map(|fault| fault.point).unique().collect(),
        },
    );
    match recorded {
        Ok(_) => CliError::Refused(Refusal::NotAsADecisionIsWritten { faults }),
        Err(e) => e,
    }
}

/// `ris decision read`: an auditor records its reading of a queued
/// decision, passed or with the points it fails; a failed one goes to
/// the decision's raiser as a finding.
pub(crate) fn read(p: &Project, actor: &Actor, r: &DecisionRead) -> Result<Output, CliError> {
    let by = agent_only(actor)?;
    let verdict = match &r.finding {
        Some(finding) => Verdict::Failed {
            points: r.fails.clone(),
            finding: p.text("body", &finding_body(r.decision, &r.fails, finding))?,
        },
        None => Verdict::Passed,
    };
    let (l, events, _) = p.run(
        &Appended::none(),
        &Command::ReadDecision {
            decision: r.decision,
            by: by.clone(),
            verdict,
        },
    )?;
    let sent = events.iter().find_map(|e| match &e.structure {
        Structure::MessageSent { message, to, .. } => Some((*message, to.clone())),
        _ => None,
    });
    let left = ris::standard::to_read_by(&l, &by).len();
    Ok(Output::of(
        render::decision_read(r.decision, &by, sent.as_ref(), left),
        &schema::DecisionRead {
            decision: r.decision,
            by,
            failed: r.fails.clone(),
            finding: sent.map(|(message, _)| message),
        },
    ))
}

/// What a failed reading of `decision` sends its raiser: the points it
/// fails, as the skill's checklist states them, then the auditor's
/// `finding`, then what the raiser does next.
fn finding_body(decision: DecisionId, fails: &[ReaderPoint], finding: &str) -> String {
    let points = fails
        .iter()
        .map(|point| format!("- {}", point.said()))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "{decision}, as the person will read it, fails the checklist of `ris skill {}`:\n\
         {points}\n{finding}\n\
         next: attach its case again with `ris decision explain {decision}`, opening with the \
         question and each option restated in plain words; it is read again then",
        ris_core::standard::SKILL
    )
}

/// `ris decision follow-ups`: the queue of taken decisions nothing is
/// recorded as following from yet.
pub(crate) fn follow_ups(p: &Project) -> Result<Output, CliError> {
    Ok(render::follow_ups(&p.load()?))
}

/// `ris decision follow`: take a decision's follow-up.
pub(crate) fn follow(p: &Project, actor: &Actor, decision: DecisionId) -> Result<Output, CliError> {
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::FollowUpTake {
            decision,
            by: actor.clone(),
        },
    )?;
    Ok(render::follow_up_ref(
        &l,
        &l.state.decisions[&decision],
        format!(
            "{decision} follow-up taken; `ris eli5 {decision}` gives it in full\n  \
             next: add what carries it out with `ris item add --carries {decision}`, then \
             `ris decision followed {decision} --item I-n`, or `--none --reason \"<why>\"`"
        ),
    ))
}

/// `ris decision unfollow`: give a held follow-up back to the queue.
pub(crate) fn unfollow(
    p: &Project,
    actor: &Actor,
    decision: DecisionId,
) -> Result<Output, CliError> {
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::FollowUpReturn {
            decision,
            by: actor.clone(),
        },
    )?;
    Ok(render::follow_up_ref(
        &l,
        &l.state.decisions[&decision],
        format!("{decision} follow-up given back to the queue"),
    ))
}

/// `ris decision followed`: record the items that carry a decision
/// out, or that none is needed and why.
pub(crate) fn followed(
    p: &Project,
    actor: &Actor,
    f: &DecisionFollowed,
) -> Result<Output, CliError> {
    let why = f.reason.as_deref().map(|w| p.text("why", w)).transpose()?;
    let (l, _, _) = p.run(
        &Appended::none(),
        &Command::FollowUpRecord {
            decision: f.decision,
            by: actor.clone(),
            items: f.items.clone(),
            why,
        },
    )?;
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
/// decisions, written with `styling`, or with `json` print it.
pub(crate) fn queue(
    p: &Project,
    actor: &Actor,
    json: bool,
    styling: ris::style::Styling,
) -> Result<Output, CliError> {
    if json {
        Ok(ris::decide::queue_output(&p.load()?))
    } else {
        ris::decide::walk_stdin(p, actor, styling)
    }
}

/// `ris decide <decision>`: take it, as one of its options (`choose`)
/// or as an answer of the person's own (`other`).
pub(crate) fn decide(
    p: &Project,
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
    let (l, events, _) = p.run(
        &Appended::none(),
        &Command::Decide {
            decision,
            by: actor.clone(),
            chosen,
            rationale,
        },
    )?;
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
