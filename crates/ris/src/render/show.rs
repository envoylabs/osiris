//! `ris show <id>`: one record in full.

use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::{Decision, Item, ItemState, ModelTokens, PhaseState, ShareTo};

use super::{
    Output, action_block, action_json, blocker_id, comma_list, decision_block, decision_json,
    decision_line, item_json, item_line, message_json, message_line, messages_about, phase_line,
    phase_state_name, shown_state,
};
use crate::project::Loaded;
use crate::schema;
use crate::style;

/// `ris show <id>`: one record in full, as `reader` sees it. `id` is an
/// item, decision, phase or message id; anything else is an error
/// naming the forms.
pub fn show(l: &Loaded, id: &str, reader: &Actor) -> Result<Output, String> {
    if let Ok(item) = id.parse::<ris_core::ids::ItemId>() {
        let i = l
            .state
            .items
            .get(&item)
            .ok_or_else(|| format!("no item {item}"))?;
        return Ok(show_item(l, i, reader));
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

/// An item in full, with the messages about it that `reader` did not
/// send.
fn show_item(l: &Loaded, i: &Item, reader: &Actor) -> Output {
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
    if !i.carries.is_empty() {
        s.push_str(&format!("  carries out: {}\n", comma_list(&i.carries)));
    }
    if let Some(r) = i.reworks {
        s.push_str(&format!("  reworks: {r}\n"));
    }
    let reworked_by = l.state.reworked_by(i.id);
    if !reworked_by.is_empty() {
        s.push_str(&format!("  reworked by: {}\n", comma_list(reworked_by)));
    }
    match &i.state {
        ItemState::Claimed { agent } => s.push_str(&format!("  held by: {agent}\n")),
        ItemState::Blocked { on } => s.push_str(&format!(
            "  blocked on: {}\n",
            on.iter().map(blocker_id).collect::<Vec<_>>().join(", ")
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
    let messages = messages_about(l, i.id, reader);
    if !messages.is_empty() {
        s.push_str("  messages, newest first; `ris show M-n` gives one in full:\n");
        for m in &messages {
            s.push_str(&format!("    {}\n", message_line(l, m)));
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
    data.reworked_by = Some(reworked_by.to_vec());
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
    data.messages = Some(messages.iter().map(|m| message_json(l, m)).collect());
    let tokens = item_tokens(l, i.id);
    s.push_str(&tokens_block(&tokens));
    let mut metrics = super::metrics::item_metrics(l, i, tokens);
    data.tokens = metrics.tokens.take();
    s.push_str(&super::metrics::item_text(&metrics));
    data.metrics = Some(metrics);
    Output::of(s.trim_end(), &schema::Show::Item(Box::new(data)))
}

/// What the runs that worked `item` used on it, as their `run_used`
/// events give it: by seat and model in the order first met in the log,
/// each with the tokens exactly the item's and those shared with other
/// work, summed over the runs.
pub(super) fn item_tokens(l: &Loaded, item: ItemId) -> Vec<schema::ItemTokens> {
    let mut rows: Vec<TokensRow> = Vec::new();
    for e in &l.log {
        let Structure::RunUsed { seat, usage, .. } = &e.structure else {
            continue;
        };
        for share in &usage.shares {
            let across = match &share.to {
                ShareTo::Item(i) if *i == item => None,
                ShareTo::Shared(items) if items.contains(&item) => Some(items),
                _ => continue,
            };
            for (n, tokens) in share.models.iter().enumerate() {
                let model = l.log_text(e.seq, &format!("model.{n}"));
                let row = match rows
                    .iter()
                    .position(|r| r.seat == *seat && r.model == model)
                {
                    Some(at) => &mut rows[at],
                    None => {
                        rows.push(TokensRow {
                            seat: seat.clone(),
                            model,
                            exact: None,
                            shared: Vec::new(),
                        });
                        rows.last_mut().expect("just pushed")
                    }
                };
                row.add(across, tokens);
            }
        }
    }
    rows.into_iter().map(TokensRow::into_json).collect()
}

/// One seat's and model's tokens on an item while they are summed.
struct TokensRow<'a> {
    seat: AgentName,
    model: Option<&'a str>,
    /// `None` until a run gives the item some exactly.
    exact: Option<ModelTokens>,
    shared: Vec<(Vec<ItemId>, ModelTokens)>,
}

impl TokensRow<'_> {
    /// `tokens` added: to the exact sum, or, used `across` several
    /// items' work, to the sum for those items.
    fn add(&mut self, across: Option<&Vec<ItemId>>, tokens: &ModelTokens) {
        let Some(items) = across else {
            match &mut self.exact {
                Some(t) => t.add(tokens),
                None => self.exact = Some(tokens.clone()),
            }
            return;
        };
        match self.shared.iter_mut().find(|(i, _)| i == items) {
            Some((_, t)) => t.add(tokens),
            None => self.shared.push((items.clone(), tokens.clone())),
        }
    }

    /// The row as `ris show --json` gives it: an item no run gave any
    /// tokens exactly has none of the kinds the tool reported, which
    /// the tokens it shared show, and nothing known of the kinds it did
    /// not report (a spend the tool never gives is null, not zero).
    fn into_json(self) -> schema::ItemTokens {
        let reported = |count: fn(&ModelTokens) -> Option<u64>| {
            self.shared
                .iter()
                .any(|(_, t)| count(t).is_some())
                .then_some(0)
        };
        let none_exactly = ModelTokens {
            output: reported(|t| t.output),
            reasoning_output: reported(|t| t.reasoning_output),
            spend_nano_usd: reported(|t| t.spend_nano_usd),
            ..ModelTokens::default()
        };
        schema::ItemTokens {
            seat: self.seat,
            model: self.model.map(str::to_owned),
            exact: self.exact.unwrap_or(none_exactly),
            shared: self
                .shared
                .into_iter()
                .map(|(items, tokens)| schema::SharedTokens { items, tokens })
                .collect(),
        }
    }
}

/// The lines `ris show I-n` gives for an item's tokens; none where no
/// run gave it any.
fn tokens_block(rows: &[schema::ItemTokens]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let mut s = "  tokens, by seat and model, summed over the runs that worked it:\n".to_owned();
    for r in rows {
        s.push_str(&format!(
            "    {} {}: {}\n",
            r.seat,
            r.model.as_deref().unwrap_or("(model not named)"),
            crate::runner::tokens_words(&r.exact)
        ));
        for shared in &r.shared {
            s.push_str(&format!(
                "      not divided, used across {} and given to none: {}\n",
                across_words(&shared.items),
                crate::runner::tokens_words(&shared.tokens)
            ));
        }
    }
    s
}

/// The work a share of tokens was used across, in words: the items, and
/// for one item alone, that item's work and work that was no item's.
fn across_words(items: &[ItemId]) -> String {
    match items {
        [one] => format!("{one}'s work and work outside any item"),
        _ => comma_list(items),
    }
}

#[cfg(test)]
#[path = "tests/show.rs"]
mod tests;
