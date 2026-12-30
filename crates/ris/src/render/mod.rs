//! Rendering: what each command prints, as text and as JSON.
//!
//! What belongs under this module is a function from loaded state to
//! text or JSON: it has no effect (it reads no file, runs no program
//! and writes nothing), and it takes no decision about what a command
//! does. Agents read this output, so the text is short and is kept
//! stable, and the JSON carries the same facts with their ids. The
//! functions are long because they are procedural, a line of output at
//! a time, and are not broken up for their length.
//!
//! One file for each output: the report, the summary, `ris show`, the
//! brief of a claim and the progress page's document; what several of
//! them share, and the shorter outputs (ready, the inbox, a decision's
//! case, the review queue), are here.

pub mod after_merge;
mod backlog;
pub mod brief;
mod decisions;
pub mod depend;
mod growth;
pub mod help;
pub mod ids;
mod init;
pub mod item_calls;
pub mod leap;
pub mod merge_line;
pub mod metrics;
mod progress;
pub mod push;
mod records;
mod report;
pub mod retire;
mod show;
mod state_style;
mod summary;
pub mod tools;
pub mod window;
mod work;

pub use backlog::backlog;
pub use decisions::decisions;
pub use init::init;
pub use progress::{GOAL_START, PROGRESS_EVENTS, failed_runs, progress, progress_page};
pub use records::record;
pub use report::{Tally, report, report_data, tally};
pub use show::{show, show_evidence};
pub use summary::{phase_state, summary};
pub use work::{Firsts, Showing, work_page};

use std::collections::BTreeMap;

use itertools::Itertools;
use ris_core::event::key::{self, Side};
use ris_core::fact::Checked;
use ris_core::ids::{Actor, AgentName, DecisionId, ItemId, PhaseId};
use ris_core::primitives::{
    Action, ActionState, Blocker, Decision, DecisionClass, DecisionState, FollowUp, Item,
    ItemState, Message, PhaseState,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::project::Loaded;
use crate::schema;
use crate::style::Styling;

/// One command's output.
pub struct Output {
    pub text: String,
    pub json: Value,
    /// `json` is an array printed as one envelope per line, as a stream
    /// is, rather than as one document.
    pub stream: bool,
}

/// The version of the `--json` contract. Every document and every
/// stream line is an envelope carrying it:
///
/// ```text
/// {"format": 1, "ok": true,  "data": ...}
/// {"format": 1, "ok": false, "error": {"kind": ..., "message": ..., "next": ...}}
/// ```
///
/// A change to the shape of any `data` or `error` is a new format.
pub const JSON_FORMAT: u32 = 1;

/// A successful result in the envelope. `data` is a type with a
/// schema, as every command's is (`crate::schema`).
pub fn envelope<T: Serialize + JsonSchema + ?Sized>(data: &T) -> Value {
    json!({ "format": JSON_FORMAT, "ok": true, "data": data })
}

impl Output {
    /// A command's output: its text, and its data for `--json`. The
    /// data is a type the schema is generated from, so the two cannot
    /// drift; there is no way to build an output from loose JSON.
    pub fn of<T: Serialize + JsonSchema + ?Sized>(text: impl Into<String>, data: &T) -> Self {
        Self {
            text: text.into(),
            json: serde_json::to_value(data).expect("output data serialises"),
            stream: false,
        }
    }

    /// Lines of text, or with `--json` one envelope per item.
    pub fn stream<T: Serialize + JsonSchema>(text: impl Into<String>, items: &[T]) -> Self {
        Self {
            text: text.into(),
            json: serde_json::to_value(items).expect("output data serialises"),
            stream: true,
        }
    }
}

/// What a view covers: everything, or the open phase alone (nothing,
/// when no phase is open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Open(Option<PhaseId>),
}

impl Scope {
    /// The open phase, or everything when `all` is asked for.
    pub fn of(l: &Loaded, all: bool) -> Self {
        if all {
            Self::All
        } else {
            Self::Open(l.state.open_phase().map(|p| p.id))
        }
    }

    pub fn item(self, i: &Item) -> bool {
        match self {
            Self::All => true,
            Self::Open(p) => p.is_some() && i.phase == p,
        }
    }

    /// A decision belongs to the phase of the item it is about; one
    /// about no item, to the phase open when it was raised.
    pub fn decision(self, l: &Loaded, d: &Decision) -> bool {
        match self {
            Self::All => true,
            Self::Open(None) => false,
            Self::Open(Some(p)) => match d.about {
                Some(i) => l.state.items.get(&i).is_some_and(|i| self.item(i)),
                None => l.state.phases.get(&p).is_some_and(|ph| d.at >= ph.at),
            },
        }
    }
}

/// The state word the person and agents see for an item: its stored
/// state, except that a ready item with an unmerged dependency is
/// `waiting`, since `ris ready` does not offer it. The graph and the
/// report both use this, so one screen never gives an item two states.
pub(crate) fn shown_state(l: &Loaded, i: &Item) -> &'static str {
    match i.state {
        ItemState::Ready if !l.state.unlanded_dependencies(i).is_empty() => "waiting",
        _ => i.state.name(),
    }
}

fn item_json(l: &Loaded, i: &Item) -> schema::Item {
    item_json_citing(l, i, crate::cited::changed_since(l, i))
}

/// [`item_json`], with the cited files merged work changed given, for a
/// view that has worked them out already ([`cited`]).
fn item_json_citing(
    l: &Loaded,
    i: &Item,
    cited_changed: Option<Vec<schema::CitedChange>>,
) -> schema::Item {
    let (evidence, commit) = match &i.state {
        ItemState::Done { evidence } => (Some(evidence.clone()), None),
        ItemState::Merged { evidence, commit } => (Some(evidence.clone()), Some(commit.clone())),
        _ => (None, None),
    };
    schema::Item {
        id: i.id,
        phase: i.phase,
        goal: l.text(i.at, "goal").to_owned(),
        state: i.state.name(),
        checks: i.checks.clone(),
        depends_on: i.depends_on.clone(),
        audited_by: i.audited_by.clone(),
        agent: i.state.claimant().cloned(),
        blocked_on: match &i.state {
            ItemState::Blocked { on } => Some(on.clone()),
            _ => None,
        },
        evidence,
        commit,
        superseded_by: match &i.state {
            ItemState::Superseded { by } => Some(*by),
            _ => None,
        },
        retired_reason: match &i.state {
            ItemState::Retired { at } => Some(l.text(*at, "reason").to_owned()),
            _ => None,
        },
        waiting_on: match &i.state {
            ItemState::Ready => Some(l.state.unlanded_dependencies(i)).filter(|w| !w.is_empty()),
            _ => None,
        },
        carries: i.carries.clone(),
        reworks: i.reworks,
        added_by: None,
        reworked_by: None,
        decisions: None,
        check_runs: None,
        messages: None,
        tokens: None,
        metrics: None,
        checkpoint: None,
        passed_on: None,
        cited_changed,
    }
}

/// The files an item's goal cites that merged work has changed since it
/// was written (`crate::cited::changed_since`), with the line that says
/// so, as every view that plans or shows the item gives them.
pub struct Cited {
    /// The changes, as the JSON gives them.
    pub changes: Option<Vec<schema::CitedChange>>,
    /// [`cited_line`] with its indent and no line end; `None` where no
    /// cited file changed.
    pub line: Option<String>,
}

/// What `i`'s goal cites that merged work has changed, and the line that
/// says so.
pub fn cited(l: &Loaded, i: &Item) -> Cited {
    let changes = crate::cited::changed_since(l, i);
    let line = changes
        .as_deref()
        .and_then(cited_line)
        .map(|line| format!("  {line}"));
    Cited { changes, line }
}

/// The line that says which of the files an item's goal cites merged
/// work has changed since the item was written (`changed`, from
/// `crate::cited::changed_since`), and by which items; `None` where
/// none has. It has no indent and no line end: each view gives its own.
pub fn cited_line(changed: &[schema::CitedChange]) -> Option<String> {
    (!changed.is_empty()).then(|| {
        format!(
            "cited code changed since this item was written: {}; read it before building",
            changed
                .iter()
                .map(|c| format!("{} by {}", c.path, c.by.iter().join(" and ")))
                .join(", ")
        )
    })
}

/// `heading` and then `lines`; nothing where there are no lines.
fn listed(heading: &str, lines: impl Iterator<Item = String>) -> String {
    let body: String = lines.collect();
    if body.is_empty() {
        String::new()
    } else {
        format!("{heading}{body}")
    }
}

fn item_line(l: &Loaded, i: &Item, styling: Styling) -> String {
    let who = match &i.state {
        ItemState::Claimed { agent } => format!(" ({agent})"),
        ItemState::Merged { commit, .. } => format!(" ({})", crate::git::short(&commit.0)),
        ItemState::Superseded { by } => format!(" (by {by})"),
        _ => String::new(),
    };
    let state = shown_state(l, i);
    format!(
        "{:<5} {}{} {}{}",
        i.id.to_string(),
        // Styled before padding: the style matches the bare word.
        styling.state(state),
        " ".repeat(8usize.saturating_sub(state.len())),
        l.text(i.at, "goal"),
        who
    )
}

/// Items merged before a person action that informs them was done:
/// work that went ahead of the person's input, for review.
fn ahead_of_the_person(l: &Loaded) -> Vec<(ris_core::ids::ItemId, ris_core::ids::ActionId)> {
    let merged_at: std::collections::BTreeMap<_, _> = l
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::ItemMerged { item, .. } => Some((*item, e.seq)),
            _ => None,
        })
        .collect();
    let merged_at = &merged_at;
    l.state
        .actions
        .values()
        .flat_map(|a| {
            let done_at = match a.state {
                ActionState::Done { at, .. } => at,
                ActionState::Open => u64::MAX,
            };
            a.informs
                .iter()
                .filter(move |i| merged_at.get(*i).is_some_and(|m| *m < done_at))
                .map(|i| (*i, a.id))
        })
        .collect()
}

/// A decision's class, as a word.
fn class_name(class: DecisionClass) -> &'static str {
    match class {
        DecisionClass::Mechanical => "mechanical",
        DecisionClass::Substantive => "substantive",
    }
}

/// Whether a phase is open or closed, as a word.
fn phase_state_name(state: &PhaseState) -> &'static str {
    match state {
        PhaseState::Open => "open",
        PhaseState::Closed { .. } => "closed",
    }
}

/// A phase as data: its id, goal and state, and the name its branch
/// was given when it opened.
fn phase_head(l: &Loaded, phase: &ris_core::primitives::Phase) -> schema::PhaseHead {
    schema::PhaseHead {
        id: phase.id,
        goal: l.text(phase.at, "goal").to_owned(),
        state: phase_state_name(&phase.state),
        branch: l.branch_given(phase).map(str::to_owned),
    }
}

/// With no phase open, the phase the next `ris phase open` opens and
/// the items tagged for it; `None` with a phase open.
fn next_phase(l: &Loaded) -> Option<(PhaseId, Vec<&Item>)> {
    l.state.open_phase().is_none().then(|| {
        let phase = l.state.next_phase_id();
        (phase, l.state.tagged(phase).collect())
    })
}

/// [`next_phase`] as data.
fn next_phase_json(l: &Loaded, phase: PhaseId, items: &[&Item]) -> schema::NextPhase {
    schema::NextPhase {
        phase,
        items: items.iter().map(|i| item_json(l, i)).collect(),
    }
}

/// What an item is set aside on, by its id; a request to retire it,
/// which has none, in words.
pub(crate) fn blocker_id(b: &Blocker) -> String {
    match b {
        Blocker::Decision(d) => d.to_string(),
        Blocker::Item(i) => i.to_string(),
        Blocker::Action(a) => a.to_string(),
        Blocker::RetireRequest => "a retire request".to_owned(),
    }
}

/// A phase's own line: its id, whether it is open, and its goal.
fn phase_line(l: &Loaded, phase: &ris_core::primitives::Phase) -> String {
    format!(
        "{} {}: {}\n",
        phase.id,
        phase_state_name(&phase.state),
        l.text(phase.at, "goal")
    )
}

/// The name of the `n`th model the `run_used` event at `seq` reports,
/// where the run's output gave it.
pub(crate) fn used_model(l: &Loaded, seq: u64, n: usize) -> Option<&str> {
    l.log_text(seq, &key::model(n))
}

/// A page's document as JSON.
fn document(doc: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(doc).expect("the document serialises")
}

/// A document as the JSON a page's script element holds and reads
/// back, with `<` written as its escape so no text in it can end the
/// element.
pub(crate) fn in_script(doc: &serde_json::Value) -> String {
    doc.to_string().replace('<', "\\u003c")
}

/// An item's line listing its checks, or `none`.
fn checks_line(i: &Item) -> String {
    format!(
        "  checks: {}\n",
        if i.checks.is_empty() {
            "none".to_owned()
        } else {
            comma_list(&i.checks)
        }
    )
}

/// The line of a brief and of `ris show` that says where the work
/// another run left unfinished on an item (`c`) is kept.
fn checkpoint_line(c: &schema::Checkpoint) -> String {
    format!("  checkpoint: {}\n", crate::checkpoint::said(c))
}

/// How many of the files a passed-on item's checkpoint changes its brief
/// lists; `ris show` lists them all.
const PASSED_ON_FILES: usize = 8;

/// How much of a passed-on item's note to give: the brief's, within its
/// size, or the whole, as `ris show` gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Note {
    Brief,
    Whole,
}

/// How many checkpoints of `item` that the standing one keeps, in turn,
/// `ris checkpoint take` puts in the worktree of `reader` after the
/// standing one: those of its list (`crate::checkpoint::to_take`) other
/// than the standing one. For the person, who has no worktree, those of
/// the whole run (`crate::checkpoint::chain`), as a seat new to the item
/// has them to take in.
fn earlier_to_take(l: &Loaded, item: ItemId, reader: &Actor) -> usize {
    let chain = crate::checkpoint::chain(l, item).unwrap_or_default();
    let list = match reader {
        Actor::Agent(seat) => crate::checkpoint::to_take(l, item, seat).unwrap_or_default(),
        Actor::Person => chain.clone(),
    };
    list.iter().filter(|c| chain.first() != Some(*c)).count()
}

/// The lines that say where the work on item `i` stood when ris passed
/// it on (`passed`): from which seat and when, the reset of its limit,
/// the check runs recorded for it until then, the files its checkpoint
/// changes, the last of the seat's own words, and how to build on the
/// checkpoint that stands for it, which keeps `earlier` more for the
/// reader to take in ([`earlier_to_take`]). For `Note::Brief`, at most
/// [`PASSED_ON_FILES`] files and the start of the words, with where to
/// read the rest.
fn passed_on_lines(passed: &schema::PassedOn, earlier: usize, i: &Item, note: Note) -> String {
    let in_full = format!(" (in full: ris show {})", i.id);
    let files = match &passed.files {
        None => "not recorded".to_owned(),
        Some(files) if files.is_empty() => "none".to_owned(),
        Some(files) if note == Note::Brief && files.len() > PASSED_ON_FILES => format!(
            "{}, and {} more{in_full}",
            files[..PASSED_ON_FILES].join(", "),
            files.len() - PASSED_ON_FILES
        ),
        Some(files) => files.join(", "),
    };
    let words = match &passed.words {
        None => "none kept".to_owned(),
        Some(words) if note == Note::Whole => words.clone(),
        Some(words) => {
            let start = progress::goal_start(words);
            if start == *words {
                start
            } else {
                format!("{start}{in_full}")
            }
        }
    };
    format!(
        "  passed on: from {} at {}, whose usage limit {}\n    \
         checks run: {}\n    files changed: {files}\n    its last words: {words}\n    \
         to build on it: {}\n",
        passed.from,
        crate::status::clock(passed.at),
        crate::pass_on::reset_said(passed),
        crate::pass_on::checks_said(passed, &i.check_runs),
        crate::pass_on::build_on(i.id, earlier),
    )
}

/// The heading over the messages about an item, newest first.
const MESSAGES_HEADING: &str = "  messages, newest first; `ris show M-n` gives one in full:\n";

/// The line on a phase's spot check: how many places it drew and how
/// many items its findings became.
fn spot_line(places: usize, items: usize) -> String {
    format!("spot check: {places} place(s), {items} finding item(s)\n")
}

/// Items counted by the state shown for each, in the order of the
/// state's words: `2 merged, 1 ready`. Empty for no items.
fn state_counts<'a>(l: &Loaded, items: impl IntoIterator<Item = &'a Item>) -> String {
    items
        .into_iter()
        .map(|i| shown_state(l, i))
        .counts()
        .into_iter()
        .sorted()
        .map(|(k, v)| format!("{v} {k}"))
        .join(", ")
}

/// ` about I-n` for what is about an item (a message, an event);
/// nothing otherwise.
fn about_words(item: Option<ItemId>) -> String {
    item.map(|i| format!(" about {i}")).unwrap_or_default()
}

/// The values, each as it displays, separated by a comma and a space.
pub fn comma_list<T: ToString>(v: &[T]) -> String {
    v.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A person action in full, for the inbox and `ris show`.
fn action_block(l: &Loaded, a: &Action) -> String {
    let head = format!(
        "{} {}  (raised by {})\n     done when: {}\n",
        a.id,
        l.text(a.at, "what"),
        a.by,
        l.text(a.at, "done_when")
    );
    let blocks =
        (!a.blocks.is_empty()).then(|| format!("     blocks: {}\n", comma_list(&a.blocks)));
    let informs =
        (!a.informs.is_empty()).then(|| format!("     informs: {}\n", comma_list(&a.informs)));
    let check = a.check.map(|at| {
        format!(
            "     check: {} (passes when it is done)\n",
            l.text(at, "check")
        )
    });
    let state = match &a.state {
        ActionState::Open => format!(
            "     open; when done: ris action done {} --reason \"...\" or --evidence <file>\n",
            a.id
        ),
        ActionState::Done { at, evidence } => format!(
            "     done{}{}\n",
            l.log_text(*at, "note")
                .map(|n| format!(": {n}"))
                .unwrap_or_default(),
            if evidence.is_empty() {
                String::new()
            } else {
                format!(" (evidence {})", comma_list(evidence))
            }
        ),
    };
    std::iter::once(head)
        .chain(blocks)
        .chain(informs)
        .chain(check)
        .chain([state])
        .collect()
}

fn action_json(l: &Loaded, a: &Action) -> schema::Action {
    let (note, evidence) = match &a.state {
        ActionState::Done { at, evidence } => (
            Some(l.log_text(*at, "note").map(str::to_owned)),
            Some(evidence.clone()),
        ),
        ActionState::Open => (None, None),
    };
    schema::Action {
        id: a.id,
        by: a.by.clone(),
        what: l.text(a.at, "what").to_owned(),
        done_when: l.text(a.at, "done_when").to_owned(),
        blocks: a.blocks.clone(),
        informs: a.informs.clone(),
        state: match a.state {
            ActionState::Open => "open",
            ActionState::Done { .. } => "done",
        },
        check: a.check.map(|at| l.text(at, "check").to_owned()),
        note,
        evidence,
    }
}

fn decision_json(l: &Loaded, d: &Decision) -> schema::Decision {
    let taken = match &d.state {
        DecisionState::Taken { by, chosen, at } => Some((by, *chosen, *at)),
        _ => None,
    };
    schema::Decision {
        id: d.id,
        class: d.class,
        by: d.by.clone(),
        about: d.about,
        question: l.text(d.worded, "question").to_owned(),
        options: (0..d.options)
            .map(|n| option_text(l, d, n).to_owned())
            .collect(),
        recommended: d.recommended,
        state: d.state.name(),
        sent_back: match &d.state {
            DecisionState::SentBack { by, at } => Some(schema::SentBack {
                by: by.clone(),
                why: l.text(*at, "why").to_owned(),
            }),
            _ => None,
        },
        explained: d.explained.is_some(),
        taken_by: taken.map(|(by, ..)| by.clone()),
        chosen: taken.map(|(_, chosen, _)| chosen),
        rationale: taken.map(|(.., at)| l.text(at, "rationale").to_owned()),
        other: taken
            .filter(|(_, chosen, _)| d.is_own_answer(*chosen))
            .map(|(.., at)| l.text(at, "other").to_owned()),
        raised_at_event: None,
        carried_by: l.state.carried_by(d.id).to_vec(),
        follow_up: follow_up_json(l, &d.follow_up),
    }
}

/// `ris decision follow-ups`: the taken substantive decisions nothing
/// is recorded as following from yet, oldest taken first, each with
/// its question, its answer and who is following it up.
pub fn follow_ups(l: &Loaded) -> Output {
    let queue = l.state.follow_ups();
    let s = if queue.is_empty() {
        "no follow-ups: every taken decision has what follows from it recorded\n".to_owned()
    } else {
        let entries: String = queue.iter().map(|d| follow_up_entry(l, d)).collect();
        format!(
            "{entries}`ris eli5 D-n` gives one in full; add what carries it out with \
             `ris item add --carries D-n`, then `ris decision followed D-n --item I-n`, \
             or `--none --reason \"<why>\"`\n"
        )
    };
    Output::of(
        s.trim_end(),
        &schema::FollowUps {
            follow_ups: queue.iter().map(|d| decision_json(l, d)).collect(),
        },
    )
}

/// A decision in the follow-up queue as `ris decision follow-ups` lists
/// it: its question, its answer and who is following it up.
fn follow_up_entry(l: &Loaded, d: &Decision) -> String {
    let question = format!(
        "{}{}  {}\n",
        d.id,
        d.about.map(|i| format!(" (about {i})")).unwrap_or_default(),
        l.text(d.worded, "question")
    );
    let answer = match &d.state {
        DecisionState::Taken { by, chosen, at } => {
            format!("   answer ({by}): {}\n", answer_text(l, d, *chosen, *at))
        }
        _ => String::new(),
    };
    let follower = match &d.follow_up {
        FollowUp::Held { by, .. } => format!("   followed up by {by}\n"),
        _ => format!(
            "   no one is following it up; `ris decision follow {}` takes it\n",
            d.id
        ),
    };
    format!("{question}{answer}{follower}")
}

/// Whether a seat that follows decisions up is running among `seats`:
/// any seat but an auditor, whose queue is `ris audit`.
pub fn follower_running(seats: &[schema::SummarySeat]) -> bool {
    seats.iter().any(|s| s.running && s.role.follows_up())
}

/// How many taken decisions, `waiting`, wait in the follow-up queue, in
/// the words `ris summary`, `ris status` and the window's Decisions view
/// say it with.
pub fn follow_ups_waiting(waiting: usize) -> String {
    format!("{waiting} taken decision(s) wait for a follow-up (`ris decision follow-ups`)")
}

/// Who takes up a follow-up waiting in the queue, `what` meaning it ("it"
/// or "them"): a seat already running, at its next item, or, with none
/// running, the seats `ris up` starts.
pub fn follow_up_taker(running: bool, what: &str) -> String {
    if running {
        format!("a running seat takes {what} up at its next item")
    } else {
        format!("no seat is running to take {what} up: `ris up` starts the seats")
    }
}

/// What `ris decide` adds after a decision it took: that the item it is
/// about carries it out, or that it waits in the follow-up queue and
/// who takes it up there (`running`: whether a seat that follows
/// decisions up is running). Nothing for a decision with neither.
pub fn taken_follow_up(l: &Loaded, d: &Decision, running: bool) -> String {
    let carried = l.state.carried_by(d.id);
    match &d.follow_up {
        FollowUp::Queued => format!(
            "; queued for a follow-up (`ris decision follow-ups`): {}",
            follow_up_taker(running, "it")
        ),
        _ if !carried.is_empty() => format!("; carried out by {}", comma_list(carried)),
        _ => String::new(),
    }
}

/// What `ris decision follow`, `unfollow` and `followed` print: `text`,
/// and the decision's follow-up as it now stands.
pub fn follow_up_ref(l: &Loaded, d: &Decision, text: String) -> Output {
    Output::of(
        text,
        &schema::FollowUpRef {
            decision: d.id,
            follow_up: follow_up_json(l, &d.follow_up).unwrap_or(schema::FollowUp {
                state: "unrecorded",
                by: None,
                items: Vec::new(),
                why: None,
            }),
        },
    )
}

/// A decision's follow-up as JSON; none while nothing is recorded.
pub(crate) fn follow_up_json(l: &Loaded, f: &FollowUp) -> Option<schema::FollowUp> {
    let (state, by, items, why) = match f {
        FollowUp::Unrecorded => return None,
        FollowUp::Queued => ("queued", None, Vec::new(), None),
        FollowUp::Held { by, .. } => ("held", Some(by.clone()), Vec::new(), None),
        FollowUp::Done { by, items, at } => (
            "done",
            Some(by.clone()),
            items.clone(),
            items.is_empty().then(|| l.text(*at, "why").to_owned()),
        ),
    };
    Some(schema::FollowUp {
        state,
        by,
        items,
        why,
    })
}

/// A decision's follow-up and the items that carry it, as the lines
/// under it in its block; nothing for a decision with neither.
fn follow_up_lines(l: &Loaded, d: &Decision) -> String {
    let carried = l.state.carried_by(d.id);
    let carried_line = if carried.is_empty() {
        String::new()
    } else {
        format!("     carried out by: {}\n", comma_list(carried))
    };
    let follow_up = match &d.follow_up {
        FollowUp::Unrecorded => String::new(),
        FollowUp::Queued => format!(
            "     follow-up: queued, nothing follows from it yet; `ris decision follow {}` takes it\n",
            d.id
        ),
        FollowUp::Held { by, .. } => format!("     follow-up: held by {by}\n"),
        FollowUp::Done { by, items, at } if items.is_empty() => format!(
            "     follow-up: none needed, recorded by {by}: {}\n",
            l.text(*at, "why")
        ),
        FollowUp::Done { by, items, .. } => {
            format!("     follow-up: {}, recorded by {by}\n", comma_list(items))
        }
    };
    format!("{carried_line}{follow_up}")
}

/// The answer a taken decision was given, `chosen` at the event `at`:
/// the option's text, or the person's own answer for a choice past the
/// options.
fn answer_text<'a>(l: &'a Loaded, d: &Decision, chosen: usize, at: u64) -> &'a str {
    if d.is_own_answer(chosen) {
        l.text(at, "other")
    } else {
        option_text(l, d, chosen)
    }
}

/// The text of a decision's option `n`, as it was last worded.
fn option_text<'a>(l: &'a Loaded, d: &Decision, n: usize) -> &'a str {
    l.text(d.worded, &key::option(n))
}

/// `ris eli5`: the full case for a decision. The question, then each
/// option with its points for and against, the recommendation and why,
/// and how to answer. Without an explanation, says so and who can give
/// one.
pub fn eli5(l: &Loaded, d: &Decision, styling: Styling) -> Output {
    let (text, case) = eli5_case(l, d, styling);
    let next = if d.explained.is_none() {
        format!(
            "  next: ask {} for one (`ris decision explain {}`), or decide from the above\n",
            match &d.by {
                Actor::Person => "yourself".to_owned(),
                Actor::Agent(a) => a.to_string(),
            },
            d.id
        )
    } else {
        match &d.state {
            DecisionState::Open => format!(
                "--\n{}\n unclear:  ris decision send-back {} --reason \"what is unclear\"",
                answer_lines(&d.id.to_string()),
                d.id
            ),
            _ => format!(
                "--\n{}",
                decision_block(l, d, styling)
                    .lines()
                    .last()
                    .unwrap_or("")
                    .trim()
            ),
        }
    };
    Output::of(format!("{text}{next}"), &case)
}

/// A decision's case and nothing else, as text and as data: what
/// `ris eli5` prints without the lines on how to answer, which
/// `ris decide` shows before its prompt. Without an explanation, the
/// decision and a line saying none is recorded.
pub fn eli5_case(l: &Loaded, d: &Decision, styling: Styling) -> (String, schema::Case) {
    let case = case(l, d);
    let class = class_name(d.class);
    let raised = match d.about {
        Some(i) => format!("about {i}; raised by {}\n", d.by),
        None => format!("raised by {}\n", d.by),
    };
    let head = format!(
        "{} [{class}] {}\n{raised}",
        d.id,
        l.text(d.worded, "question")
    );
    let Some(explanation) = &case.explanation else {
        return (
            format!(
                "{head}\n{}\nno explanation recorded\n",
                decision_block(l, d, styling)
            ),
            case,
        );
    };
    let options_text: String = explanation
        .options
        .iter()
        .map(|o| {
            let mark = if o.option == d.recommended {
                styling.recommended("* recommended")
            } else {
                String::new()
            };
            let pros: String = o.pros.iter().map(|p| format!("   + {p}\n")).collect();
            let cons: String = o.cons.iter().map(|c| format!("   - {c}\n")).collect();
            format!("\n{}: {}  {mark}\n{pros}{cons}", o.option, o.text)
        })
        .collect();
    let taken = match &d.state {
        DecisionState::Taken { by, chosen, at } => format!(
            "\ntaken by {by}: {chosen}: {}. {}\n{}",
            answer_text(l, d, *chosen, *at),
            l.text(*at, "rationale"),
            follow_up_lines(l, d)
        ),
        _ => String::new(),
    };
    let s = format!(
        "{head}\n{}\n{}{options_text}\nwhy {}: {}\nexplained by {}\n{taken}",
        explanation.summary,
        fact_lines(explanation),
        d.recommended,
        explanation.why,
        explanation.by
    );
    (s, case)
}

/// A decision's case as data alone: what `ris eli5 --json` gives, and
/// what the text of [`eli5_case`] is written from.
pub fn case(l: &Loaded, d: &Decision) -> schema::Case {
    schema::Case {
        decision: decision_json(l, d),
        explanation: d.explained.as_ref().map(|e| schema::Explanation {
            by: e.by.clone(),
            summary: l.text(e.at, "summary").to_owned(),
            options: (0..d.options)
                .map(|n| schema::ExplainedOption {
                    option: n,
                    text: option_text(l, d, n).to_owned(),
                    pros: (0..e.pros[n])
                        .map(|k| l.text(e.at, &key::point(n, Side::Pro, k)).to_owned())
                        .collect(),
                    cons: (0..e.cons[n])
                        .map(|k| l.text(e.at, &key::point(n, Side::Con, k)).to_owned())
                        .collect(),
                })
                .collect(),
            why: l.text(e.at, "why").to_owned(),
            facts: e
                .facts
                .iter()
                .enumerate()
                .map(|(k, checked)| schema::CaseFact {
                    fact: l.text(e.at, &key::fact(k)).to_owned(),
                    checked: *checked == Checked::Checked,
                    how: l.text(e.at, &key::fact_how(k)).to_owned(),
                })
                .collect(),
            no_facts: e.no_facts.then(|| l.text(e.at, key::NO_FACTS).to_owned()),
        }),
    }
}

/// The lines of `ris eli5` that list the facts a case rests on, under its
/// summary: each checked one with its check, each one not checked marked
/// so, with why; or why it rests on none. Nothing for a case written
/// before facts were listed.
fn fact_lines(e: &schema::Explanation) -> String {
    let listed: String = e
        .facts
        .iter()
        .map(|f| match f.checked {
            true => format!("  - {} (checked: {})\n", f.fact, f.how),
            false => format!("  - {} (not checked: {})\n", f.fact, f.how),
        })
        .collect();
    match (&e.no_facts, listed.is_empty()) {
        (Some(why), _) => format!("\nfacts it rests on: none listed; {why}\n"),
        (None, true) => String::new(),
        (None, false) => format!("\nfacts it rests on:\n{listed}"),
    }
}

/// A decision in full: question, options, recommendation, outcome.
fn decision_block(l: &Loaded, d: &Decision, styling: Styling) -> String {
    let head = format!(
        "{} [{}] {}{}\n",
        d.id,
        class_name(d.class),
        l.text(d.worded, "question"),
        d.about
            .map(|i| format!("  (about {i})"))
            .unwrap_or_default()
    );
    let options: String = (0..d.options)
        .map(|n| {
            let mark = if n == d.recommended {
                styling.recommended("*")
            } else {
                " ".to_owned()
            };
            format!("   {mark} {n}: {}\n", option_text(l, d, n))
        })
        .collect();
    let outcome = match &d.state {
        DecisionState::SentBack { by, at } => format!(
            "     sent back by {by} to {}, to be written again: {}\n",
            d.by,
            l.text(*at, "why")
        ),
        DecisionState::Open if d.explained.is_some() => format!(
            "     open; * marks the recommendation; the full case: ris eli5 {}\n",
            d.id
        ),
        DecisionState::Open => "     open; * marks the recommendation\n".to_owned(),
        DecisionState::Taken { by, chosen, at } if d.is_own_answer(*chosen) => format!(
            "   {} {chosen}: {}\n     taken by {by}: {chosen}, outside the offered options. {}\n",
            styling.other("+"),
            l.text(*at, "other"),
            l.text(*at, "rationale")
        ),
        DecisionState::Taken { by, chosen, at } => format!(
            "     taken by {by}: {chosen}. {}\n",
            l.text(*at, "rationale")
        ),
        DecisionState::Superseded(by) => format!("     superseded by {by}\n"),
    };
    format!("{head}{options}{outcome}{}", follow_up_lines(l, d))
}

/// A decision's state, in a few words: `open`, `taken`, `sent back to`
/// its raiser `to be written again`, or `superseded by` the decision
/// that replaced it.
pub fn decision_state(d: &Decision) -> String {
    match &d.state {
        DecisionState::Open => "open".to_owned(),
        DecisionState::SentBack { .. } => format!("sent back to {} to be written again", d.by),
        DecisionState::Taken { .. } => "taken".to_owned(),
        DecisionState::Superseded(by) => format!("superseded by {by}"),
    }
}

/// Where a decision stands, in a few words: what was chosen, once it is
/// taken, and otherwise its state.
fn decision_standing(l: &Loaded, d: &Decision) -> String {
    match &d.state {
        DecisionState::Taken { chosen, at, .. } => answer_text(l, d, *chosen, *at).to_owned(),
        _ => decision_state(d),
    }
}

/// A decision in one line, for the report's mechanical decisions and an
/// item's list of those about it.
fn decision_line(l: &Loaded, d: &Decision) -> String {
    format!(
        "{:<5} {}  → {}  ({}{})",
        d.id.to_string(),
        l.text(d.worded, "question"),
        decision_standing(l, d),
        d.by,
        d.about.map(|i| format!(", {i}")).unwrap_or_default()
    )
}

fn message_json(l: &Loaded, m: &Message) -> schema::Message {
    schema::Message {
        id: m.id,
        from: m.from.clone(),
        to: m.to.clone(),
        kind: m.kind,
        about: m.about,
        body: l.text(m.at, "body").to_owned(),
    }
}

/// How much of a message's text a list of messages shows, in
/// characters; `ris show M-n` gives the whole.
pub const MESSAGE_START: usize = 100;

/// One message as a line of a list: its id, kind, sender and the start
/// of its text, its line breaks read as spaces so it stays one line.
fn message_line(l: &Loaded, m: &Message) -> String {
    let text = l.text(m.at, "body").split_whitespace().collect::<Vec<_>>();
    format!(
        "{} {:?} from {}: {}",
        m.id,
        m.kind,
        m.from,
        crate::graph::cut(&text.join(" "), MESSAGE_START)
    )
}

/// The decisions about `item`, in id order.
fn decisions_about(l: &Loaded, item: ItemId) -> Vec<&Decision> {
    l.state
        .decisions
        .values()
        .filter(|d| d.about == Some(item))
        .collect()
}

/// The messages about `item` that `reader` did not send, newest first.
/// An item stands for every item it replaced, so a message about one
/// of those is about it too.
fn messages_about<'a>(l: &'a Loaded, item: ItemId, reader: &Actor) -> Vec<&'a Message> {
    let lineage = l.state.lineage(item);
    l.state
        .messages
        .iter()
        .rev()
        .filter(|m| m.about.is_some_and(|i| lineage.contains(&i)) && &m.from != reader)
        .collect()
}

/// Whether a message is current for the seat it was sent to: it is
/// about an item that is not merged, retired or superseded, or it was
/// sent since the open phase opened. The rest were answered by the
/// work, or belong to a phase that has closed.
fn is_current(l: &Loaded, m: &Message) -> bool {
    let since_open = l.state.open_phase().is_some_and(|p| m.at > p.at);
    let about_open_work = m
        .about
        .and_then(|i| l.state.items.get(&i))
        .is_some_and(|i| !i.state.is_settled());
    since_open || about_open_work
}

/// A seat's binding in a few words, as `ris seat add` and `ris seat
/// set` say it: the runner adapter that drives it, whether with the
/// person's own setup for that tool, the reasoning level its runs are
/// given, and the model it asks for or that it runs on the tool's
/// default.
pub fn binding_words(
    runner: &str,
    person_setup: bool,
    reasoning: &str,
    model: Option<&str>,
) -> String {
    let setup = if person_setup { "with" } else { "without" };
    let on = format!("on {runner} {setup} the person's setup, reasoning {reasoning}");
    match model {
        Some(model) => format!("{on}, model {model}"),
        None => format!("{on}, on the tool's default model"),
    }
}

/// `ris ready`: what may be claimed now, in id order. A seat sees only
/// the open phase's items, since it may claim no other. The person sees
/// those first and then the backlog, the items carried over from
/// earlier phases, which they bring in with `ris item bring-in`.
pub fn ready(l: &Loaded, actor: &Actor, styling: Styling) -> Output {
    let scope = match actor {
        Actor::Person => Scope::All,
        Actor::Agent(_) => Scope::of(l, false),
    };
    let (text, data) = ready_in(l, scope, styling);
    Output::of(text, &data)
}

/// What may be claimed now, within `scope`.
fn ready_in(l: &Loaded, scope: Scope, styling: Styling) -> (String, schema::Ready) {
    let open = l.state.open_phase().map(|p| p.id);
    let items: Vec<&Item> = l
        .state
        .ready()
        .filter(|i| scope.item(i))
        .sorted_by_key(|i| open.is_none() || i.phase != open)
        .collect();
    let text = if items.is_empty() {
        "nothing ready".to_owned()
    } else {
        items
            .iter()
            .map(|i| item_line(l, i, styling))
            .collect::<Vec<_>>()
            .join("\n")
    };
    (
        text,
        schema::Ready {
            ready: items.iter().map(|i| item_json(l, i)).collect(),
        },
    )
}

/// How the person answers the decision `id`, which is `D-n` where it
/// stands for any: by an option or in their own words. Two lines, with
/// no newline after the second.
fn answer_lines(id: &str) -> String {
    let [choose, other] = answer_commands(id);
    format!("answer:  {choose}\n     or  {other}")
}

/// The commands that answer the decision `id`: the one that takes one
/// of its options, then the one that gives an answer outside them.
fn answer_commands(id: &str) -> [String; 2] {
    [
        format!("ris decide {id} --choose <option number> --reason \"...\""),
        format!("ris decide {id} --other \"your own answer\" --reason \"...\""),
    ]
}

/// What the person's inbox ends with: how to act, and what the ids mean.
fn person_footer() -> String {
    format!(
        "--\n{}\n   \
         and   ris action done A-n --reason \"what happened\" (or --evidence <file>)\n\
         look:    ris eli5 D-n (a decision's full case)    ris show <id>    ris ready    ris report\n\
         {}\n",
        answer_lines("D-n"),
        ids::footer_line()
    )
}

/// `ris inbox`: for the person, the decision queue; for an agent, the
/// items it holds and its current messages, with the rest counted, or
/// with `every` all of them.
///
/// `checks` is what running the person's action checks did before
/// this, which goes ahead of the text and into the data. `held` is what
/// the shell read of the items a seat has in hand ([`Held`]).
pub fn inbox(
    l: &Loaded,
    actor: &Actor,
    every: bool,
    checks: Vec<String>,
    held: &Held,
    styling: Styling,
) -> Output {
    let (text, data) = inbox_in(l, actor, Scope::All, every, Some(&checks), held, styling);
    Output::of(with_checks(text, &checks), &data)
}

/// `text` with what the person's action checks did ahead of it.
fn with_checks(text: String, checks: &[String]) -> String {
    if checks.is_empty() {
        text
    } else {
        format!("{}\n\n{text}", checks.join("\n"))
    }
}

/// The inbox with the person's decisions limited to `scope`. Held items
/// and person actions are not phase work and always show; a seat's
/// messages are its current ones, or with `every` all of them.
/// `held` is as `inbox` takes it, and `checks` goes into the data as it
/// is: none where the inbox is part of another command's.
fn inbox_in(
    l: &Loaded,
    actor: &Actor,
    scope: Scope,
    every: bool,
    checks: Option<&[String]>,
    held: &Held,
    styling: Styling,
) -> (String, schema::Inbox) {
    match actor {
        Actor::Person => {
            let open: Vec<&Decision> = l
                .state
                .queued_decisions()
                .filter(|d| scope.decision(l, d))
                .collect();
            let decisions = if open.is_empty() {
                "no decisions waiting\n".to_owned()
            } else {
                listed(
                    &(styling.heading(&format!("{} decision(s) waiting", open.len())) + "\n"),
                    open.iter().map(|d| decision_block(l, d, styling)),
                )
            };
            let actions: Vec<&Action> = l
                .state
                .actions
                .values()
                .filter(|a| a.state.is_open())
                .collect();
            let actions_text = listed(
                &format!(
                    "\n{}\n",
                    styling.heading(&format!("{} action(s) for you", actions.len()))
                ),
                actions.iter().map(|a| action_block(l, a)),
            );
            // The footer is trimmed before it is dimmed, so that no
            // newline is left inside the style, where the trim below
            // would not reach it.
            let text = format!(
                "{decisions}{actions_text}{}",
                styling.dim(person_footer().trim_end())
            )
            .trim_end()
            .to_owned();
            (
                text,
                schema::Inbox::Person {
                    decisions: open.iter().map(|d| decision_json(l, d)).collect(),
                    actions: actions.iter().map(|a| action_json(l, a)).collect(),
                    checks: checks.map(<[String]>::to_vec),
                },
            )
        }
        Actor::Agent(name) => agent_inbox(l, name, every, checks, held, styling),
    }
}

/// What the shell read of the items a seat has in hand, for its inbox.
#[derive(Clone, Debug, Default)]
pub struct Held {
    /// For each done item, whether the seat's branch carries its commit;
    /// an item left out is one git could not say for.
    pub commits: BTreeMap<ItemId, bool>,
    /// The items whose hand-over's work runs now (`crate::work`).
    pub working: std::collections::BTreeSet<ItemId>,
    /// For each item whose latest hand-over's work ended without its
    /// merge landing, what that work printed of why, as
    /// `crate::hand::not_landed` lets it be shown: the failure the seat
    /// is started for, which its inbox shows first.
    pub failed: BTreeMap<ItemId, String>,
}

/// What the inbox shows in place of what a hand-over's work printed,
/// where the log records no failure of the item since its hand-over.
pub fn work_unrecorded() -> &'static str {
    "(not shown: its work ended without success, and ris recorded no failure of it since the \
     hand-over)"
}

/// What the inbox shows in place of what a hand-over's work printed,
/// where the text checks refuse it for holding `category`, which is
/// stated, and never the match.
pub fn work_left_out(category: ris_core::text::Category) -> String {
    format!(
        "(left out: what it printed holds {}, which the text checks refuse)",
        category.description()
    )
}

/// What an item a seat has in hand needs next, as a command line: none
/// while its hand-over's work runs but the end of the session; else its
/// fix where its hand-over failed, its commit where `held` says the
/// branch has none or does not know, and then `ris done`, which hands it
/// over.
fn next_for_held(i: &Item, held: &Held) -> String {
    let id = i.id;
    if held.working.contains(&id) {
        return "it is handed over: ris runs its checks and its merge; end your session".to_owned();
    }
    if held.failed.contains_key(&id) {
        return format!("fix what failed, above; change its one commit; then ris done {id}");
    }
    match (&i.state, held.commits.get(&id)) {
        (ItemState::Done { .. }, Some(true)) => format!("ris done {id}, which hands it over"),
        (ItemState::Done { .. }, Some(false)) => {
            format!("commit it once, with its trailers, then ris done {id}")
        }
        (ItemState::Done { .. }, None) => format!(
            "commit it once, with its trailers, if your branch has no commit for it, then ris done {id}"
        ),
        _ => format!("finish it, commit it once with its trailers, then ris done {id}"),
    }
}

/// What a seat's inbox says of a decision the person sent back to it:
/// the person's line, the wording they read, and the command that
/// writes it again.
fn sent_back_lines(l: &Loaded, d: &Decision) -> String {
    let DecisionState::SentBack { by, at } = &d.state else {
        return String::new();
    };
    format!(
        "{} sent back by {by} as unclear{}: {}\n  as it stands: {}\n  next: write it again, \
         question, options and case, with `ris decision rewrite {} --question \"...\" \
         --option \"...\" --option \"...\" --recommend <n> --summary \"...\" --pro \"<n>: ...\" \
         --con \"<n>: ...\" --reason \"...\"`; `ris eli5 {}` shows it in full\n",
        d.id,
        d.about.map(|i| format!(" (about {i})")).unwrap_or_default(),
        l.text(*at, "why"),
        l.text(d.worded, "question"),
        d.id,
        d.id
    )
}

/// Where `m` carried an auditor's failed reading of a decision, and the
/// decision is in the person's queue with that reading of the case it
/// has now (`Decision::awaits_case_for`): the decision, with what its
/// raiser does next, the command that attaches its case again. None
/// once the case is attached again or the decision has left the queue,
/// and none for any other message. The text and the JSON of a seat's
/// inbox both give what this gives.
fn case_again(l: &Loaded, m: &Message) -> Option<schema::CaseAgain> {
    l.state
        .decisions
        .values()
        .find(|d| d.awaits_case_for(m.id))
        .map(|d| schema::CaseAgain {
            decision: d.id,
            finding: m.id,
            next: format!(
                "attach its case again with `ris decision explain {}`, opening with the \
                 question and each option restated in plain words; it is read again then",
                d.id
            ),
        })
}

/// What a seat's inbox text says under `m`: the next line of
/// [`case_again`], where it gives one.
fn case_again_line(l: &Loaded, m: &Message) -> String {
    case_again(l, m)
        .map(|c| format!("next: {}\n", c.next))
        .unwrap_or_default()
}

/// A seat's inbox: the items it has in hand (`State::in_hand`), each
/// with what it needs next, the decisions the person sent back to it,
/// each with the person's line, then its current messages, newest first,
/// then one line counting the earlier ones and giving the flag that
/// shows them; with `every`, the earlier ones follow, newest first, in
/// place of the count. `checks` is as `inbox_in` takes it.
fn agent_inbox(
    l: &Loaded,
    name: &AgentName,
    every: bool,
    checks: Option<&[String]>,
    read: &Held,
    styling: Styling,
) -> (String, schema::Inbox) {
    let held: Vec<&Item> = l.state.in_hand(name).collect();
    let raiser = Actor::Agent(name.clone());
    let sent_back: Vec<&Decision> = l.state.sent_back_to(&raiser).collect();
    let messages: Vec<&Message> = l.state.messages.iter().filter(|m| &m.to == name).collect();
    let (current, earlier): (Vec<&Message>, Vec<&Message>) = messages
        .iter()
        .rev()
        .copied()
        .partition(|m| is_current(l, m));
    // What failed of a hand-over comes first: it is what the seat was
    // started for.
    let failed: String = held
        .iter()
        .filter_map(|i| read.failed.get_key_value(&i.id))
        .map(|(item, why)| {
            format!(
                "{item}: its hand-over did not land; its work said:\n{}\n",
                why.lines().map(|line| format!("  {line}")).join("\n")
            )
        })
        .collect();
    // Then a decision sent back: the seat is started for it too.
    let rewrite: String = sent_back.iter().map(|d| sent_back_lines(l, d)).collect();
    let holding = if held.is_empty() {
        "holding nothing; see `ris ready`\n".to_owned()
    } else {
        let lines: String = held
            .iter()
            .map(|i| {
                format!(
                    "holding {}\n  next: {}\n",
                    item_line(l, i, styling),
                    next_for_held(i, read)
                )
            })
            .collect();
        format!("{lines}finish what you hold before you claim another\n")
    };
    let line = |m: &&Message| {
        format!(
            "{} {:?} from {}{}: {}\n{}",
            m.id,
            m.kind,
            m.from,
            about_words(m.about),
            l.text(m.at, "body"),
            case_again_line(l, m)
        )
    };
    let which = match l.state.open_phase() {
        Some(p) => format!("about no open item and sent before {} opened", p.id),
        None => "about no open item".to_owned(),
    };
    let none = if messages.is_empty() {
        "no messages"
    } else if current.is_empty() {
        "no current messages\n"
    } else {
        ""
    };
    let current_lines: String = current.iter().map(line).collect();
    let earlier_lines = if !earlier.is_empty() && every {
        format!(
            "earlier, {which}:\n{}",
            earlier.iter().map(line).collect::<String>()
        )
    } else if !earlier.is_empty() {
        format!(
            "{} earlier message(s), {which}: `ris inbox --all` shows them",
            earlier.len()
        )
    } else {
        String::new()
    };
    let s = format!("{failed}{rewrite}{holding}{none}{current_lines}{earlier_lines}");
    (
        s.trim_end().to_owned(),
        schema::Inbox::Seat {
            holding: held.iter().map(|i| item_json(l, i)).collect(),
            next: held
                .iter()
                .map(|i| schema::HeldNext {
                    item: i.id,
                    next: next_for_held(i, read),
                })
                .collect(),
            sent_back: sent_back.iter().map(|d| decision_json(l, d)).collect(),
            case_again: messages.iter().filter_map(|m| case_again(l, m)).collect(),
            messages: messages.iter().map(|m| message_json(l, m)).collect(),
            current: current.iter().map(|m| m.id).collect(),
            earlier: earlier.len(),
            checks: checks.map(<[String]>::to_vec),
        },
    )
}

/// The line that gives `phase`'s branch, under the phase's own line:
/// only where the branch was given a name when the phase opened, since
/// the default says nothing the phase's id does not.
fn branch_line(l: &Loaded, phase: &ris_core::primitives::Phase) -> String {
    l.branch_given(phase)
        .map(|name| format!("branch: {name}\n"))
        .unwrap_or_default()
}

/// `ris audit`: the review queue, limited to `scope` (the open phase's
/// items unless `--all` is asked for). For an agent, done and merged
/// items it did not author and has not reviewed; for the person, those
/// nobody has reviewed.
pub fn audit_queue(
    l: &Loaded,
    actor: &Actor,
    scope: Scope,
    due: Option<ris_core::ids::PhaseId>,
    styling: Styling,
) -> Output {
    let queue: Vec<&Item> = l
        .state
        .items
        .values()
        .filter(|i| scope.item(i))
        .filter(|i| match actor {
            Actor::Agent(me) => l.state.awaits_review_by(i, me),
            Actor::Person => {
                matches!(i.state, ItemState::Done { .. } | ItemState::Merged { .. })
                    && i.audited_by.is_empty()
            }
        })
        .collect();
    // An agent's items that wait for their commit are listed, so that
    // the auditor knows what is coming and from whom.
    let awaiting: Vec<schema::AwaitingCommit> = match actor {
        Actor::Agent(me) => l
            .state
            .items
            .values()
            .filter(|i| scope.item(i) && l.state.awaits_commit_for(i, me))
            .map(|i| schema::AwaitingCommit {
                item: i.id,
                seat: i.author.clone(),
            })
            .collect(),
        Actor::Person => Vec::new(),
    };
    // The reviews of the whole phase are an auditor's, and are listed
    // for the open phase alone.
    let reviews = match (actor, scope) {
        (Actor::Agent(_), Scope::Open(Some(_))) => crate::reviews::due(l),
        _ => Vec::new(),
    };
    let kinds = crate::reviews::due_lines(&reviews)
        .into_iter()
        .map(|line| format!("\n{line}"))
        .collect::<String>();
    // The queued decisions an auditor has still to read are its work
    // too, whatever phase raised them.
    let to_read: Vec<schema::UnreadDecision> = match actor {
        Actor::Agent(me) => crate::standard::to_read_by(l, me)
            .into_iter()
            .map(unread_json)
            .collect(),
        Actor::Person => Vec::new(),
    };
    let nothing = queue.is_empty() && reviews.is_empty();
    let listed = if nothing {
        "nothing to review".to_owned()
    } else if queue.is_empty() {
        format!(
            "no item to review; every item of the phase has merged, so the reviews of the phase are due:{kinds}\n\
             --\nwhat a review finds goes in as items: `ris item add --reworks I-n \"...\"` for a fault in \
             an item of the phase, `--phase none` for one in code the phase did not change; \
             give each when you record the review: `--raised I-n`"
        )
    } else {
        queue
            .iter()
            .map(|i| item_line(l, i, styling))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n--\nreview: ris show I-n, the diff, the evidence; findings: ris send <author> --kind finding --about I-n \"...\"; then ris audit I-n"
            + &if reviews.is_empty() {
                String::new()
            } else {
                format!("\nthen, every item of the phase having merged:{kinds}")
            }
    };
    let drawn = due.map(|phase| l.state.spot_picks.contains_key(&phase));
    let spot = due.zip(drawn).map(|(phase, drawn)| if drawn {
        format!("spot check due for {phase}: after reading the pick, run ris audit --review spot-check")
    } else {
        format!("spot check due for {phase}: ris audit --spot-check")
    });
    // The items that wait for their commit follow what is listed, then
    // the decisions to read, and a spot check due comes last; where no
    // item or review is listed and a decision is to read or a spot
    // check is due, "nothing to review" is left out, since they are.
    let head = (!nothing || (spot.is_none() && to_read.is_empty())).then_some(listed);
    let listed = head
        .into_iter()
        .chain(awaiting.iter().map(awaiting_line))
        .chain(to_read.iter().map(to_read_line))
        .chain(spot)
        .collect::<Vec<_>>()
        .join("\n");
    // A check that fails after merges comes first: the phase's work
    // fails it until a fix lands.
    let failed: Vec<schema::AfterMergeRun> = match (actor, l.state.open_phase()) {
        (Actor::Agent(_), Some(phase)) => crate::after_merge::failed_after(l, phase.id, 0)
            .into_iter()
            .map(crate::after_merge::run_json)
            .collect(),
        _ => Vec::new(),
    };
    let text = if failed.is_empty() {
        listed
    } else {
        format!("{}\n{listed}", after_merge::failed_lines(&failed))
    };
    Output::of(
        text,
        &schema::Audit::Queue(schema::AuditQueue {
            spot_check_due: due,
            spot_check_drawn: drawn,
            queue: queue.iter().map(|i| item_json(l, i)).collect(),
            reviews_due: reviews,
            after_merge_failed: failed,
            awaiting_commit: awaiting,
            decisions_to_read: to_read,
        }),
    )
}

/// A queued decision no auditor has read as it stands, and the seat
/// that raised it, as the JSON gives it.
pub fn unread_json((d, raiser): (&Decision, &AgentName)) -> schema::UnreadDecision {
    schema::UnreadDecision {
        decision: d.id,
        raised_by: raiser.clone(),
        explained: d.explained.is_some(),
    }
}

/// A queued decision whose reading as it stands failed, with the seat
/// that raised it, as the JSON gives it.
pub fn failed_json(
    (d, raiser, read): (&Decision, &AgentName, &ris_core::primitives::Reading),
) -> schema::FailedReading {
    schema::FailedReading {
        decision: d.id,
        raised_by: raiser.clone(),
        read_by: read.by.clone(),
        failed: read.failed.clone(),
    }
}

/// What `ris phase review` says of how the decisions are written,
/// before the person starts on the queue: the figures of `phase` in one
/// line, then each queued decision no auditor has read as it stands,
/// and each whose reading failed with the points it fails.
pub fn decisions_written(
    phase: PhaseId,
    figures: &schema::metrics::DecisionsWritten,
    unread: &[schema::UnreadDecision],
    failed: &[schema::FailedReading],
) -> String {
    let head = format!(
        "decisions written in {phase}: {}",
        crate::standard::line(figures)
    );
    let unread = unread.iter().map(|d| {
        let why = if d.explained {
            "not read by an auditor as it stands"
        } else {
            "not read by an auditor: it has no case yet"
        };
        format!("  {} (raised by {}): {why}", d.decision, d.raised_by)
    });
    let failed = failed.iter().map(|d| {
        let points = d
            .failed
            .iter()
            .map(|point| point.said())
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "  {} (raised by {}): failed by {}: {points}",
            d.decision, d.raised_by, d.read_by
        )
    });
    std::iter::once(head)
        .chain(unread)
        .chain(failed)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The line `ris audit` gives a queued decision the seat has to read.
fn to_read_line(d: &schema::UnreadDecision) -> String {
    format!(
        "{id} to read, raised by {}: ris eli5 {id}, against the checklist of ris skill {}; \
         then ris decision read {id}, with --fails <point> --finding \"...\" for each point it fails",
        d.raised_by,
        ris_core::standard::SKILL,
        id = d.decision
    )
}

/// What `ris decision read` says: the reading of `decision` by `by`
/// recorded, the finding `sent` to its raiser where it failed, and how
/// many decisions are `left` for the seat to read.
pub fn decision_read(
    decision: DecisionId,
    by: &AgentName,
    sent: Option<&(ris_core::ids::MessageId, AgentName)>,
    left: usize,
) -> String {
    let outcome = match sent {
        Some((message, raiser)) => format!(
            "failed; {message} sent to {raiser} as a finding, and it is read again once its \
             case is replaced"
        ),
        None => "passed".to_owned(),
    };
    let next = match left {
        0 => "no decision is left to read".to_owned(),
        n => format!("{n} decision(s) left to read: `ris audit` lists them"),
    };
    format!("{decision} read by {by}: {outcome}\n  next: {next}")
}

/// The line `ris audit` gives a done item that waits for its commit:
/// not to review yet, and who is to hand it over.
fn awaiting_line(a: &schema::AwaitingCommit) -> String {
    let who = a
        .seat
        .as_ref()
        .map_or_else(|| "its seat".to_owned(), |s| s.to_string());
    format!(
        "{} waits for its commit: it is done, and no commit of it stands to read; \
         listed to review once {who} hands it over with ris done",
        a.item
    )
}

#[cfg(test)]
#[path = "tests/rule.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/ready.rs"]
mod ready_tests;

#[cfg(test)]
#[path = "tests/superseded.rs"]
mod superseded_tests;

#[cfg(test)]
#[path = "tests/backlog_doc.rs"]
mod backlog_tests;

#[cfg(test)]
#[path = "tests/decisions_doc.rs"]
mod decisions_tests;

#[cfg(test)]
#[path = "tests/eli5.rs"]
mod eli5_tests;

#[cfg(test)]
#[path = "tests/messages.rs"]
mod messages_tests;

#[cfg(test)]
#[path = "tests/in_hand.rs"]
mod in_hand_tests;

#[cfg(test)]
#[path = "tests/summary_views.rs"]
mod summary_tests;

#[cfg(test)]
#[path = "tests/contract.rs"]
mod contract_tests;

#[cfg(test)]
#[path = "tests/audit_queue.rs"]
mod audit_queue_tests;

#[cfg(test)]
#[path = "tests/actions.rs"]
mod actions_tests;

#[cfg(test)]
#[path = "tests/follow_ups.rs"]
mod follow_ups_tests;

#[cfg(test)]
#[path = "tests/styling.rs"]
mod styling_tests;

pub fn spot_pick(pick: &crate::schema::SpotPick) -> String {
    let head = format!(
        "spot check {} at {}: {} place(s)",
        pick.pick.unwrap_or_default(),
        pick.commit.as_deref().unwrap_or("unknown"),
        pick.places.len()
    );
    let places = pick.places.iter().enumerate().map(|(index, place)| {
        format!(
            "  {}. {}:{}-{} {}",
            index + 1,
            place.path,
            place.start,
            place.end,
            place.function
        )
    });
    std::iter::once(head).chain(places).join("\n")
}

pub fn spot_review(
    l: &Loaded,
    phase: ris_core::ids::PhaseId,
) -> Result<(Vec<schema::SpotPick>, Vec<schema::SpotFinding>), crate::project::CliError> {
    use ris_core::event::Structure;
    let picks = l
        .log
        .iter()
        .filter_map(|event| match &event.structure {
            Structure::SpotPicked { phase: p, tip, .. } if *p == phase => Some((event.seq, tip)),
            _ => None,
        })
        .map(|(seq, tip)| {
            Ok(schema::SpotPick {
                phase,
                pick: Some(seq),
                commit: Some(tip.0.clone()),
                places: crate::spot::recorded(l, seq)?,
                off: false,
            })
        })
        .collect::<Result<Vec<_>, crate::project::CliError>>()?;
    let findings = l
        .log
        .iter()
        .filter_map(|event| match &event.structure {
            Structure::SpotFinding {
                phase: p,
                pick,
                place,
                about,
                item,
            } if *p == phase => Some(schema::SpotFinding {
                pick: *pick,
                place: *place,
                about: *about,
                item: *item,
                phase: about.map(|_| phase),
                goal: l.text(l.state.items[item].at, "goal").to_owned(),
            }),
            _ => None,
        })
        .collect();
    Ok((picks, findings))
}
