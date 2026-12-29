//! The brief printed by `ris claim`: what an agent needs to start an
//! item, within a fixed size.
//!
//! Three sections, in an order fixed so that what changes least comes
//! first and a provider's prompt cache can reuse the prefix:
//!
//! 1. **rules:** where the agents' rules are and the hash of their
//!    content. They are cited, not inlined: the agent tool already
//!    loads them through its rules file, so inlining would put the same
//!    text in context twice.
//! 2. **project:** the open phase and its goal, and the seat's role.
//! 3. **item:** its goal, checks, dependencies, the messages about it
//!    that the claiming seat did not send, and the decisions that touch
//!    it (raised about it or about an item it depends on, or about an
//!    item either of those replaced).
//!
//! The text form is capped at [`BRIEF_MAX`] bytes. Messages are listed
//! newest first, at most [`BRIEF_MESSAGES`] of them, each cut to the
//! start of its text; the older ones are counted, with where to read
//! them. Where the whole would pass the cap, each dependency's goal is
//! cut to its start first, with where to read it in full; then the
//! decisions, oldest first, with a line saying how many were left out
//! and where to read them. The messages and that line are never cut;
//! the rules, project and the item's own goal are cut only when they
//! alone would fill the cap.

use std::collections::BTreeSet;

use ris_core::ids::{ActionId, Actor, ItemId};
use ris_core::primitives::{ActionState, Decision, DecisionState};
use sha2::{Digest, Sha256};

use crate::project::Loaded;
use crate::schema;

/// The most a brief's text form may take, in bytes.
pub const BRIEF_MAX: usize = 4096;

/// The most messages a brief lists.
pub const BRIEF_MESSAGES: usize = 8;

/// The rules as the brief cites them: a path relative to the project
/// root, or `None` when the project has no rules file and the built-in
/// rules (`ris rules`) are meant; and their content.
pub struct Rules<'a> {
    pub path: Option<&'a str>,
    pub content: &'a str,
}

/// The brief for `item`, claimed by `reader`, a seat with `role`, as
/// text and as JSON.
pub fn brief(
    l: &Loaded,
    item: ItemId,
    reader: &Actor,
    role: &str,
    rules: &Rules,
) -> (String, schema::Brief) {
    let i = &l.state.items[&item];
    let rules_hash = ris_core::ids::encode_hex(&Sha256::digest(rules.content.as_bytes())[..6]);
    // The open phase: an item carried over from an earlier one is
    // worked under the current goal.
    let phase = l
        .state
        .open_phase()
        .or_else(|| i.phase.and_then(|p| l.state.phases.get(&p)))
        .or_else(|| l.state.phases.last().map(|(_, p)| p))
        .expect("an item is claimed in an open phase");
    let phase_goal = l.text(phase.at, "goal");
    let goal = l.text(i.at, "goal");
    let rules_line = match rules.path {
        Some(path) => format!("rules:   {path} ({rules_hash}), loaded by your rules file\n"),
        None => format!("rules:   `ris rules` ({rules_hash}); no rules file in this project\n"),
    };
    // Work another run left unfinished on the item, to build on.
    let checkpoint = crate::checkpoint::standing(l, item);
    let checkpoint_line = checkpoint
        .as_ref()
        .map_or_else(String::new, super::checkpoint_line);
    // Where that work stood when ris took the item from a seat stopped
    // on a usage limit.
    let passed_on = crate::pass_on::standing(l, item);
    let passed_on_lines = passed_on.as_ref().map_or_else(String::new, |p| {
        let earlier = super::earlier_to_take(l, item, reader);
        super::passed_on_lines(p, earlier, i, super::Note::Brief)
    });
    // The cited code merged work has changed since the item was written,
    // to read before building.
    let cited_changed = crate::cited::changed_since(l, i);
    let cited_line = cited_changed
        .as_deref()
        .and_then(super::cited_line)
        .map_or_else(String::new, |line| format!("  {line}\n"));
    let head = format!(
        "{rules_line}project: {} {phase_goal}\n         you are {role}\n\
         item:    {item} {goal}\n{cited_line}{}{checkpoint_line}{passed_on_lines}",
        phase.id,
        super::checks_line(i)
    );
    // Each dependency with its whole goal, and with only the start of it
    // for a brief that would otherwise pass the cap.
    let deps: Vec<(&ItemId, &'static str, &str)> = i
        .depends_on
        .iter()
        .map(|d| {
            let dep = &l.state.items[d];
            (d, dep.state.name(), l.text(dep.at, "goal"))
        })
        .collect();
    let deps_whole: String = deps
        .iter()
        .map(|(d, state, dep_goal)| format!("  depends on {d} ({state}): {dep_goal}\n"))
        .collect();
    let deps_start: String = deps
        .iter()
        .map(|(d, state, dep_goal)| {
            let start = super::progress::goal_start(dep_goal);
            if start == *dep_goal {
                format!("  depends on {d} ({state}): {dep_goal}\n")
            } else {
                format!("  depends on {d} ({state}): {start} (in full: ris show {d})\n")
            }
        })
        .collect();
    let deps_json: Vec<schema::BriefDependency> = deps
        .iter()
        .map(|(d, state, _)| schema::BriefDependency { item: **d, state })
        .collect();

    // Decisions raised about this item or what it depends on, newest
    // first, so a cut drops the oldest.
    // An item stands for every item it replaced, so a decision about a
    // superseded item touches its replacement: each item counts with its
    // lineage, read from the reverse index.
    let touching: BTreeSet<ItemId> = std::iter::once(item)
        .chain(i.depends_on.iter().copied())
        .map(|t| l.state.current(t))
        .flat_map(|t| l.state.lineage(t))
        .collect();
    let ids: BTreeSet<_> = touching
        .iter()
        .flat_map(|t| l.state.decisions_about(*t))
        .copied()
        .collect();
    let decisions: Vec<&Decision> = ids.iter().rev().map(|d| &l.state.decisions[d]).collect();

    // Person actions that touch the item, and whether it waits on them.
    let actions: BTreeSet<_> = touching
        .iter()
        .flat_map(|t| l.state.actions_about(*t))
        .copied()
        .collect();
    let action_lines: Vec<(String, schema::BriefAction)> = actions
        .iter()
        .map(|a| action_line(l, *a, &touching))
        .collect();
    let actions_text: String = (!actions.is_empty())
        .then_some("  person actions:\n")
        .into_iter()
        .chain(action_lines.iter().map(|(line, _)| line.as_str()))
        .collect();
    let actions_json: Vec<schema::BriefAction> =
        action_lines.into_iter().map(|(_, json)| json).collect();

    // What other seats and the person said about the item, newest
    // first: a handoff about it is read where the work starts.
    let about = super::messages_about(l, item, reader);
    let listed = &about[..about.len().min(BRIEF_MESSAGES)];
    let older = (about.len() > listed.len()).then(|| {
        format!(
            "  and {} older message(s): ris show {item}\n",
            about.len() - listed.len()
        )
    });
    let messages_text: String = (!listed.is_empty())
        .then(|| super::MESSAGES_HEADING.to_owned())
        .into_iter()
        .chain(
            listed
                .iter()
                .map(|m| format!("  {}\n", super::message_line(l, m))),
        )
        .chain(older)
        .collect();

    let lines: Vec<String> = decisions.iter().map(|d| decision_line(l, d)).collect();

    let (text, kept) = fit(&Parts {
        item,
        head: &head,
        deps_whole: &deps_whole,
        deps_start: &deps_start,
        actions: &actions_text,
        messages: &messages_text,
        decisions: &lines,
    });

    let decisions_json = decisions
        .iter()
        .take(kept)
        .map(|d| schema::BriefDecision {
            id: d.id,
            state: d.state.name(),
        })
        .collect();
    let data = schema::Brief {
        rules: schema::BriefRules {
            path: rules.path.map(str::to_owned),
            hash: rules_hash,
        },
        project: schema::BriefProject {
            phase: phase.id,
            goal: phase_goal.to_owned(),
            role: role.to_owned(),
        },
        item,
        goal: goal.to_owned(),
        checks: i.checks.clone(),
        depends_on: deps_json,
        actions: actions_json,
        decisions: decisions_json,
        decisions_left_out: lines.len() - kept,
        messages: listed
            .iter()
            .map(|m| schema::BriefMessage {
                id: m.id,
                kind: m.kind,
                from: m.from.clone(),
            })
            .collect(),
        messages_left_out: about.len() - listed.len(),
        checkpoint,
        passed_on,
        cited_changed,
    };
    (text.trim_end().to_owned(), data)
}

/// A person action that touches the item, as the brief lists it, and
/// whether the item waits on it: it blocks where it blocks one of
/// `touching`, the item and what it stands for, and otherwise informs.
fn action_line(
    l: &Loaded,
    a: ActionId,
    touching: &BTreeSet<ItemId>,
) -> (String, schema::BriefAction) {
    let act = &l.state.actions[&a];
    let how = if act.blocks.iter().any(|b| touching.contains(b)) {
        "blocks"
    } else {
        "informs"
    };
    let state = match &act.state {
        ActionState::Open => "open".to_owned(),
        ActionState::Done { at, .. } => match l.log_text(*at, "note") {
            Some(n) => format!("done: {n}"),
            None => "done".to_owned(),
        },
    };
    let line = format!("  {a} ({how}) {} → {state}\n", l.text(act.at, "what"));
    (line, schema::BriefAction { id: a, kind: how })
}

/// A decision that touches the item, as the brief lists it: its question
/// and where it stands.
fn decision_line(l: &Loaded, d: &Decision) -> String {
    let answer = match &d.state {
        DecisionState::Open => "waiting for the person".to_owned(),
        DecisionState::SentBack { .. } => super::decision_standing(l, d),
        DecisionState::Taken { at, .. } => format!(
            "{} ({})",
            super::decision_standing(l, d),
            l.text(*at, "rationale")
        ),
        DecisionState::Superseded(by) => format!("see {by}"),
    };
    format!("  {} {} → {answer}\n", d.id, l.text(d.worded, "question"))
}

/// The parts of a brief's text, in the order it prints them.
struct Parts<'a> {
    /// The item the brief is for.
    item: ItemId,
    /// The rules, the project, and the item with its goal and checks.
    head: &'a str,
    /// The item's dependencies, each with its whole goal.
    deps_whole: &'a str,
    /// The same, each with only the start of its goal.
    deps_start: &'a str,
    /// The person actions that touch the item.
    actions: &'a str,
    /// The messages about it, with the line counting the older ones.
    messages: &'a str,
    /// The decisions that touch it, a line each, newest first.
    decisions: &'a [String],
}

/// The brief's text within [`BRIEF_MAX`] bytes, and how many decisions
/// it lists. Where the whole would pass the cap, what gives way, in
/// order: each dependency's goal, cut to its start; the decisions,
/// oldest first, with a line saying how many were left out and where to
/// read them; and only then the end of the part above the messages, when
/// the item's own goal, the project's or the person actions are long
/// enough to fill the cap alone. The messages and the line pointing to
/// the decisions left out are never cut: room for them is kept first.
fn fit(parts: &Parts) -> (String, usize) {
    let more = |n: usize| format!("  and {n} older decision(s): ris show {}\n", parts.item);
    let header = if parts.decisions.is_empty() {
        ""
    } else {
        "  decisions:\n"
    };
    let whole = parts.head.len()
        + parts.deps_whole.len()
        + parts.actions.len()
        + parts.messages.len()
        + header.len()
        + parts.decisions.iter().map(String::len).sum::<usize>();
    let deps = if whole <= BRIEF_MAX {
        parts.deps_whole
    } else {
        parts.deps_start
    };

    // Room kept for what is never cut: the messages, and the header and
    // pointer of decisions none of which fits.
    let pointer = if parts.decisions.is_empty() {
        0
    } else {
        header.len() + more(parts.decisions.len()).len()
    };
    let kept_room = parts.messages.len() + pointer;
    let whole_above = format!("{}{deps}{}", parts.head, parts.actions);
    let above = if whole_above.len() + kept_room > BRIEF_MAX {
        // Only the parts never shortened reach here: a goal of the item's
        // own or of the project long enough to fill the cap, or many
        // person actions. Cut their end at a character boundary rather
        // than refuse the claim, leaving the kept room after it.
        let cut = (0..=BRIEF_MAX.saturating_sub(kept_room + 4))
            .rev()
            .find(|c| whole_above.is_char_boundary(*c))
            .unwrap_or(0);
        format!("{}...\n", &whole_above[..cut])
    } else {
        whole_above
    };

    // A decision is listed where it, those before it and the pointer to
    // those after it all fit.
    let start = above.len() + parts.messages.len() + header.len();
    let fits = |n: &usize| {
        let left = parts.decisions.len() - n - 1;
        let tail = if left > 0 { more(left).len() } else { 0 };
        let lines: usize = parts.decisions[..=*n].iter().map(String::len).sum();
        start + lines + tail <= BRIEF_MAX
    };
    let kept = (0..parts.decisions.len()).take_while(fits).count();
    let left_out = (kept < parts.decisions.len()).then(|| more(parts.decisions.len() - kept));
    let text = [above.as_str(), parts.messages, header]
        .into_iter()
        .chain(parts.decisions[..kept].iter().map(String::as_str))
        .chain(left_out.as_deref())
        .collect();
    (text, kept)
}

#[cfg(test)]
#[path = "tests/brief.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/brief_of_a_log.rs"]
mod of_a_log_tests;
