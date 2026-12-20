//! A log a test writes through the core, one command after another,
//! loaded as `ris` loads a project's log. What a command decides, and
//! what it prints of the state it leaves, is a function of that loaded
//! log, so a test of either calls the function on a log made here and
//! starts no process. Beside the log, [`never_run`] gives what `ris
//! summary` reads of seats that have never run.

use ris_core::command::{Choice, Command, Tag, apply, seal};
use ris_core::event::{Event, Salt};
use ris_core::ids::{Actor, AgentName, DecisionId, EvidenceId, Hash, ItemId};
use ris_core::primitives::{DecisionClass, MessageKind};
use ris_core::state::State;
use ris_core::text::{Policy, Text};

use crate::config::{Role, SpotScope};
use crate::project::{Loaded, with_own};
use crate::schema::SummarySeat;
use crate::status::{Reads, Supervisor, in_hand_of};

/// `s` as text that passed the scan, under a policy that refuses nothing
/// a test writes.
pub(crate) fn text(s: &str) -> Text {
    Text::new("text", s, &Policy::default()).expect("the text passes the scan")
}

/// The seat named `name`.
pub(crate) fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

/// `ris item add <goal>` with nothing else given, tagged as `tag` says.
pub(crate) fn add(goal: &str, tag: Tag) -> Command {
    depending(goal, tag, &[])
}

/// `ris item add <goal>` tagged as `tag` says, with `--depends` on each
/// of the items numbered in `on`.
pub(crate) fn depending(goal: &str, tag: Tag, on: &[u32]) -> Command {
    Command::ItemAdd {
        tag,
        goal: text(goal),
        checks: vec![],
        depends_on: on.iter().copied().map(ItemId).collect(),
        carries: vec![],
        reworks: ris_core::command::Rework::Unstated,
    }
}

/// `ris claim I-<item>` as the seat `name`.
pub(crate) fn claim(item: u32, name: &str) -> Command {
    Command::Claim {
        item: ItemId(item),
        agent: seat(name),
    }
}

/// I-<item> done by the seat `name`, its checks passed with one piece
/// of evidence, as a hand-over's work records it.
pub(crate) fn done(item: u32, name: &str) -> Command {
    Command::Done {
        item: ItemId(item),
        by: seat(name),
        evidence: vec![EvidenceId(Hash::ZERO)],
    }
}

/// The person's `ris item supersede I-<item> --by I-<by>`.
pub(crate) fn supersede(item: u32, by: u32) -> Command {
    Command::Supersede {
        item: ItemId(item),
        by: ItemId(by),
        actor: Actor::Person,
    }
}

/// The person's `ris item retire I-<item> --reason <reason>`.
pub(crate) fn retire(item: u32, reason: &str) -> Command {
    Command::Retire {
        items: vec![ItemId(item)],
        reason: text(reason),
        actor: Actor::Person,
    }
}

/// `ris decision raise` by `by`, about I-<about> where one is given:
/// `question`, with `options`, recommending the first. A mechanical one
/// is given `rationale`, as the shell asks of it.
pub(crate) fn raise(
    by: Actor,
    about: Option<u32>,
    class: DecisionClass,
    question: &str,
    options: &[&str],
) -> Command {
    Command::DecisionRaise {
        by,
        about: about.map(ItemId),
        class,
        question: text(question),
        options: options.iter().map(|o| text(o)).collect(),
        recommended: 0,
        rationale: text(match class {
            DecisionClass::Mechanical => "the first is enough",
            DecisionClass::Substantive => "",
        }),
    }
}

/// The person's `ris decide D-<decision> --choose <option>`, with
/// `rationale`.
pub(crate) fn decide(decision: u32, option: usize, rationale: &str) -> Command {
    Command::Decide {
        decision: DecisionId(decision),
        by: Actor::Person,
        chosen: Choice::Option(option),
        rationale: text(rationale),
    }
}

/// `ris send <to> --kind handoff`, from `from`, about I-<about> where
/// one is given.
pub(crate) fn send(from: Actor, to: &str, about: Option<u32>, body: &str) -> Command {
    Command::MessageSend {
        from,
        to: seat(to),
        kind: MessageKind::Handoff,
        about: about.map(ItemId),
        body: text(body),
    }
}

/// The seat `name` as the one who acts.
pub(crate) fn agent(name: &str) -> Actor {
    Actor::Agent(seat(name))
}

/// What `ris summary` reads beside the log `l`, for a project whose
/// `seats`, by name and role, have never run, with no supervisor alive
/// and no check that runs after merges: each seat as
/// `status::summary_seats` gives one that has no run file and no work
/// running, holding what the log gives it.
pub(crate) fn never_run(l: &Loaded, seats: &[(&str, Role)]) -> Reads {
    Reads {
        running: Vec::new(),
        seats: seats
            .iter()
            .map(|&(name, role)| {
                let (claim, claim_state) = in_hand_of(l, name).unzip();
                SummarySeat {
                    seat: name.to_owned(),
                    role,
                    running: false,
                    claim,
                    claim_state,
                    activity: None,
                    stopped: None,
                    attended: false,
                    next: Some(format!("ris up {name}")),
                    merge_line: None,
                    work: Vec::new(),
                }
            })
            .collect(),
        reviewed: false,
        supervisor: Supervisor {
            alive: false,
            due: false,
        },
        after_merge: Vec::new(),
    }
}

/// `ris phase open <goal>`.
pub(crate) fn open(goal: &str) -> Command {
    Command::PhaseOpen {
        goal: text(goal),
        move_on: false,
        branch: None,
    }
}

/// The log `commands` write to an empty project, loaded. Each command
/// is applied to the state the ones before it left, and its events are
/// sealed at one time, later than the command before. Panics, naming
/// the command, where one is refused.
pub(crate) fn loaded(commands: impl IntoIterator<Item = Command>) -> Loaded {
    loaded_with(SpotScope::Off, commands)
}

/// [`loaded`], for a project whose configuration gives the spot check
/// `scope`, as a project made with the template does `codebase`.
pub(crate) fn loaded_with(scope: SpotScope, commands: impl IntoIterator<Item = Command>) -> Loaded {
    after(Loaded::new(Vec::new(), State::default(), scope), commands)
}

/// The log of `before` with what `commands` write after it, loaded, as
/// [`loaded`] writes them.
pub(crate) fn after(before: Loaded, commands: impl IntoIterator<Item = Command>) -> Loaded {
    commands
        .into_iter()
        .fold(before, |l, command| written(l, &command, |e| e))
}

/// The log of `before` with what `command` writes after it, its text
/// removed, as a removal leaves an event: sealed whole, then stripped
/// of its text.
pub(crate) fn after_removed(before: Loaded, command: Command) -> Loaded {
    written(before, &command, Event::redacted)
}

/// `l` with the events `command` writes, sealed as [`loaded`] seals
/// them and each then passed through `kept`.
fn written(l: Loaded, command: &Command, kept: impl Fn(Event) -> Event) -> Loaded {
    let effects = apply(&l.state, command)
        .unwrap_or_else(|refusal| panic!("{:?} refused: {refusal}", command.kind()));
    let at = l.log.len() as u64 + 1;
    let events: Vec<Event> = seal(&l.state, effects, at, || Salt([0; 16]))
        .into_iter()
        .map(kept)
        .collect();
    let scope = l.spot_scope;
    with_own(l, &events, scope).expect("the log folds")
}
