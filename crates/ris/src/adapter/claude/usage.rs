//! What a Claude Code run used, read from its stream JSON as this
//! project's run files show the tool writing it, and how its tokens are
//! given to the items the run worked.
//!
//! - A line of type `result` closes each stretch of a run, and a run has
//!   one or several. Its `modelUsage` (by model: `inputTokens`,
//!   `outputTokens`, `cacheReadInputTokens`, `cacheCreationInputTokens`,
//!   `costUSD`) runs on from the start of the session, so the last
//!   result line holds the run's totals, and a stretch's own output
//!   tokens and spend are its result's less the result's before it. Each
//!   result's `num_turns` is its own stretch's, so the turns are summed.
//! - A model message is written on several `assistant` lines that carry
//!   the same `message.id` and `message.usage`, so a message is counted
//!   once, by its id. Its input, cache read and cache write tokens add up
//!   to a closing total; its `output_tokens` do not, since the count on
//!   its lines is not its final one.
//! - A tool's use is a `tool_use` block of an `assistant` line, with an
//!   `id`; its result is a `tool_result` block of a later `user` line,
//!   with that `tool_use_id` and `is_error` true where the call failed (a
//!   command that exited with an error, a refused `ris claim` among
//!   them).

use std::collections::{BTreeMap, BTreeSet};

use ris_core::ids::ItemId;
use ris_core::primitives::{ModelTokens, RunUsage, Share, ShareTo};
use serde_json::Value;

use super::tool_uses;
use crate::adapter::{ItemCall, Used, item_calls};

/// What a run used and how large it was, from its whole output `text`,
/// with its tokens given to the items it worked (`shares`), the items
/// its seat held as it started (`holding`) among them from its first
/// message. A run with no result line is partial: its tokens are summed
/// from its messages, and its output tokens and spend are not given.
/// `None` for an output with neither a result line nor a message that
/// carries a usage.
pub fn run_usage(text: &str, holding: &BTreeSet<ItemId>) -> Option<Used> {
    let records: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    let walk = walk(&records, holding);
    let closing = walk
        .results
        .last()
        .map(|r| &r["modelUsage"])
        .and_then(Value::as_object)
        .filter(|by_model| !by_model.is_empty());
    let (models, partial, turns) = match closing {
        Some(by_model) => (
            closing_models(by_model),
            false,
            Some(
                walk.results
                    .iter()
                    .filter_map(|r| r["num_turns"].as_u64())
                    .sum(),
            ),
        ),
        None if walk.messages.iter().any(|m| m.usage.is_some()) => {
            (message_models(&walk.messages), true, None)
        }
        None => return None,
    };
    let (names, models): (Vec<Option<String>>, Vec<ModelTokens>) = models.into_iter().unzip();
    let shares = shares(&walk, &names, &models, partial);
    let usage = RunUsage {
        partial,
        models,
        turns,
        messages: walk.messages.len() as u64,
        tool_calls: tool_uses(text).len() as u64,
        largest_prompt: walk
            .messages
            .iter()
            .filter_map(|m| m.usage)
            .map(prompt)
            .max(),
        shares,
    };
    // `names` and `models` are the two halves of one list, so a model's
    // name is at its own position.
    Some(Used::new(usage, |n| names[n].clone()))
}

/// One model message of a run, from the first line that carries its id.
struct Message<'a> {
    model: Option<&'a str>,
    /// Its `usage`; `None` where its line carries none.
    usage: Option<&'a Value>,
    /// The items the seat was working when the message began: claimed,
    /// and not yet merged or released.
    items: BTreeSet<ItemId>,
    /// How many result lines came before it: the stretch it is in.
    stretch: usize,
}

/// A run's messages, each once in the order first seen, and its result
/// lines in order.
struct Walk<'a> {
    messages: Vec<Message<'a>>,
    results: Vec<&'a Value>,
}

/// The run read in order. An `assistant` line whose `message.id` an
/// earlier one had is the same message; a line with no id is a message
/// of its own. The items being worked are those `holding` names as the
/// run starts, and change when a call that claims, merges or releases
/// one (`item_calls`) succeeded, as its result shows
/// (`ItemCall::succeeded`).
fn walk<'a>(records: &'a [Value], holding: &BTreeSet<ItemId>) -> Walk<'a> {
    let mut seen = BTreeSet::new();
    let mut calls: BTreeMap<&str, Vec<ItemCall>> = BTreeMap::new();
    let mut open = holding.clone();
    let mut walk = Walk {
        messages: Vec::new(),
        results: Vec::new(),
    };
    for v in records {
        match v["type"].as_str() {
            Some("assistant") => {
                let m = &v["message"];
                calls.extend(calling_uses(m));
                if m["id"].as_str().is_none_or(|id| seen.insert(id)) {
                    walk.messages.push(Message {
                        model: m["model"].as_str(),
                        usage: Some(&m["usage"]).filter(|u| u.is_object()),
                        items: open.clone(),
                        stretch: walk.results.len(),
                    });
                }
            }
            Some("user") => {
                for (id, output, flagged) in tool_results(&v["message"]) {
                    let made = calls.get(id).into_iter().flatten();
                    for call in made.filter(|c| c.succeeded(&output, flagged)) {
                        if call.starts() {
                            open.insert(call.item());
                        } else {
                            open.remove(&call.item());
                        }
                    }
                }
            }
            Some("result") => walk.results.push(v),
            _ => {}
        }
    }
    walk
}

/// The item calls among a message's tool uses, by the use's id: the
/// shell commands that claim, merge or release an item, each command
/// line's in order. A use that makes none is left out.
fn calling_uses(message: &Value) -> Vec<(&str, Vec<ItemCall>)> {
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["type"] == "tool_use" && c["name"] == "Bash")
        .filter_map(|c| {
            let made = item_calls(c["input"]["command"].as_str()?);
            Some((c["id"].as_str()?, made)).filter(|(_, made)| !made.is_empty())
        })
        .collect()
}

/// The tool results a `user` message gives: the id of the tool use each
/// answers, what the command printed, and whether the tool flagged it
/// as an error. What it printed is the result's `content`, a string or
/// a list of text blocks.
fn tool_results(message: &Value) -> Vec<(&str, String, bool)> {
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["type"] == "tool_result")
        .filter_map(|c| {
            let printed = match &c["content"] {
                Value::String(text) => text.clone(),
                Value::Array(blocks) => blocks
                    .iter()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            Some((c["tool_use_id"].as_str()?, printed, c["is_error"] == true))
        })
        .collect()
}

/// A count in `v` under `key`, zero where it is absent.
fn count(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}

/// A spend in US dollars as billionths of one.
fn nano_usd(v: &Value) -> Option<u64> {
    v.as_f64().map(|usd| (usd * 1e9).round() as u64)
}

/// A message's prompt: its input, cache read and cache write tokens.
fn prompt(usage: &Value) -> u64 {
    count(usage, "input_tokens")
        + count(usage, "cache_read_input_tokens")
        + count(usage, "cache_creation_input_tokens")
}

/// The tokens by model from a closing result's `modelUsage`, with each
/// model's name and its spend in billionths of a dollar.
fn closing_models(by_model: &serde_json::Map<String, Value>) -> Vec<(Option<String>, ModelTokens)> {
    by_model
        .iter()
        .map(|(name, u)| {
            let tokens = ModelTokens {
                input: count(u, "inputTokens"),
                output: Some(count(u, "outputTokens")),
                cache_read: count(u, "cacheReadInputTokens"),
                cache_write: count(u, "cacheCreationInputTokens"),
                reasoning_output: None,
                spend_nano_usd: nano_usd(&u["costUSD"]),
            };
            (Some(name.clone()), tokens)
        })
        .collect()
}

/// The tokens by model summed from a partial run's messages that carry
/// a usage, models in the order first seen, with no output tokens and
/// no spend.
fn message_models(messages: &[Message]) -> Vec<(Option<String>, ModelTokens)> {
    let mut models: Vec<(Option<String>, ModelTokens)> = Vec::new();
    for (model, usage) in messages.iter().filter_map(|m| Some((m.model, m.usage?))) {
        let name = model.map(str::to_owned);
        let at = match models.iter().position(|(n, _)| *n == name) {
            Some(at) => at,
            None => {
                models.push((name, ModelTokens::default()));
                models.len() - 1
            }
        };
        add_prompt(&mut models[at].1, usage);
    }
    models
}

/// A message's input, cache read and cache write tokens, added to `t`.
fn add_prompt(t: &mut ModelTokens, usage: &Value) {
    t.input += count(usage, "input_tokens");
    t.cache_read += count(usage, "cache_read_input_tokens");
    t.cache_write += count(usage, "cache_creation_input_tokens");
}

/// Who a stretch's output tokens and spend go to, from its messages:
/// an item where every message of it was that item's alone, overhead
/// where none was any item's, and otherwise shared between every item
/// any of them was.
fn stretch_to(messages: &[&Message]) -> ShareTo {
    let all: BTreeSet<ItemId> = messages
        .iter()
        .flat_map(|m| m.items.iter().copied())
        .collect();
    let alone = |m: &&Message| m.items.len() == 1 && m.items == all;
    match all.first() {
        None => ShareTo::Overhead,
        Some(item) if messages.iter().all(alone) => ShareTo::Item(*item),
        _ => ShareTo::Shared(all.into_iter().collect()),
    }
}

/// A run's tokens given to the items it worked, in the order of
/// `ShareTo`: each message's input, cache read and cache write tokens to
/// the items being worked as it began; each stretch's output tokens and
/// spend as `stretch_to` says, where the run closed. A message after the
/// last result line is in no total and is left out; so is one by a model
/// the totals do not name. Each share has an entry for each of `totals`,
/// with an output and a spend where the totals have them.
fn shares(
    walk: &Walk,
    names: &[Option<String>],
    totals: &[ModelTokens],
    partial: bool,
) -> Vec<Share> {
    let at = |model: Option<&str>| names.iter().position(|n| n.as_deref() == model);
    let empty: Vec<ModelTokens> = totals
        .iter()
        .map(|t| ModelTokens {
            output: t.output.map(|_| 0),
            spend_nano_usd: t.spend_nano_usd.map(|_| 0),
            ..ModelTokens::default()
        })
        .collect();
    let mut shares: BTreeMap<ShareTo, Vec<ModelTokens>> = BTreeMap::new();
    let counted = |m: &&Message| partial || m.stretch < walk.results.len();
    for m in walk.messages.iter().filter(counted) {
        if let (Some(usage), Some(n)) = (m.usage, at(m.model)) {
            let share = shares
                .entry(ShareTo::of(&m.items))
                .or_insert_with(|| empty.clone());
            add_prompt(&mut share[n], usage);
        }
    }
    if !partial {
        add_stretches(&mut shares, walk, names, &empty);
    }
    shares
        .into_iter()
        .map(|(to, models)| Share { to, models })
        .collect()
}

/// Each stretch's output tokens and spend, its result's less the one's
/// before it, added to the share `stretch_to` gives it.
fn add_stretches(
    shares: &mut BTreeMap<ShareTo, Vec<ModelTokens>>,
    walk: &Walk,
    names: &[Option<String>],
    empty: &[ModelTokens],
) {
    let mut before: Vec<(u64, u64)> = vec![(0, 0); names.len()];
    for (j, result) in walk.results.iter().enumerate() {
        let messages: Vec<&Message> = walk.messages.iter().filter(|m| m.stretch == j).collect();
        let share = shares
            .entry(stretch_to(&messages))
            .or_insert_with(|| empty.to_vec());
        for (n, name) in names.iter().enumerate() {
            let u = &result["modelUsage"][name.as_deref().unwrap_or_default()];
            let now = (
                u["outputTokens"].as_u64().unwrap_or(before[n].0),
                nano_usd(&u["costUSD"]).unwrap_or(before[n].1),
            );
            let t = &mut share[n];
            t.output = t.output.map(|o| o + now.0.saturating_sub(before[n].0));
            t.spend_nano_usd = t
                .spend_nano_usd
                .map(|s| s + now.1.saturating_sub(before[n].1));
            before[n] = now;
        }
    }
}

#[cfg(test)]
#[path = "tests/usage.rs"]
mod tests;
