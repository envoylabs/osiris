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
//!                               # cites a finding about merged work and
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
//! whose goal cites a finding about merged work and does not say whether
//! it corrects that work, a dependency on a retired item) is a problem
//! of the file as well. Only a file with no problems is written, so a
//! bad entry anywhere means nothing is imported. A decision with an
//! `answer` or `other` is a standing decision, recorded as taken by the
//! person. One with neither is an open question: it is raised as a
//! substantive decision and waits in the person's queue, so a project's
//! open questions come in without a guessed answer. Importing needs the
//! person's seat either way. An item or decision whose text matches
//! one already in the log, or an earlier one in the file, is refused.

use itertools::{Either, Itertools};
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
    /// Its goal cites a finding about merged work, and it corrects none.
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
/// core's own next step gives a flag of the command line.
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
            let events = seal(&before, effects, 0, |_| Salt([0; 16]));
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
    let items = file
        .item
        .iter()
        .enumerate()
        .map(|(n, it)| item_entry(n, it, &file.item[..n], state, recorded, checks, policy));
    let first_decision = state.next_decision_id().0;
    let decisions = file.decision.iter().enumerate().map(|(n, d)| {
        let id = DecisionId(first_decision + n as u32);
        decision_entry(n, d, &file.decision[..n], id, recorded, policy)
    });
    let entries: Vec<Entry> = items.chain(decisions).collect();
    let problems: Vec<String> = entries
        .iter()
        .flat_map(|e| e.problems.iter().cloned())
        .collect();
    if !problems.is_empty() {
        return Err(problems);
    }
    let open = entries.iter().filter(|e| e.open).count();
    let commands: Vec<(String, Command)> = entries.into_iter().flat_map(|e| e.commands).collect();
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

/// What one entry of the file comes to: each problem with it, the
/// commands it is written as where nothing stops them, and whether it is
/// a decision left open for the person.
struct Entry {
    problems: Vec<String>,
    commands: Vec<(String, Command)>,
    open: bool,
}

/// The text `raw` of the field `field`, scanned under `policy`, or the
/// problem with it as the entry `label`'s.
fn text(label: &str, field: &str, raw: &str, policy: &Policy) -> Result<Text, String> {
    Text::new(field, raw, policy).map_err(|r| format!("{label}: {r}"))
}

/// The `n`th item of the file, `it`, with the items before it in the
/// file, `earlier`: its problems in the order the file's reader meets
/// them, and the item it adds.
fn item_entry(
    n: usize,
    it: &RawItem,
    earlier: &[RawItem],
    state: &State,
    recorded: &Recorded,
    checks: &ChecksConfig,
    policy: &Policy,
) -> Entry {
    let label = format!("item {}", n + 1);
    let first = state.next_item_id().0;
    let goal = text(&label, "goal", &it.goal, policy);
    let norm = normalise(&it.goal);
    let same = match recorded.goals.iter().find(|(g, _)| *g == norm) {
        Some((_, existing)) => Some(format!(
            "{label}: the same goal as {existing}, already recorded"
        )),
        None => earlier
            .iter()
            .any(|e| normalise(&e.goal) == norm)
            .then(|| format!("{label}: the same goal as an earlier item in this file")),
    };
    let unknown = it
        .checks
        .iter()
        .flatten()
        .filter_map(|c| checks.unknown(c))
        .map(|why| format!("{label}: {why}"));
    // A key cites the first earlier item that has it, by the id the
    // plan gives that item.
    let keyed = |key: &str| {
        earlier
            .iter()
            .position(|e| e.key.as_deref() == Some(key))
            .map(|m| ItemId(first + m as u32))
    };
    let (depends, unresolved): (Vec<ItemId>, Vec<String>) =
        it.depends.iter().partition_map(|d| {
            let existing = || d.parse::<ItemId>().ok().filter(|dep| state.items.contains_key(dep));
            match keyed(d).or_else(existing) {
                Some(dep) => Either::Left(dep),
                None => Either::Right(format!(
                    "{label}: depends on `{d}`, which is neither an earlier key in this file nor an existing item"
                )),
            }
        });
    let twice = it
        .key
        .as_deref()
        .filter(|k| keyed(k).is_some())
        .map(|k| format!("{label}: key `{k}` is used twice"));
    let reworks = rework(it, state).map_err(|problem| format!("{label}: {problem}"));
    let problems = goal
        .as_ref()
        .err()
        .cloned()
        .into_iter()
        .chain(same)
        .chain(unknown)
        .chain(unresolved)
        .chain(twice)
        .chain(reworks.as_ref().err().cloned())
        .collect();
    let commands = match (goal, reworks) {
        (Ok(goal), Ok(reworks)) => vec![(
            label,
            Command::ItemAdd {
                tag: ris_core::command::Tag::Open,
                goal,
                checks: checks.for_item(it.checks.as_deref()),
                depends_on: depends,
                carries: Vec::new(),
                reworks,
                further: false,
                by: Actor::Person,
            },
        )],
        _ => Vec::new(),
    };
    Entry {
        problems,
        commands,
        open: false,
    }
}

/// The `n`th decision of the file, `d`, which is to be `id`, with the
/// decisions before it in the file, `earlier`: its problems in the
/// order the file's reader meets them, and the commands that raise it
/// and, where it is answered, take it.
fn decision_entry(
    n: usize,
    d: &RawDecision,
    earlier: &[RawDecision],
    id: DecisionId,
    recorded: &Recorded,
    policy: &Policy,
) -> Entry {
    let label = format!("decision {}", n + 1);
    let count = d.options.len();
    let question = text(&label, "question", &d.question, policy);
    let norm = normalise(&d.question);
    let same = match recorded.questions.iter().find(|(q, _)| *q == norm) {
        Some((_, existing)) => Some(format!(
            "{label}: the same question as {existing}, already recorded; to revisit it, ask a new question that cites {existing}"
        )),
        None => earlier
            .iter()
            .any(|e| normalise(&e.question) == norm)
            .then(|| format!("{label}: the same question as an earlier decision in this file")),
    };
    let options: Vec<Result<Text, String>> = d
        .options
        .iter()
        .enumerate()
        .map(|(i, o)| text(&label, &ris_core::event::key::option(i), o, policy))
        .collect();
    let rationale = text(&label, "rationale", &d.rationale, policy);
    let few = (count < 2).then(|| format!("{label}: give at least two options"));
    // Ok(None): open. Ok(Some(c)): taken.
    let choice: Result<Option<Choice>, String> = match (d.answer, &d.other) {
        (Some(i), None) if i < count => Ok(Some(Choice::Option(i))),
        (Some(i), None) => Err(format!(
            "{label}: answer {i} is not one of its {count} options"
        )),
        (None, Some(o)) => text(&label, "other", o, policy).map(|t| Some(Choice::Other(t))),
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(format!(
            "{label}: give `answer` or `other`, not both (or neither, for an open question)"
        )),
    };
    let (recommended, unrecommended) = match (d.recommend, &choice) {
        (Some(r), _) if r < count => (Some(r), None),
        (Some(r), _) => (
            None,
            Some(format!(
                "{label}: recommend {r} is not one of its {count} options"
            )),
        ),
        (None, Ok(Some(Choice::Option(i)))) => (Some(*i), None),
        (None, Ok(Some(Choice::Other(_)))) => (Some(0), None),
        (None, Ok(None)) => (
            None,
            Some(format!(
                "{label}: an open question needs `recommend`, the option the person is advised to take"
            )),
        ),
        (None, Err(_)) => (None, None),
    };
    let problems = question
        .as_ref()
        .err()
        .cloned()
        .into_iter()
        .chain(same)
        .chain(options.iter().filter_map(|o| o.as_ref().err().cloned()))
        .chain(rationale.as_ref().err().cloned())
        .chain(few)
        .chain(choice.as_ref().err().cloned())
        .chain(unrecommended)
        .collect();
    let options: Result<Vec<Text>, String> = options.into_iter().collect();
    let (Ok(question), Ok(options), Ok(rationale), Ok(chosen), Some(recommended)) =
        (question, options, rationale, choice, recommended)
    else {
        return Entry {
            problems,
            commands: Vec::new(),
            open: false,
        };
    };
    let raise = (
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
    );
    let take = chosen.map(|chosen| {
        (
            label,
            Command::Decide {
                decision: id,
                by: Actor::Person,
                chosen,
                rationale,
            },
        )
    });
    Entry {
        problems,
        open: take.is_none(),
        commands: std::iter::once(raise).chain(take).collect(),
    }
}

#[cfg(test)]
#[path = "tests/import.rs"]
mod tests;
