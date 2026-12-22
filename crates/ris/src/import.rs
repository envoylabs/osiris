//! `ris import <file>`: items and standing decisions from a TOML file.
//!
//! ```toml
//! [[item]]
//! key = "auth"                  # optional; names it for `depends`
//! goal = "Add login"
//! checks = ["test"]            # optional; absent means every declared check,
//!                               # [] means none (done on attached evidence)
//! depends = ["I-3"]             # earlier keys in this file, or existing ids
//! reworks = "I-2"               # optional; the merged item whose work it
//!                               # corrects, as `ris item add --reworks`;
//!                               # or: no_rework = true, where its goal
//!                               # names a finding about merged work and
//!                               # it corrects none of it, as
//!                               # `ris item add --no-rework`
//!
//! [[decision]]
//! question = "Which database?"
//! options = ["sqlite", "postgres"]
//! answer = 0                    # or: other = "an answer outside the options"
//! rationale = "Why it was decided"
//!
//! [[decision]]                  # no answer: an open question
//! question = "Which runner first?"
//! options = ["runner-a", "runner-b"]
//! recommend = 0
//! rationale = "Why it is open, and what the recommendation rests on"
//! ```
//!
//! The whole file is validated first: every text field scanned under
//! the policy, every check declared, every dependency resolved,
//! every answer in range. The commands the file comes to are then put
//! to the core, each applied to the state the ones before it leave, so
//! that what the core would refuse when the file is written (an item
//! whose goal names a finding about merged work and does not say whether
//! it corrects that work, a dependency on a retired item) is a problem
//! of the file as well. Only a file with no problems is written, so a
//! bad entry anywhere means nothing is imported. A decision with an
//! `answer` or `other` is a standing decision, recorded as taken by the
//! person. One with neither is an open question: it is raised as a
//! substantive decision and waits in the person's queue, so a project's
//! open questions come in without a guessed answer. Importing needs the
//! person's seat either way. An item or decision whose text matches
//! one already in the log, or an earlier one in the file, is refused.

use serde::Deserialize;

use ris_core::command::{Choice, Command, Rework, apply, seal};
use ris_core::event::Salt;
use ris_core::ids::{Actor, DecisionId, ItemId};
use ris_core::primitives::DecisionClass;
use ris_core::refusal::Refusal;
use ris_core::state::State;
use ris_core::text::{Policy, Text};

use crate::config::ChecksConfig;
use crate::project::Loaded;

/// What the log already holds, by normalised text, so an import cannot
/// record the same item or decision twice. Exact matching after
/// normalisation only: a reworded duplicate gets through, which is why
/// the onboarding skill reads the log before drafting.
#[derive(Default)]
pub struct Recorded {
    goals: Vec<(String, ItemId)>,
    questions: Vec<(String, DecisionId)>,
}

/// Lowercase, whitespace collapsed, trailing punctuation dropped.
fn normalise(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .trim_end_matches(['.', '?', '!', ';', ':'])
        .to_owned()
}

impl Recorded {
    pub fn from(l: &Loaded) -> Self {
        Self {
            goals: l
                .state
                .items
                .values()
                .map(|i| (normalise(l.text(i.at, "goal")), i.id))
                .collect(),
            questions: l
                .state
                .decisions
                .values()
                .map(|d| (normalise(l.text(d.worded, "question")), d.id))
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    item: Vec<RawItem>,
    #[serde(default)]
    decision: Vec<RawDecision>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    key: Option<String>,
    goal: String,
    /// Absent: every declared check. `[]`: none, done on evidence.
    checks: Option<Vec<String>>,
    #[serde(default)]
    depends: Vec<String>,
    /// The merged item whose work this one corrects, by its id.
    reworks: Option<String>,
    /// Its goal names a finding about merged work, and it corrects none.
    #[serde(default)]
    no_rework: bool,
}

/// What an item of the file says of the merged work it corrects, from
/// its `reworks` and `no_rework` keys, or the problem with the two.
fn rework(it: &RawItem, state: &State) -> Result<Rework, String> {
    match (&it.reworks, it.no_rework) {
        (Some(_), true) => Err("give `reworks` or `no_rework`, not both".to_owned()),
        (Some(r), false) => r
            .parse::<ItemId>()
            .ok()
            .filter(|id| state.items.contains_key(id))
            .map(Rework::Of)
            .ok_or_else(|| format!("reworks `{r}`, which is not an existing item")),
        (None, true) => Ok(Rework::Disclaimed),
        (None, false) => Ok(Rework::Unstated),
    }
}

/// What the core refuses an entry's command with, as a problem of the
/// file: the refusal, and the key of the file that answers it, where the
/// core's own next step names a flag of the command line.
fn refused(label: &str, refusal: &Refusal) -> String {
    let next = match refusal {
        Refusal::FindingNotReworked { item, .. } => format!(
            "; give `reworks = \"{item}\"` where the item corrects {item}'s work, or \
             `no_rework = true` where it does not"
        ),
        Refusal::DependsOnRetired(item) => format!("; leave {item} out of `depends`"),
        Refusal::ReworksUnmerged(_) => "; leave out `reworks`".to_owned(),
        _ => String::new(),
    };
    format!("{label}: {refusal}{next}")
}

/// The first refusal the core gives `entries`, each a planned command
/// under its entry's label, applied to the state the ones before it
/// leave from `state` on. It stops at the first: an entry after a
/// refused one has no state to be applied to, as the ids the plan gave
/// count every entry before it as written. Nothing is written; the
/// events are sealed only to be folded, and the fold reads neither
/// their time nor their salt, so both are fixed values.
fn first_refusal(state: &State, entries: &[(String, Command)]) -> Option<String> {
    entries
        .iter()
        .try_fold(state.clone(), |before, (label, command)| {
            let effects = apply(&before, command).map_err(|r| refused(label, &r))?;
            let events = seal(&before, effects, 0, || Salt([0; 16]));
            before
                .after(&events)
                .map_err(|e| format!("{label}: its events do not fold: {e}"))
        })
        .err()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDecision {
    question: String,
    options: Vec<String>,
    answer: Option<usize>,
    other: Option<String>,
    /// The recommended option: required for an open decision, and for a
    /// taken one defaulting to the answer.
    recommend: Option<usize>,
    rationale: String,
}

/// A validated import: the commands to run, in order.
pub struct Plan {
    pub commands: Vec<Command>,
    pub items: usize,
    pub decisions: usize,
    /// How many of `decisions` are open, waiting for the person.
    pub open: usize,
}

/// Parse and validate `source` against the current state, the declared
/// checks and the policy. Every problem of the file is reported, not
/// just the first; a file with none is then put to the core
/// ([`first_refusal`]), whose refusal is the one problem reported. A
/// refusal never echoes the text that caused it.
pub fn plan(
    source: &str,
    state: &State,
    recorded: &Recorded,
    checks: &ChecksConfig,
    policy: &Policy,
) -> Result<Plan, Vec<String>> {
    let file: File = toml::from_str(source).map_err(|e| vec![format!("the file: {e}")])?;
    let mut problems = Vec::new();
    let mut commands = Vec::new();
    let text = |label: String, field: &str, raw: &str, problems: &mut Vec<String>| match Text::new(
        field, raw, policy,
    ) {
        Ok(t) => Some(t),
        Err(r) => {
            problems.push(format!("{label}: {r}"));
            None
        }
    };

    let first = state.next_item_id().0;
    let mut keys: Vec<(String, ItemId)> = Vec::new();
    let mut seen_goals: Vec<String> = Vec::new();
    for (n, it) in file.item.iter().enumerate() {
        let label = format!("item {}", n + 1);
        let id = ItemId(first + n as u32);
        let goal = text(label.clone(), "goal", &it.goal, &mut problems);
        let norm = normalise(&it.goal);
        if let Some((_, existing)) = recorded.goals.iter().find(|(g, _)| *g == norm) {
            problems.push(format!(
                "{label}: the same goal as {existing}, already recorded"
            ));
        } else if seen_goals.contains(&norm) {
            problems.push(format!(
                "{label}: the same goal as an earlier item in this file"
            ));
        }
        seen_goals.push(norm);
        for c in it.checks.iter().flatten() {
            if !checks.checks.contains_key(c) {
                problems.push(format!(
                    "{label}: check `{c}` is not in .osiris/checks.toml"
                ));
            }
        }
        let mut depends = Vec::new();
        for d in &it.depends {
            if let Some((_, dep)) = keys.iter().find(|(k, _)| k == d) {
                depends.push(*dep);
            } else if let Ok(dep) = d.parse::<ItemId>()
                && state.items.contains_key(&dep)
            {
                depends.push(dep);
            } else {
                problems.push(format!(
                    "{label}: depends on `{d}`, which is neither an earlier key in this file nor an existing item"
                ));
            }
        }
        if let Some(k) = &it.key {
            if keys.iter().any(|(existing, _)| existing == k) {
                problems.push(format!("{label}: key `{k}` is used twice"));
            }
            keys.push((k.clone(), id));
        }
        let reworks = match rework(it, state) {
            Ok(reworks) => Some(reworks),
            Err(problem) => {
                problems.push(format!("{label}: {problem}"));
                None
            }
        };
        if let (Some(goal), Some(reworks)) = (goal, reworks) {
            commands.push((
                label,
                Command::ItemAdd {
                    tag: ris_core::command::Tag::Open,
                    goal,
                    checks: checks.for_item(it.checks.as_deref()),
                    depends_on: depends,
                    carries: Vec::new(),
                    reworks,
                },
            ));
        }
    }

    let first_decision = state.next_decision_id().0;
    let mut open = 0;
    let mut seen_questions: Vec<String> = Vec::new();
    for (n, d) in file.decision.iter().enumerate() {
        let label = format!("decision {}", n + 1);
        let question = text(label.clone(), "question", &d.question, &mut problems);
        let norm = normalise(&d.question);
        if let Some((_, existing)) = recorded.questions.iter().find(|(q, _)| *q == norm) {
            problems.push(format!(
                "{label}: the same question as {existing}, already recorded; to revisit it, ask a new question that names {existing}"
            ));
        } else if seen_questions.contains(&norm) {
            problems.push(format!(
                "{label}: the same question as an earlier decision in this file"
            ));
        }
        seen_questions.push(norm);
        let options: Vec<Option<Text>> = d
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| text(label.clone(), &format!("option.{i}"), o, &mut problems))
            .collect();
        let rationale = text(label.clone(), "rationale", &d.rationale, &mut problems);
        if d.options.len() < 2 {
            problems.push(format!("{label}: give at least two options"));
        }
        // None: invalid. Some(None): open. Some(Some(c)): taken.
        let choice: Option<Option<Choice>> = match (d.answer, &d.other) {
            (Some(i), None) if i < d.options.len() => Some(Some(Choice::Option(i))),
            (Some(i), None) => {
                problems.push(format!(
                    "{label}: answer {i} is not one of its {} options",
                    d.options.len()
                ));
                None
            }
            (None, Some(o)) => {
                text(label.clone(), "other", o, &mut problems).map(|t| Some(Choice::Other(t)))
            }
            (None, None) => Some(None),
            (Some(_), Some(_)) => {
                problems.push(format!(
                    "{label}: give `answer` or `other`, not both (or neither, for an open question)"
                ));
                None
            }
        };
        let recommended = match (d.recommend, &choice) {
            (Some(r), _) if r < d.options.len() => Some(r),
            (Some(r), _) => {
                problems.push(format!(
                    "{label}: recommend {r} is not one of its {} options",
                    d.options.len()
                ));
                None
            }
            (None, Some(Some(Choice::Option(i)))) => Some(*i),
            (None, Some(Some(Choice::Other(_)))) => Some(0),
            (None, Some(None)) => {
                problems.push(format!(
                    "{label}: an open question needs `recommend`, the option the person is advised to take"
                ));
                None
            }
            (None, None) => None,
        };
        let options: Option<Vec<Text>> = options.into_iter().collect();
        if let (Some(question), Some(options), Some(rationale), Some(chosen), Some(recommended)) =
            (question, options, rationale, choice, recommended)
        {
            commands.push((
                label.clone(),
                Command::DecisionRaise {
                    by: Actor::Person,
                    about: None,
                    class: DecisionClass::Substantive,
                    question,
                    options,
                    recommended,
                    rationale: rationale.clone(),
                },
            ));
            match chosen {
                Some(chosen) => commands.push((
                    label,
                    Command::Decide {
                        decision: ris_core::ids::DecisionId(first_decision + n as u32),
                        by: Actor::Person,
                        chosen,
                        rationale,
                    },
                )),
                None => open += 1,
            }
        }
    }

    if !problems.is_empty() {
        return Err(problems);
    }
    match first_refusal(state, &commands) {
        Some(problem) => Err(vec![problem]),
        None => Ok(Plan {
            commands: commands.into_iter().map(|(_, command)| command).collect(),
            items: file.item.len(),
            decisions: file.decision.len(),
            open,
        }),
    }
}

#[cfg(test)]
#[path = "tests/import.rs"]
mod tests;
