//! `ris show <id>`: one record in full.

use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, EvidenceId, ItemId, PhaseId};
use ris_core::primitives::{Item, ItemState, ModelTokens, PhaseState, ShareTo};

use super::{
    Output, action_block, action_json, blocker_id, comma_list, decision_block, decision_json,
    decision_line, item_json, item_line, listed, message_json, message_line, messages_about,
    phase_line, phase_state_name, shown_state,
};
use crate::project::Loaded;
use crate::schema;
use crate::schema::metrics::ItemMetrics;
use crate::style::Styling;

/// `ris show <id>`: one record in full, as `reader` sees it. `id` is an
/// item, decision, phase or message id; anything else is an error
/// listing the forms.
pub fn show(l: &Loaded, id: &str, reader: &Actor, styling: Styling) -> Result<Output, String> {
    if let Ok(item) = id.parse::<ris_core::ids::ItemId>() {
        let i = l
            .state
            .items
            .get(&item)
            .ok_or_else(|| format!("no item {item}"))?;
        return Ok(show_item(l, i, reader, styling));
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
            decision_block(l, d, styling).trim_end(),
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
        let report = match p.state {
            PhaseState::Closed { report } => format!("report {report}\n"),
            PhaseState::Open => String::new(),
        };
        let s = std::iter::once(phase_line(l, p))
            .chain(
                items
                    .iter()
                    .map(|i| format!("  {}\n", item_line(l, i, styling))),
            )
            .chain([report])
            .collect::<String>();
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
                super::about_words(m.about),
                l.text(m.at, "body")
            ),
            &schema::Show::Message(message_json(l, m)),
        ));
    }
    Err(super::ids::not_an_id(id))
}

/// `ris show E-<hash>`: the piece of evidence `id`, whose stored output
/// is `bytes`, printed as it is.
pub fn show_evidence(id: EvidenceId, bytes: &[u8]) -> Output {
    let text = String::from_utf8_lossy(bytes).into_owned();
    Output::of(
        text.trim_end().to_owned(),
        &schema::Show::Evidence(schema::EvidenceContent {
            evidence: id.to_string(),
            content: text.clone(),
        }),
    )
}

/// An item in full, with the messages about it that `reader` did not
/// send.
fn show_item(l: &Loaded, i: &Item, reader: &Actor, styling: Styling) -> Output {
    let head = format!(
        "{} {}  ({})\n  {}\n",
        i.id,
        shown_state(l, i),
        match i.phase {
            Some(phase) => format!("phase {phase}"),
            None => "no phase".to_owned(),
        },
        l.text(i.at, "goal")
    );
    let checks = super::checks_line(i);
    let added_by = format!(
        "  added by: {}\n",
        i.added_by
            .as_ref()
            .map_or_else(|| "not recorded".to_owned(), ToString::to_string)
    );
    let depends = (!i.depends_on.is_empty()).then(|| {
        let waiting = l.state.unlanded_dependencies(i);
        format!(
            "  depends on: {}{}\n",
            comma_list(&i.depends_on),
            if waiting.is_empty() {
                " (all merged)".to_owned()
            } else {
                format!(" (waiting on {})", comma_list(&waiting))
            }
        )
    });
    let carries =
        (!i.carries.is_empty()).then(|| format!("  carries out: {}\n", comma_list(&i.carries)));
    let reworks = i.reworks.map(|r| format!("  reworks: {r}\n"));
    let reworked_by = l.state.reworked_by(i.id);
    let reworked =
        (!reworked_by.is_empty()).then(|| format!("  reworked by: {}\n", comma_list(reworked_by)));
    let audited = (!i.audited_by.is_empty())
        .then(|| format!("  audited by: {}\n", comma_list(&i.audited_by)));
    let checkpoint = crate::checkpoint::standing(l, i.id);
    let checkpoint_line = checkpoint.as_ref().map(super::checkpoint_line);
    let passed_on = crate::pass_on::standing(l, i.id);
    let passed_on_lines = passed_on.as_ref().map(|p| {
        let earlier = super::earlier_to_take(l, i.id, reader);
        super::passed_on_lines(p, earlier, i, super::Note::Whole)
    });
    let decisions = super::decisions_about(l, i.id);
    let decisions_part = listed(
        "  decisions:\n",
        decisions
            .iter()
            .map(|d| format!("    {}\n", decision_line(l, d))),
    );
    let messages = messages_about(l, i.id, reader);
    let messages_part = listed(
        super::MESSAGES_HEADING,
        messages
            .iter()
            .map(|m| format!("    {}\n", message_line(l, m))),
    );
    let runs_part = listed(
        "  check runs:\n",
        i.check_runs.iter().map(|r| {
            format!(
                "    {} {} ({})\n",
                r.check,
                if r.passed {
                    styling.passed("passed")
                } else {
                    styling.failed("FAILED")
                },
                r.evidence
            )
        }),
    );
    let tokens = item_tokens(l, i.id);
    let tokens_part = tokens_block(&tokens);
    let whole = super::metrics::item_metrics(l, i, tokens);
    // The tokens are given beside the metrics, not inside them.
    let item_tokens = whole.tokens;
    let metrics = ItemMetrics {
        tokens: None,
        ..whole
    };
    let cited = crate::cited::changed_since(l, i)
        .as_deref()
        .and_then(super::cited_line)
        .map(|line| format!("  {line}\n"));
    let s: String = std::iter::once(head)
        .chain(cited)
        .chain([checks, added_by])
        .chain(depends)
        .chain(carries)
        .chain(reworks)
        .chain(reworked)
        .chain(state_lines(l, &i.state))
        .chain(checkpoint_line)
        .chain(passed_on_lines)
        .chain(audited)
        .chain([
            decisions_part,
            messages_part,
            runs_part,
            tokens_part,
            super::metrics::item_text(&metrics),
        ])
        .collect();
    let data = schema::Item {
        added_by: i.added_by.clone(),
        reworked_by: Some(reworked_by.to_vec()),
        decisions: Some(decisions.iter().map(|d| decision_json(l, d)).collect()),
        check_runs: Some(
            i.check_runs
                .iter()
                .map(|r| schema::CheckRun {
                    check: r.check.clone(),
                    passed: r.passed,
                    evidence: r.evidence,
                })
                .collect(),
        ),
        messages: Some(messages.iter().map(|m| message_json(l, m)).collect()),
        tokens: item_tokens,
        metrics: Some(metrics),
        checkpoint,
        passed_on,
        ..item_json(l, i)
    };
    Output::of(s.trim_end(), &schema::Show::Item(Box::new(data)))
}

/// What an item's state adds to `ris show`: who holds it, what it is
/// blocked on, its evidence and commit, what superseded it, or why it
/// was retired.
fn state_lines(l: &Loaded, state: &ItemState) -> Vec<String> {
    match state {
        ItemState::Claimed { agent } => vec![format!("  held by: {agent}\n")],
        ItemState::Blocked { on } => vec![format!(
            "  blocked on: {}\n",
            on.iter().map(blocker_id).collect::<Vec<_>>().join(", ")
        )],
        ItemState::Done { evidence } => vec![format!("  evidence: {}\n", comma_list(evidence))],
        ItemState::Merged {
            evidence, commit, ..
        } => vec![
            format!("  evidence: {}\n", comma_list(evidence)),
            format!("  commit: {commit}\n"),
        ],
        ItemState::Superseded { by } => vec![format!("  superseded by: {by}\n")],
        ItemState::Retired { at } => vec![format!("  retired: {}\n", l.text(*at, "reason"))],
        ItemState::Ready => Vec::new(),
    }
}

/// What the runs that worked `item` used on it, as their `run_used`
/// events give it: by seat and model in the order first met in the log,
/// each with the tokens exactly the item's and those shared with other
/// work, summed over the runs.
pub(super) fn item_tokens(l: &Loaded, item: ItemId) -> Vec<schema::ItemTokens> {
    let used = item_uses(l, item);
    used.iter()
        .map(|u| (u.seat, u.model))
        .unique()
        .map(|(seat, model)| {
            let mine: Vec<&ItemUse> = used
                .iter()
                .filter(|u| u.seat == seat && u.model == model)
                .collect();
            let sum = |across: Option<&Vec<ItemId>>| {
                mine.iter()
                    .filter(|u| u.across == across)
                    .map(|u| u.tokens.clone())
                    .reduce(|sum, t| sum.plus(&t))
            };
            let shared = mine
                .iter()
                .filter_map(|u| u.across)
                .unique()
                .filter_map(|items| Some((items.clone(), sum(Some(items))?)))
                .collect();
            TokensRow {
                seat: seat.clone(),
                model,
                exact: sum(None),
                shared,
            }
            .into_json()
        })
        .collect()
}

/// A run's use of tokens on an item: by one seat and one model, given
/// to the item alone or shared `across` several items' work.
struct ItemUse<'a> {
    seat: &'a AgentName,
    model: Option<&'a str>,
    /// `None` for tokens exactly the item's.
    across: Option<&'a Vec<ItemId>>,
    tokens: &'a ModelTokens,
}

/// Each use of tokens on `item` the `run_used` events give, in the
/// order of the log.
fn item_uses(l: &Loaded, item: ItemId) -> Vec<ItemUse<'_>> {
    l.log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::RunUsed { seat, usage, .. } => Some((e.seq, seat, usage)),
            _ => None,
        })
        .flat_map(|(seq, seat, usage)| {
            usage
                .shares
                .iter()
                .filter_map(move |share| {
                    let across = match &share.to {
                        ShareTo::Item(i) if *i == item => None,
                        ShareTo::Shared(items) if items.contains(&item) => Some(items),
                        _ => return None,
                    };
                    Some((share, across))
                })
                .flat_map(move |(share, across)| {
                    share
                        .models
                        .iter()
                        .enumerate()
                        .map(move |(n, tokens)| ItemUse {
                            seat,
                            model: super::used_model(l, seq, n),
                            across,
                            tokens,
                        })
                })
        })
        .collect()
}

/// One seat's and model's tokens on an item, summed.
struct TokensRow<'a> {
    seat: AgentName,
    model: Option<&'a str>,
    /// `None` where no run gave the item any exactly.
    exact: Option<ModelTokens>,
    shared: Vec<(Vec<ItemId>, ModelTokens)>,
}

impl TokensRow<'_> {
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
    let lines = rows.iter().flat_map(|r| {
        std::iter::once(format!(
            "    {} {}: {}\n",
            r.seat,
            r.model.as_deref().unwrap_or("(model not given)"),
            crate::runner::tokens_words(&r.exact)
        ))
        .chain(r.shared.iter().map(|shared| {
            format!(
                "      not divided, used across {} and given to none: {}\n",
                across_words(&shared.items),
                crate::runner::tokens_words(&shared.tokens)
            )
        }))
    });
    std::iter::once(
        "  tokens, by seat and model, summed over the runs that worked it:\n".to_owned(),
    )
    .chain(lines)
    .collect()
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
