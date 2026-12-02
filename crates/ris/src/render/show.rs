//! `ris show <id>`: one record in full.

use ris_core::ids::PhaseId;
use ris_core::primitives::{Decision, Item, ItemState, PhaseState};

use super::{
    Output, action_block, action_json, comma_list, decision_block, decision_json, decision_line,
    item_json, item_line, message_json, phase_line, phase_state_name, shown_state,
};
use crate::project::Loaded;
use crate::schema;
use crate::style;

/// `ris show <id>`: one record in full. `id` is an item, decision,
/// phase or message id; anything else is an error naming the forms.
pub fn show(l: &Loaded, id: &str) -> Result<Output, String> {
    if let Ok(item) = id.parse::<ris_core::ids::ItemId>() {
        let i = l
            .state
            .items
            .get(&item)
            .ok_or_else(|| format!("no item {item}"))?;
        return Ok(show_item(l, i));
    }
    if let Ok(decision) = id.parse::<ris_core::ids::DecisionId>() {
        let d = l
            .state
            .decisions
            .get(&decision)
            .ok_or_else(|| format!("no decision {decision}"))?;
        let data = schema::Decision {
            raised_at_event: Some(d.at),
            ..decision_json(l, d)
        };
        return Ok(Output::of(
            decision_block(l, d).trim_end(),
            &schema::Show::Decision(Box::new(data)),
        ));
    }
    if let Ok(action) = id.parse::<ris_core::ids::ActionId>() {
        let a = l
            .state
            .actions
            .get(&action)
            .ok_or_else(|| format!("no action {action}"))?;
        return Ok(Output::of(
            action_block(l, a).trim_end(),
            &schema::Show::Action(action_json(l, a)),
        ));
    }
    if let Ok(phase) = id.parse::<PhaseId>() {
        let p = l
            .state
            .phases
            .get(&phase)
            .ok_or_else(|| format!("no phase {phase}"))?;
        let items: Vec<&Item> = l
            .state
            .items
            .values()
            .filter(|i| i.phase == Some(phase))
            .collect();
        let mut s = phase_line(l, p);
        for i in &items {
            s.push_str(&format!("  {}\n", item_line(l, i)));
        }
        if let PhaseState::Closed { report } = p.state {
            s.push_str(&format!("report {report}\n"));
        }
        return Ok(Output::of(
            s.trim_end(),
            &schema::Show::Phase(schema::Phase {
                id: p.id,
                goal: l.text(p.at, "goal").to_owned(),
                state: phase_state_name(&p.state),
                items: items.iter().map(|i| item_json(l, i)).collect(),
            }),
        ));
    }
    if let Ok(message) = id.parse::<ris_core::ids::MessageId>() {
        let m = l
            .state
            .messages
            .iter()
            .find(|m| m.id == message)
            .ok_or_else(|| format!("no message {message}"))?;
        return Ok(Output::of(
            format!(
                "{} {:?} from {} to {}{}\n  {}",
                m.id,
                m.kind,
                m.from,
                m.to,
                m.about.map(|i| format!(" about {i}")).unwrap_or_default(),
                l.text(m.at, "body")
            ),
            &schema::Show::Message(message_json(l, m)),
        ));
    }
    Err(format!(
        "`{id}` is not an id; use I-n (item), D-n (decision), P-n (phase), M-n (message) or E-<hash> (evidence); the hyphen is optional"
    ))
}

fn show_item(l: &Loaded, i: &Item) -> Output {
    let mut s = format!(
        "{} {}  ({})\n  {}\n",
        i.id,
        shown_state(l, i),
        match i.phase {
            Some(phase) => format!("phase {phase}"),
            None => "no phase".to_owned(),
        },
        l.text(i.at, "goal")
    );
    s.push_str(&format!(
        "  checks: {}\n",
        if i.checks.is_empty() {
            "none".to_owned()
        } else {
            comma_list(&i.checks)
        }
    ));
    if !i.depends_on.is_empty() {
        let waiting = l.state.unlanded_dependencies(i);
        s.push_str(&format!(
            "  depends on: {}{}\n",
            comma_list(&i.depends_on),
            if waiting.is_empty() {
                " (all merged)".to_owned()
            } else {
                format!(" (waiting on {})", comma_list(&waiting))
            }
        ));
    }
    match &i.state {
        ItemState::Claimed { agent } => s.push_str(&format!("  held by: {agent}\n")),
        ItemState::Blocked { on } => s.push_str(&format!(
            "  blocked on: {}\n",
            on.iter()
                .map(|b| match b {
                    ris_core::primitives::Blocker::Decision(d) => d.to_string(),
                    ris_core::primitives::Blocker::Item(i) => i.to_string(),
                    ris_core::primitives::Blocker::Action(a) => a.to_string(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        )),
        ItemState::Done { evidence } | ItemState::Merged { evidence, .. } => {
            s.push_str(&format!("  evidence: {}\n", comma_list(evidence)));
            if let ItemState::Merged { commit, .. } = &i.state {
                s.push_str(&format!("  commit: {commit}\n"));
            }
        }
        ItemState::Superseded { by } => s.push_str(&format!("  superseded by: {by}\n")),
        ItemState::Retired { at } => {
            s.push_str(&format!("  retired: {}\n", l.text(*at, "reason")));
        }
        ItemState::Ready => {}
    }
    if !i.audited_by.is_empty() {
        s.push_str(&format!("  audited by: {}\n", comma_list(&i.audited_by)));
    }
    let decisions: Vec<&Decision> = l
        .state
        .decisions
        .values()
        .filter(|d| d.about == Some(i.id))
        .collect();
    if !decisions.is_empty() {
        s.push_str("  decisions:\n");
        for d in &decisions {
            s.push_str(&format!("    {}\n", decision_line(l, d)));
        }
    }
    if !i.check_runs.is_empty() {
        s.push_str("  check runs:\n");
        for r in &i.check_runs {
            s.push_str(&format!(
                "    {} {} ({})\n",
                r.check,
                if r.passed {
                    style::passed("passed")
                } else {
                    style::failed("FAILED")
                },
                r.evidence
            ));
        }
    }
    let mut data = item_json(l, i);
    data.decisions = Some(decisions.iter().map(|d| decision_json(l, d)).collect());
    data.check_runs = Some(
        i.check_runs
            .iter()
            .map(|r| schema::CheckRun {
                check: r.check.clone(),
                passed: r.passed,
                evidence: r.evidence,
            })
            .collect(),
    );
    Output::of(s.trim_end(), &schema::Show::Item(Box::new(data)))
}
