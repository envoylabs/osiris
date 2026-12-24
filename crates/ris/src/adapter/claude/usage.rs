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

use std::collections::BTreeSet;

use itertools::Itertools;
use ris_core::ids::ItemId;
use ris_core::primitives::{ModelTokens, RunUsage, Share, ShareTo};
use serde_json::Value;

use super::{blocks, tool_uses_in};
use crate::adapter::{ItemCall, Used, item_calls, json_lines, once_by_id};

/// What a run used and how large it was, from its whole output `text`,
/// with its tokens given to the items it worked (`shares`), the items
/// its seat held as it started (`holding`) among them from its first
/// message. A run with no result line is partial: its tokens are summed
/// from its messages, and its output tokens and spend are not given.
/// `None` for an output with neither a result line nor a message that
/// carries a usage.
pub fn run_usage(text: &str, holding: &BTreeSet<ItemId>) -> Option<Used> {
    let records: Vec<Value> = json_lines(text).collect();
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
    let shares = shares(&walk, &models, partial);
    let usage = RunUsage {
        partial,
        // Taken from `models` by `Used::new`.
        models: Vec::new(),
        turns,
        messages: walk.messages.len() as u64,
        tool_calls: tool_uses_in(&records).len() as u64,
        largest_prompt: walk
            .messages
            .iter()
            .filter_map(|m| m.usage)
            .map(prompt)
            .max(),
        shares,
    };
    Some(Used::new(usage, models))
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
    let of_type = |kind: &'a str| {
        records
            .iter()
            .enumerate()
            .filter(move |(_, v)| v["type"] == kind)
    };
    let changes = item_changes(of_type("assistant"), of_type("user"));
    let results: Vec<usize> = of_type("result").map(|(at, _)| at).collect();
    let open_at = |at: usize| -> BTreeSet<ItemId> {
        changes
            .iter()
            .take_while(|(changed, _)| *changed < at)
            .fold(holding.clone(), |open, (_, call)| {
                if call.starts() {
                    open.into_iter().chain([call.item()]).collect()
                } else {
                    open.into_iter().filter(|i| *i != call.item()).collect()
                }
            })
    };
    let messages = once_by_id(of_type("assistant"), |(_, v)| v["message"]["id"].as_str())
        .map(|(at, v)| {
            let m = &v["message"];
            Message {
                model: m["model"].as_str(),
                usage: Some(&m["usage"]).filter(|u| u.is_object()),
                items: open_at(at),
                stretch: results.partition_point(|r| *r < at),
            }
        })
        .collect();
    Walk {
        messages,
        results: results.iter().map(|at| &records[*at]).collect(),
    }
}

/// The item calls that succeeded, in order, each with the position of
/// the `user` line whose result shows it: a call is one an `assistant`
/// line before that line made, by the tool use's id, the last line before
/// it that made it where several did.
fn item_changes<'a>(
    assistant: impl Iterator<Item = (usize, &'a Value)>,
    user: impl Iterator<Item = (usize, &'a Value)>,
) -> Vec<(usize, ItemCall)> {
    let ordered: Vec<(usize, &str, Vec<ItemCall>)> = assistant
        .flat_map(|(at, v)| {
            calling_uses(&v["message"])
                .into_iter()
                .map(move |(id, made)| (at, id, made))
        })
        .collect();
    let made_before = |id: &str, at: usize| {
        ordered
            .iter()
            .rev()
            .find(|(made_at, made_id, _)| *made_id == id && *made_at < at)
            .map(|(_, _, made)| made.as_slice())
    };
    user.flat_map(|(at, v)| {
        tool_results(&v["message"])
            .into_iter()
            .flat_map(|(id, output, flagged)| {
                made_before(id, at)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(move |c| c.succeeded(&output, flagged))
                    .collect::<Vec<_>>()
            })
            .map(move |call| (at, call))
            .collect::<Vec<_>>()
    })
    .collect()
}

/// The item calls among a message's tool uses, by the use's id: the
/// shell commands that claim, merge or release an item, each command
/// line's in order. A use that makes none is left out.
fn calling_uses(message: &Value) -> Vec<(&str, Vec<ItemCall>)> {
    blocks(message)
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
    blocks(message)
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
    let t = with_prompt(ModelTokens::default(), usage);
    t.input + t.cache_read + t.cache_write
}

/// The key of a model's output tokens in a closing result's
/// `modelUsage`.
const CLOSING_OUTPUT: &str = "outputTokens";
/// The key of a model's spend in US dollars in a closing result's
/// `modelUsage`.
const CLOSING_SPEND: &str = "costUSD";

/// The tokens by model from a closing result's `modelUsage`, with each
/// model's name and its spend in billionths of a dollar.
fn closing_models(by_model: &serde_json::Map<String, Value>) -> Vec<(Option<String>, ModelTokens)> {
    by_model
        .iter()
        .map(|(name, u)| {
            let tokens = ModelTokens {
                input: count(u, "inputTokens"),
                output: Some(count(u, CLOSING_OUTPUT)),
                cache_read: count(u, "cacheReadInputTokens"),
                cache_write: count(u, "cacheCreationInputTokens"),
                reasoning_output: None,
                spend_nano_usd: nano_usd(&u[CLOSING_SPEND]),
            };
            (Some(name.clone()), tokens)
        })
        .collect()
}

/// The tokens by model summed from a partial run's messages that carry
/// a usage, models in the order first seen, with no output tokens and
/// no spend.
fn message_models(messages: &[Message]) -> Vec<(Option<String>, ModelTokens)> {
    let used: Vec<(Option<&str>, &Value)> = messages
        .iter()
        .filter_map(|m| Some((m.model, m.usage?)))
        .collect();
    used.iter()
        .map(|(model, _)| *model)
        .unique()
        .map(|model| {
            let tokens = used
                .iter()
                .filter(|(m, _)| *m == model)
                .fold(ModelTokens::default(), |t, (_, usage)| {
                    with_prompt(t, usage)
                });
            (model.map(str::to_owned), tokens)
        })
        .collect()
}

/// `t` with a message's input, cache read and cache write tokens added.
fn with_prompt(t: ModelTokens, usage: &Value) -> ModelTokens {
    ModelTokens {
        input: t.input + count(usage, "input_tokens"),
        cache_read: t.cache_read + count(usage, "cache_read_input_tokens"),
        cache_write: t.cache_write + count(usage, "cache_creation_input_tokens"),
        ..t
    }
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
/// the totals do not name. Each share has an entry for each of `models`,
/// each a model's name with its totals, with an output and a spend where
/// the totals have them.
fn shares(walk: &Walk, models: &[(Option<String>, ModelTokens)], partial: bool) -> Vec<Share> {
    let at = |model: Option<&str>| models.iter().position(|(n, _)| n.as_deref() == model);
    let empty: Vec<ModelTokens> = models
        .iter()
        .map(|(_, t)| ModelTokens {
            output: t.output.map(|_| 0),
            spend_nano_usd: t.spend_nano_usd.map(|_| 0),
            ..ModelTokens::default()
        })
        .collect();
    let counted = |m: &&Message| partial || m.stretch < walk.results.len();
    let prompts: Vec<(ShareTo, usize, &Value)> = walk
        .messages
        .iter()
        .filter(counted)
        .filter_map(|m| Some((ShareTo::of(&m.items), at(m.model)?, m.usage?)))
        .collect();
    let stretches: Vec<ShareTo> = if partial {
        Vec::new()
    } else {
        (0..walk.results.len())
            .map(|j| {
                let messages: Vec<&Message> =
                    walk.messages.iter().filter(|m| m.stretch == j).collect();
                stretch_to(&messages)
            })
            .collect()
    };
    let owns: Vec<Vec<(u64, u64)>> = models
        .iter()
        .map(|(name, _)| stretch_owns(&walk.results, name.as_deref().unwrap_or_default()))
        .collect();
    let tos: BTreeSet<&ShareTo> = prompts
        .iter()
        .map(|(to, ..)| to)
        .chain(&stretches)
        .collect();
    tos.into_iter()
        .map(|to| {
            let models = empty
                .iter()
                .enumerate()
                .map(|(n, zero)| {
                    let prompted = prompts
                        .iter()
                        .filter(|(by, at, _)| by == to && *at == n)
                        .fold(zero.clone(), |t, (_, _, usage)| with_prompt(t, usage));
                    stretches
                        .iter()
                        .zip(&owns[n])
                        .filter(|(by, _)| *by == to)
                        .fold(prompted, |t, (_, own)| with_stretch(t, *own))
                })
                .collect();
            Share {
                to: to.clone(),
                models,
            }
        })
        .collect()
}

/// Each stretch's own output tokens and spend for the model `name`: its
/// result's totals less the totals of the result before it. A result
/// that gives no total for the model leaves it as the one before it,
/// and before the first result it is zero.
fn stretch_owns(results: &[&Value], name: &str) -> Vec<(u64, u64)> {
    let totals: Vec<(u64, u64)> = (0..results.len())
        .map(|j| {
            let upto = || results[..=j].iter().rev().map(|r| &r["modelUsage"][name]);
            (
                upto().find_map(|u| u[CLOSING_OUTPUT].as_u64()).unwrap_or(0),
                upto()
                    .find_map(|u| nano_usd(&u[CLOSING_SPEND]))
                    .unwrap_or(0),
            )
        })
        .collect();
    std::iter::once(&(0, 0))
        .chain(&totals)
        .zip(&totals)
        .map(|(before, now)| {
            (
                now.0.saturating_sub(before.0),
                now.1.saturating_sub(before.1),
            )
        })
        .collect()
}

/// `t` with a stretch's own output tokens and spend added, where `t`
/// has an output and a spend.
fn with_stretch(t: ModelTokens, (output, spend): (u64, u64)) -> ModelTokens {
    ModelTokens {
        output: t.output.map(|o| o + output),
        spend_nano_usd: t.spend_nano_usd.map(|s| s + spend),
        ..t
    }
}

#[cfg(test)]
#[path = "tests/usage.rs"]
mod tests;
