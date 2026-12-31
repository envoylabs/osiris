//! A log a test writes through the core, one command after another,
//! loaded as `ris` loads a project's log. What a command decides, and
//! what it prints of the state it leaves, is a function of that loaded
//! log, so a test of either calls the function on a log made here and
//! starts no process. Beside the log, [`never_run`] gives what `ris
//! summary` reads of seats that have never run.

use ris_core::command::{Choice, Command, Tag, apply, seal};
use ris_core::event::{Event, Salt};
use ris_core::fact::{Check, Fact, Facts};
use ris_core::ids::{ActionId, Actor, AgentName, DecisionId, EvidenceId, Hash, ItemId};
use ris_core::primitives::{DecisionClass, MessageKind, RetireKind, ReviewKind};
use ris_core::state::State;
use ris_core::text::{Policy, Text};

use crate::config::{Role, SpotScope};
use crate::project::{Loaded, with_own};
use crate::schema::{RunningCheck, SeatWork, SummarySeat, WorkStage};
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

/// The person's `ris item add <goal>` with nothing else given, tagged as
/// `tag` says. Every `ris item add` here is the person's but
/// [`added_by`]'s.
pub(crate) fn add(goal: &str, tag: Tag) -> Command {
    depending(goal, tag, &[])
}

/// `ris item add <goal>` in the open phase, run by `by`.
pub(crate) fn added_by(goal: &str, by: Actor) -> Command {
    Command::ItemAdd {
        tag: Tag::Open,
        goal: text(goal),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: ris_core::command::Rework::Unstated,
        further: false,
        by,
    }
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
        further: false,
        by: Actor::Person,
    }
}

/// `ris item add <goal> --check <check>` for each of `checks`, in the
/// open phase; none given is `--no-checks`, as the shell sends it.
pub(crate) fn checked(goal: &str, checks: &[&str]) -> Command {
    Command::ItemAdd {
        tag: Tag::Open,
        goal: text(goal),
        checks: checks
            .iter()
            .map(|c| ris_core::ids::CheckId((*c).to_owned()))
            .collect(),
        depends_on: vec![],
        carries: vec![],
        reworks: ris_core::command::Rework::Unstated,
        further: false,
        by: Actor::Person,
    }
}

/// `ris item add <goal> --carries D-<decision>`, in the open phase.
pub(crate) fn carrying(goal: &str, decision: u32) -> Command {
    Command::ItemAdd {
        tag: Tag::Open,
        goal: text(goal),
        checks: vec![],
        depends_on: vec![],
        carries: vec![DecisionId(decision)],
        reworks: ris_core::command::Rework::Unstated,
        further: false,
        by: Actor::Person,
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

/// I-<item>'s merge, landed at a commit, as a merge's work records it.
pub(crate) fn merge(item: u32) -> Command {
    Command::Merge {
        item: ItemId(item),
        commit: ris_core::ids::CommitHash(format!("commit-of-{item}")),
        lines: None,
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
    retire_all(&[item], reason)
}

/// The person's `ris item retire <items> --reason <reason>`, the items
/// listed in the order given.
pub(crate) fn retire_all(items: &[u32], reason: &str) -> Command {
    Command::Retire {
        items: items.iter().copied().map(ItemId).collect(),
        reason: text(reason),
        kind: None,
        actor: Actor::Person,
    }
}

/// The person's `ris item retire I-<item> --reason <reason> --kind
/// <kind>`.
pub(crate) fn retire_as(item: u32, kind: RetireKind, reason: &str) -> Command {
    Command::Retire {
        items: vec![ItemId(item)],
        reason: text(reason),
        kind: Some(kind),
        actor: Actor::Person,
    }
}

/// `<seat>`'s `ris item retire-request I-<item> --reason <reason>`.
pub(crate) fn retire_request(item: u32, seat: &str, reason: &str) -> Command {
    Command::RetireRequest {
        item: ItemId(item),
        reason: text(reason),
        kind: None,
        actor: agent(seat),
    }
}

/// `<seat>`'s `ris item retire-request I-<item> --reason <reason> --kind
/// <kind>`.
pub(crate) fn retire_request_as(item: u32, seat: &str, kind: RetireKind, reason: &str) -> Command {
    Command::RetireRequest {
        item: ItemId(item),
        reason: text(reason),
        kind: Some(kind),
        actor: agent(seat),
    }
}

/// `ris release I-<item>` as the seat `name`.
pub(crate) fn release(item: u32, name: &str) -> Command {
    Command::Release {
        item: ItemId(item),
        by: agent(name),
    }
}

/// What ris records when it passes I-<item> on from the seat `name`,
/// stopped on a usage limit, with no reset known and no note.
pub(crate) fn pass_on(item: u32, name: &str) -> Command {
    Command::PassOn {
        item: ItemId(item),
        seat: seat(name),
        actor: Actor::Person,
        resets_at: None,
        files: None,
        words: None,
    }
}

/// The record `ris claim` makes where the brief it gave the seat `name`
/// for I-<item> said that cited code had changed.
pub(crate) fn cited_change_shown(item: u32, name: &str) -> Command {
    Command::CitedChangeShow {
        item: ItemId(item),
        to: seat(name),
    }
}

/// The person's `ris item retire-request I-<item> --refuse --reason
/// <reason>`.
pub(crate) fn retire_refuse(item: u32, reason: &str) -> Command {
    Command::RetireRefuse {
        item: ItemId(item),
        reason: text(reason),
        actor: Actor::Person,
    }
}

/// `ris item add <goal> --reworks I-<of>`, in the open phase.
pub(crate) fn reworking(goal: &str, of: u32) -> Command {
    Command::ItemAdd {
        tag: Tag::Open,
        goal: text(goal),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: ris_core::command::Rework::Of(ItemId(of)),
        further: false,
        by: Actor::Person,
    }
}

/// The person's `ris action raise <what> --done-when <done_when>`,
/// with `--blocks` and `--informs` each of the items numbered.
pub(crate) fn raise_action(
    what: &str,
    done_when: &str,
    blocks: &[u32],
    informs: &[u32],
) -> Command {
    Command::RaiseAction {
        by: Actor::Person,
        what: text(what),
        done_when: text(done_when),
        blocks: blocks.iter().copied().map(ItemId).collect(),
        informs: informs.iter().copied().map(ItemId).collect(),
    }
}

/// The person's `ris action check A-<action> --command <check>`.
pub(crate) fn action_check(action: u32, check: &str) -> Command {
    Command::SetActionCheck {
        action: ActionId(action),
        by: Actor::Person,
        check: text(check),
    }
}

/// The person's `ris action done A-<action> --reason <note>`.
pub(crate) fn action_done(action: u32, note: &str) -> Command {
    Command::ActionDone {
        action: ActionId(action),
        by: Actor::Person,
        evidence: vec![],
        note: Some(text(note)),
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

/// `ris decision explain D-<decision>` by `by`, for a decision of two
/// options: a summary that says what happens today, a point for the
/// first option and one against the second, and the facts it rests on,
/// one checked against the decision itself and one not checked.
pub(crate) fn explain(decision: u32, by: Actor) -> Command {
    Command::Explain {
        decision: DecisionId(decision),
        by,
        summary: text("Today the merge waits; the question is whether it goes on"),
        pros: vec![(0, text("nothing changes for the person"))],
        cons: vec![(1, text("a merge may land unseen"))],
        why: text("the first is what the person knows"),
        facts: facts(decision),
    }
}

/// The facts [`explain`] gives D-<decision>'s case.
pub(crate) fn facts(decision: u32) -> Facts {
    Facts::Listed(vec![
        Fact {
            fact: text("the decision asks whether the merge goes on"),
            how: text(&DecisionId(decision).to_string()),
            check: Check::Decision(DecisionId(decision)),
        },
        Fact {
            fact: text("no seat has asked for it"),
            how: text("the messages of other projects are not read here"),
            check: Check::Unchecked,
        },
    ])
}

/// The person's `ris decision send-back D-<decision> --reason
/// <unclear>`.
pub(crate) fn send_back(decision: u32, unclear: &str) -> Command {
    Command::SendBack {
        decision: DecisionId(decision),
        by: Actor::Person,
        why: text(unclear),
    }
}

/// `ris decision read D-<decision>` by the seat `by`: passed where
/// `fails` is empty, and otherwise `--fails` each of them with a
/// finding.
pub(crate) fn read(decision: u32, by: &str, fails: &[ris_core::standard::ReaderPoint]) -> Command {
    Command::ReadDecision {
        decision: DecisionId(decision),
        by: seat(by),
        verdict: if fails.is_empty() {
            ris_core::command::Verdict::Passed
        } else {
            ris_core::command::Verdict::Failed {
                points: fails.to_vec(),
                finding: text("say which option is what happens now"),
            }
        },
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

/// `ris decision follow D-<decision>` by `by`.
pub(crate) fn follow(decision: u32, by: Actor) -> Command {
    Command::FollowUpTake {
        decision: DecisionId(decision),
        by,
    }
}

/// `ris decision unfollow D-<decision>` by `by`.
pub(crate) fn unfollow(decision: u32, by: Actor) -> Command {
    Command::FollowUpReturn {
        decision: DecisionId(decision),
        by,
    }
}

/// `ris decision followed D-<decision>` by `by`: `--item` each of the
/// items numbered in `items`, or with none, `--none --reason <why>`.
pub(crate) fn followed(decision: u32, by: Actor, items: &[u32], why: Option<&str>) -> Command {
    Command::FollowUpRecord {
        decision: DecisionId(decision),
        by,
        items: items.iter().copied().map(ItemId).collect(),
        why: why.map(text),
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
                    stop_said: None,
                    attended: false,
                    next: Some(format!("ris up {name}")),
                    next_said: crate::status::back_said(
                        name,
                        None,
                        Some(&format!("ris up {name}")),
                    ),
                    merge_line: None,
                    work: Vec::new(),
                    in_hand: l.state.in_hand(&seat(name)).map(|i| i.id).collect(),
                    waits: crate::held::waits(l, &seat(name)),
                    faults: Vec::new(),
                    run: None,
                }
            })
            .collect(),
        reviewed: false,
        supervisor: Supervisor {
            last_end: None,
            latest_run: None,
            alive: false,
            due: false,
            queued: Vec::new(),
        },
        after_merge: Vec::new(),
    }
}

/// The check `test` of `ris done`, running for 25 minutes, usually 6
/// minutes over 4 runs, with kite running it too; marked possibly stuck
/// where `stuck`.
pub(crate) fn running_test(stuck: bool) -> RunningCheck {
    RunningCheck {
        check: "test".into(),
        stage: ris_core::primitives::CheckStage::Done,
        seconds: 25 * 60,
        usual_seconds: Some(6 * 60),
        usual_runs: 4,
        alongside: vec!["kite".into()],
        stuck,
    }
}

/// The handed-over work of I-<item>, waited for, at its checks, running
/// `check` where one runs.
pub(crate) fn at_checks(item: u32, check: Option<RunningCheck>) -> SeatWork {
    SeatWork {
        item: ItemId(item),
        command: "done".into(),
        waited: true,
        merge_lock: None,
        stage: WorkStage::Checks,
        said: crate::status::stage_said(WorkStage::Checks, None, None),
        merge_line: None,
        check,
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
/// sealed at one time, later than the command before. Panics, giving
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
    let events: Vec<Event> = seal(&l.state, effects, at, |_| Salt([0; 16]))
        .into_iter()
        .map(kept)
        .collect();
    with_own(l, &events).expect("the log folds")
}

/// `l`'s log, loaded for a project whose configuration asks for
/// `reviews` and is otherwise `l`'s.
pub(crate) fn wanting(l: Loaded, reviews: Vec<ReviewKind>) -> Loaded {
    Loaded::configured(
        l.log,
        l.state,
        l.spot_scope,
        reviews,
        l.prices,
        l.merged_files,
    )
}

/// `l`'s log, loaded for a project whose configuration gives `prices`
/// for its models' tokens and is otherwise `l`'s.
pub(crate) fn priced(l: Loaded, prices: crate::prices::Prices) -> Loaded {
    Loaded::configured(
        l.log,
        l.state,
        l.spot_scope,
        l.reviews,
        prices,
        l.merged_files,
    )
}

/// `ris item phase` as the person.
pub(crate) fn retag(item: u32, phase: Option<u32>) -> Command {
    Command::Tag {
        item: ItemId(item),
        phase: phase.map(ris_core::ids::PhaseId),
        actor: Actor::Person,
    }
}

/// heron's substantive decision about I-<about>.
pub(crate) fn set_aside(about: u32, question: &str) -> Command {
    raise(
        agent("heron"),
        Some(about),
        DecisionClass::Substantive,
        question,
        &["a", "b"],
    )
}

/// One done item, one set aside and two ready for the retirement views.
pub(crate) fn before_retirement() -> [Command; 9] {
    [
        open("first"),
        add("done never merged", Tag::Open),
        add("set aside", Tag::Open),
        add("never started", Tag::Open),
        add("still wanted", Tag::Open),
        claim(1, "heron"),
        done(1, "heron"),
        claim(2, "heron"),
        set_aside(2, "which way"),
    ]
}

/// An action blocking I-1 and informing I-2.
pub(crate) fn linked_action() -> [Command; 4] {
    [
        open("actions"),
        add("the runner", Tag::Open),
        add("go", Tag::Open),
        raise_action("add a builder seat", "ris status lists it", &[1], &[2]),
    ]
}
