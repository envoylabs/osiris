//! Refusals: the typed answer when a command cannot be applied.
//!
//! A refusal is part of the contract, not an error path: an agent reads
//! it and knows what to do next. Variants are added as commands are.

use serde::{Deserialize, Serialize};

use crate::fact::Missing;
use crate::ids::{ActionId, Actor, AgentName, DecisionId, ItemId, MessageId, PhaseId};
use crate::retire_answers;
use crate::standard::{self, Fault};
use crate::text::Category;
use crate::transitions::CommandKind;

/// The word every refusal ris prints begins with: a command's
/// (`refused: ...`, [`refused`]) and the hook's (`refused by osiris:
/// ...`). An adapter reads a run's output for it to tell that a seat's
/// call was refused, so it is stated here and nowhere else.
pub const REFUSED: &str = "refused";

/// `body` as a command prints a refusal of it: `refused: <body>`.
pub fn refused(body: impl std::fmt::Display) -> String {
    format!("{REFUSED}: {body}")
}

/// Why a command was not applied.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, derive_more::Display)]
#[serde(rename_all = "snake_case")]
#[display("{}", refused(self.body()))]
pub enum Refusal {
    /// A free-text field failed the confidentiality scan. The match is
    /// never echoed: only the field and the category are given.
    Confidential {
        /// The field that was refused, as the caller gave it.
        field: String,
        /// What kind of thing the scan found.
        category: Category,
    },
    /// The command needs an open phase and there is none.
    NoOpenPhase,
    SpotPickChanged,
    /// A leap is the person's: it puts code before them to read.
    LeapIsForThePerson,
    /// A leap was drawn for this phase, which is no longer the open one.
    LeapPhaseChanged(PhaseId),
    /// No leap of the open phase was drawn at this event.
    NotALeap(u64),
    /// Only one phase is open at a time.
    PhaseAlreadyOpen,
    /// No item has this id.
    UnknownItem(ItemId),
    /// No decision has this id.
    UnknownDecision(DecisionId),
    /// The command is not allowed from the item's current state. The
    /// transition table is the specification.
    IllegalItemTransition {
        item: ItemId,
        /// The item's state, as the table calls it.
        state: &'static str,
        command: CommandKind,
    },
    /// The command is not allowed from the decision's current state.
    IllegalDecisionTransition {
        decision: DecisionId,
        state: &'static str,
        command: CommandKind,
    },
    /// The item depends on items that have not merged.
    DependenciesOpen {
        item: ItemId,
        waiting_on: Vec<ItemId>,
    },
    /// Only the agent holding an item may act on it.
    NotTheClaimant {
        item: ItemId,
        holder: AgentName,
    },
    /// Done means evidence; none was attached.
    NoEvidence(ItemId),
    /// The chosen option is out of range.
    NoSuchOption {
        decision: DecisionId,
        chosen: usize,
        options: usize,
    },
    /// A decision needs at least two options, and the recommendation
    /// must be one of them.
    MalformedDecision,
    /// A substantive decision is the person's to take.
    SubstantiveIsForThePerson(DecisionId),
    /// A message must go to a named agent other than its sender.
    MessageToSelf,
    /// An agent cannot audit an item it authored.
    AuditOwnWork(ItemId),
    /// This agent has already reviewed this item.
    AlreadyAudited {
        item: ItemId,
        by: AgentName,
    },
    /// Only the decision's raiser, or the person, explains it.
    NotTheRaiser(DecisionId),
    /// An explanation needs a summary, a reason for the recommendation,
    /// and at least one pro or con for every option.
    ThinExplanation(DecisionId),
    /// A case a seat writes for the person lists no fact it rests on,
    /// checked or not, and does not say why it rests on none; or it says
    /// it rests on none and gives no reason.
    NoFactsListed(DecisionId),
    /// What the check of the `fact`th fact a case lists, from 1, cites
    /// is not where it says.
    FactNotFound {
        decision: DecisionId,
        fact: usize,
        missing: Missing,
    },
    /// A decision a seat writes for the person fails points of the
    /// standard that a program checks ([`crate::standard`]).
    NotAsADecisionIsWritten {
        faults: Vec<Fault>,
    },
    /// Sending a decision back as unclear is the person's to do.
    SendBackIsForThePerson(DecisionId),
    /// A decision is sent back with a line saying what is unclear; this
    /// gave none.
    SendBackNeedsReason(DecisionId),
    /// Only the decision's raiser writes it again.
    RewriteIsForTheRaiser(DecisionId),
    /// An auditor reads a decision a seat wrote for the person; this
    /// one the person raised.
    ReadIsOfASeatsDecision(DecisionId),
    /// A seat does not read a decision it raised itself.
    ReadOwnDecision(DecisionId),
    /// A decision is read with its case; this one has none yet.
    NoCaseToRead(DecisionId),
    /// A reading that fails a decision lists the points it fails; this
    /// listed none.
    FailedReadingNamesNoPoint(DecisionId),
    /// Replacing an item is the person's to do.
    SupersedeIsForThePerson(ItemId),
    /// The seat is paused: it takes nothing new until resumed.
    SeatPaused(AgentName),
    /// The seat was brought down at its commit (`ris down --at-commit`):
    /// its merge of the item waits for `ris up`.
    MergeWaitsForUp {
        seat: AgentName,
        item: ItemId,
    },
    /// Pausing and resuming seats is the person's to do.
    SeatControlIsForThePerson,
    /// No action has this id.
    UnknownAction(ActionId),
    /// The command is not allowed from the action's current state.
    IllegalActionTransition {
        action: ActionId,
        state: &'static str,
        command: CommandKind,
    },
    /// Only the person does a person action.
    ActionIsForThePerson(ActionId),
    /// Only the person raises a person action: it is their own to-do.
    RaiseActionIsForThePerson,
    /// Done means a result: evidence, or a note.
    ActionNeedsResult(ActionId),
    /// An action says what to do and how to tell it is done.
    MalformedAction,
    /// A merged or superseded item is settled; nothing new attaches to it.
    SettledItem(ItemId),
    /// The seat's agent is already running, since the given event.
    AlreadyRunning {
        seat: AgentName,
        since: u64,
    },
    /// No run of the seat's agent is recorded as running.
    NotRunning(AgentName),
    /// An item is replaced by another item that is not itself replaced
    /// and does not depend, directly or through other items, on it.
    NotAReplacement {
        item: ItemId,
        by: ItemId,
    },
    /// An agent claims only the open phase's items; this one is tagged
    /// for another phase, or for none (`phase` is then null).
    NotInOpenPhase {
        item: ItemId,
        phase: Option<PhaseId>,
    },
    /// Bringing an item into the phase is the person's to do.
    BringInIsForThePerson(ItemId),
    /// The item is already in the open phase.
    AlreadyInOpenPhase(ItemId),
    /// An item is tagged for the open phase, a later one or none; this
    /// phase is closed.
    PhaseIsClosed(PhaseId),
    /// The item already has this tag (`phase` null: none).
    AlreadyTagged {
        item: ItemId,
        phase: Option<PhaseId>,
    },
    /// Moving an item into or out of the open phase is the person's to
    /// do: it changes the scope of the work in hand.
    ScopeIsForThePerson(ItemId),
    /// Reviewing the phase is the person's step before closing it.
    ReviewIsForThePerson,
    /// Retiring items is the person's to do: it is final.
    RetireIsForThePerson,
    /// A retirement records why; the reason given was empty.
    RetireNeedsReason,
    /// A retirement cites at least one item.
    NothingToRetire,
    /// Items left in the work wait on this one, so it would hold them
    /// for ever; it is retired only with them, in the same command.
    RetireWaitedOn {
        item: ItemId,
        waiting: Vec<ItemId>,
    },
    /// The item's merge is in the line of merges, asked for and not
    /// ended: retiring it then could leave its commit on the branch
    /// with the item out of the work.
    RetireWhileMerging(ItemId),
    /// A request to retire an item is a seat's, for the person to
    /// answer; the person retires the item instead.
    RetireRequestIsForASeat(ItemId),
    /// The item already has an open request to retire it.
    RetireAlreadyRequested(ItemId),
    /// No request to retire the item is open, so there is none to
    /// refuse.
    NoRetireRequest(ItemId),
    /// Refusing a request to retire an item is the person's answer.
    RetireRefuseIsForThePerson(ItemId),
    /// An item cannot depend on a retired one, which never merges.
    DependsOnRetired(ItemId),
    /// The item already depends on every item it was to depend on.
    AlreadyDependsOn(ItemId),
    /// `on` is the item, or waits on it, directly or through other
    /// items: the item would wait on itself and never be ready.
    WouldWaitOnItself {
        item: ItemId,
        on: ItemId,
    },
    /// A new item cites as the work it corrects an item that has not
    /// merged: a fault in work not yet merged is a finding for its
    /// author.
    ReworksUnmerged(ItemId),
    /// A new item's goal cites `message`, a finding about `item`, which
    /// has merged, and the item says neither that it corrects that work
    /// nor that it does not.
    FindingNotReworked {
        message: MessageId,
        item: ItemId,
    },
    /// A new item's goal cites `message`, a finding that `item`, neither
    /// retired nor superseded, is already for, and the add does not say
    /// it is meant as a further item for it.
    FindingHasItem {
        message: MessageId,
        item: ItemId,
    },
    /// Only a taken substantive decision has a follow-up; this one is
    /// open, or mechanical.
    NoFollowUp(DecisionId),
    /// Another seat, or the person, holds the decision's follow-up.
    FollowUpHeld {
        decision: DecisionId,
        holder: Actor,
    },
    /// The decision's follow-up is in the queue, held by no one, so
    /// there is nothing to give back.
    FollowUpNotHeld(DecisionId),
    /// A setup fault is about an item only where the seat that reports it
    /// has the item in hand.
    FaultAboutItemNotHeld {
        item: ItemId,
        seat: AgentName,
    },
    /// What follows from the decision is already recorded, or it was
    /// taken before follow-ups were recorded and is not queued.
    AlreadyFollowedUp(DecisionId),
    /// A follow-up lists the items that carry the decision out, or
    /// says why none is needed; this did neither.
    FollowUpNeedsReason(DecisionId),
    /// No phase has this id.
    UnknownPhase(PhaseId),
    /// A push is recorded for a closed phase; this one is open.
    PhaseNotClosed(PhaseId),
    /// The phase's push is already recorded, which is once.
    PushRecorded(PhaseId),
}

impl Refusal {
    /// What the actor should do about it, in one line.
    pub fn next_step(&self) -> String {
        match self {
            Self::Confidential { field, category } => format!(
                "remove the {} from `{field}` and try again; \
                 harness state and commits never carry one",
                category.noun()
            ),
            Self::NoOpenPhase => "open a phase first: `ris phase open`".into(),
            Self::PhaseAlreadyOpen => {
                "close the open phase first: `ris phase close`, after review".into()
            }
            Self::UnknownItem(_) => "list items with `ris ready` or `ris report`".into(),
            Self::UnknownDecision(_) => "list decisions with `ris inbox`".into(),
            Self::SpotPickChanged => {
                "refresh the phase and pick with `ris audit --spot-check`".into()
            }
            Self::LeapIsForThePerson => "leave it to the person, who runs `ris leap`".into(),
            Self::LeapPhaseChanged(_) | Self::NotALeap(_) => {
                "draw a leap of the open phase with `ris leap`, which prints its number".into()
            }
            Self::IllegalItemTransition {
                item,
                state,
                command,
            } => match (*state, command) {
                ("retired", _) => format!(
                    "nothing to do: {item} is out of the work for good; `ris show {item}` says \
                     why, and `ris ready` lists what to take"
                ),
                ("superseded", _) => format!(
                    "nothing to do: {item} was replaced; `ris show {item}` gives the item that \
                     replaced it"
                ),
                ("merged", CommandKind::Retire) => format!(
                    "{item} has merged and stays; a change to its work is a new item: `ris item \
                     add --reworks {item} \"...\"`"
                ),
                ("claimed", CommandKind::Claim) => {
                    "another agent holds it; take another item from `ris ready`".into()
                }
                ("blocked", CommandKind::Claim) => {
                    "it waits on a decision; take another item from `ris ready`".into()
                }
                (
                    _,
                    CommandKind::Done
                    | CommandKind::RaiseMechanical
                    | CommandKind::RaiseSubstantive,
                ) => "claim it first: `ris claim <item>`".into(),
                ("merged", _) => "it has merged; further work is a new item".into(),
                ("done", CommandKind::RetireRequest) => {
                    "it is finished and waits for its merge; a retire request is for an item \
                     not finished"
                        .into()
                }
                ("done", CommandKind::Depend) => {
                    "nothing to record: a dependency holds back a claim, and it is finished".into()
                }
                _ => "see its state in `ris report`".into(),
            },
            Self::IllegalDecisionTransition {
                decision, state, ..
            } => match *state {
                "sent_back" => format!(
                    "it is sent back to its raiser to be written again; it is back in the \
                     person's queue once written: `ris show {decision}`"
                ),
                "open" => {
                    format!("it is in the person's queue and not sent back; `ris show {decision}`")
                }
                _ => format!(
                    "a decision in state {state} is settled; raise a new one to supersede it"
                ),
            },
            Self::DependenciesOpen { waiting_on, .. } => format!(
                "wait for {} to merge, or take another item from `ris ready`",
                join(waiting_on)
            ),
            Self::NotTheClaimant { holder, .. } => {
                format!("the item is held by {holder}; message them or take another item")
            }
            Self::NoEvidence(_) => {
                "run the item's checks, or attach evidence with `--evidence <file>`".into()
            }
            Self::NoSuchOption { options, .. } => {
                format!("choose an option from 0 to {}", options.saturating_sub(1))
            }
            Self::MalformedDecision => "give at least two options and recommend one of them".into(),
            Self::SubstantiveIsForThePerson(_) => {
                "leave it in the queue; the person takes it at review, with `ris decide`".into()
            }
            Self::MessageToSelf => "address the message to another agent".into(),
            Self::AuditOwnWork(_) => {
                "another seat audits it; take the next item in `ris audit`".into()
            }
            Self::AlreadyAudited { .. } => "take the next item in `ris audit`".into(),
            Self::NotTheRaiser(d) => {
                format!("ask its raiser to explain it: `ris show {d}` says who raised it")
            }
            Self::ThinExplanation(_) => {
                "give --summary, --reason, and a --pro or --con for every option".into()
            }
            Self::NoFactsListed(_) => {
                "give each fact the case rests on with --fact \"the fact | how it was checked\", \
                 one you could not check with --unchecked \"the fact | why not\", or, where it \
                 rests on none, --no-facts \"why\""
                    .into()
            }
            Self::FactNotFound { .. } => {
                "check the fact where it is recorded and cite that, or give it with --unchecked \
                 \"the fact | why not\""
                    .into()
            }
            Self::NotAsADecisionIsWritten { .. } => format!(
                "write it as `ris skill {}` says, and give the command again",
                standard::SKILL
            ),
            Self::SendBackIsForThePerson(d) => format!(
                "the person sends a decision back; a seat that finds {d} unclear sends its \
                 raiser a finding about its item"
            ),
            Self::SendBackNeedsReason(d) => {
                format!(
                    "say what is unclear: `ris decision send-back {d} --reason \"<what is unclear>\"`"
                )
            }
            Self::RewriteIsForTheRaiser(d) => {
                format!("leave it to its raiser: `ris show {d}` says who raised it")
            }
            Self::ReadIsOfASeatsDecision(_) => {
                "leave it: what the person writes for themselves is held to no standard".into()
            }
            Self::ReadOwnDecision(_) => {
                "another auditor reads it; take the next decision in `ris audit`".into()
            }
            Self::NoCaseToRead(d) => {
                format!("read it once its raiser has attached the case: `ris show {d}` says who raised it")
            }
            Self::FailedReadingNamesNoPoint(d) => format!(
                "give each point it fails: `ris decision read {d} --fails <point> --finding \
                 \"<what to change>\"`"
            ),
            Self::SeatPaused(seat) => {
                format!("stop here: the person resumes the seat with `ris seat resume {seat}`")
            }
            Self::MergeWaitsForUp { item, .. } => format!(
                "end the session: after `ris up`, your inbox gives `ris merge {item}` as next"
            ),
            Self::SeatControlIsForThePerson => "ask the person; seats are theirs to pause".into(),
            Self::UnknownAction(_) => "list actions with `ris inbox`".into(),
            Self::IllegalActionTransition { .. } => {
                "it is done; raise a new action if more is needed".into()
            }
            Self::ActionIsForThePerson(_) => {
                "leave it to the person; it shows in their inbox".into()
            }
            Self::RaiseActionIsForThePerson => {
                "raise an item for a fault in the harness or the code (`ris item add`), \
                 or a decision for a judgement (`ris decision raise`)"
                    .into()
            }
            Self::ActionNeedsResult(_) => "attach --evidence <file>, or give --reason".into(),
            Self::MalformedAction => "give what to do and --done-when".into(),
            Self::SettledItem(_) => "link the action to an item still in motion".into(),
            Self::AlreadyRunning { seat, .. } => format!(
                "it is working; if its process is gone, record that with `ris seat stopped {seat}`"
            ),
            Self::NotRunning(_) => "nothing to record; `ris status` shows what runs".into(),
            Self::SupersedeIsForThePerson(_) => {
                "raise it with the person, who runs `ris item supersede`".into()
            }
            Self::NotAReplacement { .. } => {
                "give an item that is not this one, not superseded and not waiting on this one; \
                 add one with `ris item add`"
                    .into()
            }
            Self::NotInOpenPhase { item, .. } => format!(
                "take another item from `ris ready`; the person brings {item} into the phase \
                 with `ris item bring-in {item}`"
            ),
            Self::BringInIsForThePerson(_) => {
                "raise it with the person, who runs `ris item bring-in`".into()
            }
            Self::AlreadyInOpenPhase(_) => "nothing to do; `ris ready` offers it".into(),
            Self::PhaseIsClosed(_) => {
                "give the open phase, a later one by its number, or `none`".into()
            }
            Self::AlreadyTagged { item, .. } => format!("nothing to do; `ris show {item}`"),
            Self::ScopeIsForThePerson(item) => {
                format!("raise it with the person, who runs `ris item phase {item} <P-n|none>`")
            }
            Self::ReviewIsForThePerson => {
                "leave it to the person, who runs `ris phase review` before closing".into()
            }
            Self::RetireIsForThePerson => {
                "ask the person to: `ris item retire-request <item> --reason \"<why>\"`".into()
            }
            Self::RetireRequestIsForASeat(item) => {
                format!("retire it yourself: `{}`", retire_answers::retire(item))
            }
            Self::RetireAlreadyRequested(_) => {
                "it waits on the person's answer; take another item from `ris ready`".into()
            }
            Self::NoRetireRequest(item) => format!("see what holds it: `ris show {item}`"),
            Self::RetireRefuseIsForThePerson(item) => format!(
                "leave it to the person, who retires {item} (`{}`) or refuses the request (`{}`)",
                retire_answers::retire(item),
                retire_answers::refuse(item)
            ),
            Self::RetireNeedsReason => "say why with --reason \"<why>\"".into(),
            Self::NothingToRetire => "give the items: `ris item retire I-n [I-m ...]`".into(),
            Self::RetireWaitedOn { item, waiting } => format!(
                "retire {} in the same command as {item}, or leave {item} in the work",
                join(waiting)
            ),
            Self::RetireWhileMerging(item) => format!(
                "wait for the merge to end, which `ris status` shows, and run the command again \
                 if {item} has not merged"
            ),
            Self::ReworksUnmerged(item) => format!(
                "send the fault to {item}'s author as a finding (`ris send <author> --kind \
                 finding --about {item} \"...\"`), or leave out --reworks"
            ),
            Self::FindingNotReworked { message, item } => format!(
                "give `--reworks {item}` where the item corrects {item}'s work, or \
                 `--no-rework` where it cites {message} and does not"
            ),
            Self::FindingHasItem { message, item } => format!(
                "read {item} (`ris show {item}`), and add this item only where it asks for \
                 something {item} does not, with `--further`; where it cites {message} only \
                 as an example, give `--no-rework`"
            ),
            Self::DependsOnRetired(item) => {
                format!(
                    "leave {item} out of what the item depends on; `ris show {item}` says why \
                     it was retired"
                )
            }
            Self::AlreadyDependsOn(item) => format!("nothing to do; `ris show {item}`"),
            Self::WouldWaitOnItself { on, .. } => {
                format!("leave {on} out; `ris show {on}` lists what it depends on")
            }
            Self::NoFollowUp(d) => {
                format!("nothing follows from {d} until the person takes it; `ris show {d}`")
            }
            Self::FollowUpHeld { holder, .. } => {
                format!("{holder} is following it up; take another from `ris decision follow-ups`")
            }
            Self::FollowUpNotHeld(d) => {
                format!("nothing to give back; take it with `ris decision follow {d}`")
            }
            Self::FaultAboutItemNotHeld { .. } => {
                "give --about the item you hold, which `ris inbox` lists, or leave it out where you \
                 hold none"
                    .into()
            }
            Self::AlreadyFollowedUp(d) => format!(
                "nothing to do; `ris show {d}` shows what follows from it, and a further item \
                 cites it with `ris item add --carries {d}`"
            ),
            Self::FollowUpNeedsReason(_) => {
                "give the items with --item, or say why none is needed with --none --reason \"<why>\"".into()
            }
            Self::UnknownPhase(_) => "`ris report` lists the phases".into(),
            Self::PhaseNotClosed(phase) => {
                format!("record {phase}'s push once it is closed and pushed")
            }
            Self::PushRecorded(phase) => format!("nothing to do; `ris metrics {phase}` shows it"),
        }
    }
}

fn join(ids: &[ItemId]) -> String {
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a fact's check cites and what is not there, as a refusal says it.
fn missing_said(missing: &Missing) -> String {
    match missing {
        Missing::NoFile { path } => {
            format!("{path}, which is no file on the branch merges land on")
        }
        Missing::PastEnd { path, line, lines } => {
            format!("line {line} of {path}, which has {lines} lines")
        }
        Missing::NoEvent { event, last } => {
            format!("event {event}, and the log's events run from 1 to {last}")
        }
        Missing::NoId { id } => format!("{id}, which the log does not hold"),
        Missing::NoEvidence { start } => format!("E-{start}, which no stored evidence begins with"),
        Missing::ManyEvidence { start, matches } => {
            format!("E-{start}, which {matches} pieces of evidence begin with")
        }
        Missing::ChangedEvidence { start } => {
            format!("E-{start}, whose content no longer has its id")
        }
    }
}

impl Refusal {
    /// What the refusal says, in one line, without the opening every
    /// refusal is printed with ([`refused`]).
    fn body(&self) -> String {
        match self {
            Self::Confidential { field, category } => {
                format!("`{field}` contains {}", category.description())
            }
            Self::NoOpenPhase => String::from("no phase is open"),
            Self::SpotPickChanged => String::from("the phase or its spot check changed"),
            Self::LeapIsForThePerson => String::from("only the person leaps"),
            Self::LeapPhaseChanged(phase) => {
                format!("the leap was drawn in {phase}, which is no longer the open phase")
            }
            Self::NotALeap(draw) => format!("no leap of the open phase was drawn at event {draw}"),
            Self::PhaseAlreadyOpen => String::from("a phase is already open"),
            Self::UnknownItem(id) => format!("no item {id}"),
            Self::UnknownDecision(id) => format!("no decision {id}"),
            Self::IllegalItemTransition {
                item,
                state,
                command,
            } => format!("{item} is {state}, which does not accept {command:?}"),
            Self::IllegalDecisionTransition {
                decision,
                state,
                command,
            } => format!("{decision} is {state}, which does not accept {command:?}"),
            Self::DependenciesOpen { item, waiting_on } => {
                format!("{item} waits on {}", join(waiting_on))
            }
            Self::NotTheClaimant { item, holder } => {
                format!("{item} is held by {holder}")
            }
            Self::NoEvidence(item) => format!("{item} has no evidence attached"),
            Self::NoSuchOption {
                decision,
                chosen,
                options,
            } => format!("{decision} has {options} options; {chosen} is not one of them"),
            Self::MalformedDecision => {
                String::from("a decision needs options and a recommendation among them")
            }
            Self::SubstantiveIsForThePerson(id) => {
                format!("{id} is substantive and is the person's to take")
            }
            Self::MessageToSelf => String::from("a message cannot be addressed to its sender"),
            Self::AuditOwnWork(item) => {
                format!("{item} is your own work; an auditor reviews others'")
            }
            Self::AlreadyAudited { item, by } => {
                format!("{by} has already reviewed {item}")
            }
            Self::NotTheRaiser(d) => {
                format!("only {d}'s raiser or the person explains it")
            }
            Self::ThinExplanation(d) => format!(
                "{d}'s explanation leaves an option without a pro or a con, or has no summary or reason"
            ),
            Self::NoFactsListed(d) => format!(
                "{d}'s case lists no fact it rests on, and gives no reason for resting on none"
            ),
            Self::FactNotFound {
                decision,
                fact,
                missing,
            } => format!(
                "fact {fact} of {decision}'s case cites {}",
                missing_said(missing)
            ),
            Self::NotAsADecisionIsWritten { faults } => format!(
                "the decision is not written as one put to the person is: {}",
                faults
                    .iter()
                    .map(|fault| format!("{}: {}", fault.field, fault.point.said()))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Self::SendBackIsForThePerson(d) => {
                format!("only the person sends {d} back")
            }
            Self::SendBackNeedsReason(d) => {
                format!("{d} is sent back with no line saying what is unclear")
            }
            Self::RewriteIsForTheRaiser(d) => {
                format!("only {d}'s raiser writes it again")
            }
            Self::ReadIsOfASeatsDecision(d) => {
                format!("{d} is the person's own, and is not read")
            }
            Self::ReadOwnDecision(d) => {
                format!("{d} is your own; an auditor reads others' decisions")
            }
            Self::NoCaseToRead(d) => format!("{d} has no case to read yet"),
            Self::FailedReadingNamesNoPoint(d) => {
                format!("the reading fails {d} and gives no point it fails")
            }
            Self::SeatPaused(seat) => format!("{seat} is paused by the person"),
            Self::MergeWaitsForUp { seat, item } => format!(
                "{seat} is paused by the person at its commit: the commit of {item} is \
                 kept, and its merge waits for `ris up {seat}`"
            ),
            Self::SeatControlIsForThePerson => {
                String::from("only the person pauses and resumes seats")
            }
            Self::UnknownAction(a) => format!("no action {a}"),
            Self::IllegalActionTransition {
                action,
                state,
                command,
            } => format!("{action} is {state}, which does not accept {command:?}"),
            Self::ActionIsForThePerson(a) => format!("only the person does {a}"),
            Self::RaiseActionIsForThePerson => {
                String::from("only the person raises a person action")
            }
            Self::ActionNeedsResult(a) => {
                format!("{a} needs evidence or a note to be done")
            }
            Self::MalformedAction => {
                String::from("an action needs what to do and how to tell it is done")
            }
            Self::SettledItem(i) => format!("{i} is settled"),
            Self::AlreadyRunning { seat, since } => {
                format!("{seat} is already running (since event {since})")
            }
            Self::NotRunning(seat) => format!("{seat} is not running"),
            Self::SupersedeIsForThePerson(item) => {
                format!("only the person supersedes {item}")
            }
            Self::NotAReplacement { item, by } => {
                format!("{by} cannot replace {item}")
            }
            Self::NotInOpenPhase {
                item,
                phase: Some(phase),
            } => {
                format!("{item} is in {phase}, not the open phase")
            }
            Self::NotInOpenPhase { item, phase: None } => {
                format!("{item} has no phase, so is not in the open one")
            }
            Self::BringInIsForThePerson(item) => {
                format!("only the person brings {item} into the phase")
            }
            Self::AlreadyInOpenPhase(item) => {
                format!("{item} is already in the open phase")
            }
            Self::PhaseIsClosed(phase) => {
                format!("{phase} is closed and takes no more items")
            }
            Self::AlreadyTagged {
                item,
                phase: Some(phase),
            } => format!("{item} is already tagged for {phase}"),
            Self::AlreadyTagged { item, phase: None } => {
                format!("{item} already has no phase")
            }
            Self::ScopeIsForThePerson(item) => {
                format!("only the person moves {item} into or out of the open phase")
            }
            Self::ReviewIsForThePerson => String::from("only the person reviews the phase"),
            Self::RetireIsForThePerson => String::from("only the person retires items"),
            Self::RetireNeedsReason => String::from("a retirement needs a reason"),
            Self::NothingToRetire => String::from("no item given to retire"),
            Self::RetireWaitedOn { item, waiting } => {
                format!("{} waits on {item}", join(waiting))
            }
            Self::RetireWhileMerging(item) => {
                format!("the merge of {item} is under way, so it is not retired now")
            }
            Self::RetireRequestIsForASeat(item) => {
                format!("a request to retire {item} is a seat's, for the person to answer")
            }
            Self::RetireAlreadyRequested(item) => {
                format!("{item} already has an open request to retire it")
            }
            Self::NoRetireRequest(item) => format!("no request to retire {item} is open"),
            Self::RetireRefuseIsForThePerson(item) => {
                format!("only the person answers a request to retire {item}")
            }
            Self::DependsOnRetired(item) => {
                format!("{item} is retired and will never merge")
            }
            Self::AlreadyDependsOn(item) => {
                format!("{item} already depends on every item given")
            }
            Self::WouldWaitOnItself { item, on } if item == on => {
                format!("{item} cannot depend on itself")
            }
            Self::WouldWaitOnItself { item, on } => {
                format!("{on} waits on {item}, so {item} would wait on itself")
            }
            Self::ReworksUnmerged(item) => {
                format!("{item} has not merged, so there is no merged work of it to correct")
            }
            Self::FindingNotReworked { message, item } => format!(
                "the goal cites {message}, a finding about {item}, which has merged, \
                 and does not say whether the item corrects {item}'s work"
            ),
            Self::FindingHasItem { message, item } => {
                format!("the goal cites {message}, a finding {item} is already for")
            }
            Self::NoFollowUp(d) => {
                format!("{d} is not a taken substantive decision, so has no follow-up")
            }
            Self::FollowUpHeld { decision, holder } => {
                format!("{holder} holds {decision}'s follow-up")
            }
            Self::FollowUpNotHeld(d) => format!("no one holds {d}'s follow-up"),
            Self::FaultAboutItemNotHeld { item, seat } => {
                format!("{item} is not an item {seat} holds, so a setup fault cannot be about it")
            }
            Self::AlreadyFollowedUp(d) => {
                format!("{d} is already followed up")
            }
            Self::FollowUpNeedsReason(d) => {
                format!("{d}'s follow-up cites no item and gives no reason")
            }
            Self::UnknownPhase(phase) => format!("no phase {phase}"),
            Self::PhaseNotClosed(phase) => {
                format!("{phase} is not closed, so it has no push")
            }
            Self::PushRecorded(phase) => format!("{phase}'s push is already recorded"),
        }
    }
}

impl std::error::Error for Refusal {}

#[cfg(test)]
#[path = "tests/refusal.rs"]
mod tests;
