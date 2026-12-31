//! The words of a refusal and the step it gives next: what `ris` prints
//! when a command is refused. Which command is refused with which
//! refusal is tested where the command is applied (`command.rs`).

use super::*;

/// Every refusal is printed with the one opening, `refused: `, ahead of
/// what it says; the hook's opening begins with the same word.
#[test]
fn every_refusal_opens_with_the_one_opening() {
    assert_eq!(refused("no item I-1"), "refused: no item I-1");
    let refusals = [
        Refusal::NoOpenPhase,
        Refusal::UnknownItem(ItemId(1)),
        Refusal::SeatPaused(AgentName("heron".to_owned())),
        Refusal::MergeWaitsForUp {
            seat: AgentName("heron".to_owned()),
            item: ItemId(1),
        },
        Refusal::PushRecorded(PhaseId(1)),
    ];
    for r in refusals {
        let said = r.to_string();
        assert!(said.starts_with(&refused("")), "{said}");
        assert!(said.starts_with(REFUSED), "{said}");
    }
}

/// A claim of an item with no phase says where the item is, and its
/// next step gives the command by which the person brings it in.
#[test]
fn a_claim_outside_the_open_phase_names_the_command_that_brings_the_item_in() {
    let refusal = Refusal::NotInOpenPhase {
        item: ItemId(1),
        phase: None,
    };
    assert_eq!(
        refusal.to_string(),
        "refused: I-1 has no phase, so is not in the open one"
    );
    let next = refusal.next_step();
    assert!(next.contains("`ris item bring-in I-1`"), "{next}");
}

/// The refusals of a phase's tag say where the item is, or why the tag
/// cannot be given: an item already tagged so, a phase that is closed,
/// and a seat moving an item into or out of the open phase.
#[test]
fn a_tag_refused_says_where_the_item_is_or_who_gives_it() {
    let said = |r: Refusal| r.to_string();
    assert_eq!(
        said(Refusal::NotInOpenPhase {
            item: ItemId(3),
            phase: Some(PhaseId(2)),
        }),
        "refused: I-3 is in P-2, not the open phase"
    );
    assert_eq!(
        said(Refusal::AlreadyTagged {
            item: ItemId(1),
            phase: None,
        }),
        "refused: I-1 already has no phase"
    );
    assert_eq!(
        said(Refusal::AlreadyTagged {
            item: ItemId(1),
            phase: Some(PhaseId(2)),
        }),
        "refused: I-1 is already tagged for P-2"
    );
    assert_eq!(
        said(Refusal::PhaseIsClosed(PhaseId(1))),
        "refused: P-1 is closed and takes no more items"
    );
    let scope = Refusal::ScopeIsForThePerson(ItemId(1));
    assert_eq!(
        scope.to_string(),
        "refused: only the person moves I-1 into or out of the open phase"
    );
    assert!(
        scope
            .next_step()
            .contains("`ris item phase I-1 <P-n|none>`"),
        "{}",
        scope.next_step()
    );
}

/// A seat that supersedes an item is told that the person does.
#[test]
fn a_seat_that_supersedes_is_told_that_only_the_person_does() {
    assert_eq!(
        Refusal::SupersedeIsForThePerson(ItemId(1)).to_string(),
        "refused: only the person supersedes I-1"
    );
}

/// A seat that leaps is told the person does; an answer to a leap that
/// is not one of the open phase is told so, and how a leap is drawn.
#[test]
fn a_leap_refused_says_whose_it_is_or_which_leap_it_needs() {
    assert_eq!(
        Refusal::LeapIsForThePerson.to_string(),
        "refused: only the person leaps"
    );
    assert_eq!(
        Refusal::LeapPhaseChanged(PhaseId(2)).to_string(),
        "refused: the leap was drawn in P-2, which is no longer the open phase"
    );
    assert_eq!(
        Refusal::NotALeap(7).to_string(),
        "refused: no leap of the open phase was drawn at event 7"
    );
    for r in [Refusal::LeapPhaseChanged(PhaseId(2)), Refusal::NotALeap(7)] {
        let next = r.next_step();
        assert!(next.contains("`ris leap`"), "{next}");
    }
}

/// A supersede that would close a cycle cites the two items.
#[test]
fn a_replacement_that_cannot_replace_is_named_with_the_item() {
    assert_eq!(
        Refusal::NotAReplacement {
            item: ItemId(1),
            by: ItemId(3)
        }
        .to_string(),
        "refused: I-3 cannot replace I-1"
    );
}

/// A paused seat's claim says who paused it, and its next step gives
/// the command by which the person resumes it.
#[test]
fn a_paused_seat_is_told_who_paused_it_and_how_it_is_resumed() {
    let refusal = Refusal::SeatPaused(AgentName("heron".to_owned()));
    assert_eq!(
        refusal.to_string(),
        "refused: heron is paused by the person"
    );
    let next = refusal.next_step();
    assert!(next.contains("`ris seat resume heron`"), "{next}");
}

/// A seat that retires items is told that only the person does, and a
/// retirement with no reason is told to give one.
#[test]
fn a_retirement_by_a_seat_or_with_no_reason_is_told_what_it_lacks() {
    assert_eq!(
        Refusal::RetireIsForThePerson.to_string(),
        "refused: only the person retires items"
    );
    let refusal = Refusal::RetireNeedsReason;
    assert_eq!(refusal.to_string(), "refused: a retirement needs a reason");
    assert!(refusal.next_step().contains("--reason"));
}

/// A seat that refuses a request to retire is told that the answer is
/// the person's, with both commands that answer as they are accepted:
/// each takes a reason.
#[test]
fn a_seat_that_refuses_a_retire_request_reads_both_answers_with_their_reason() {
    let refusal = Refusal::RetireRefuseIsForThePerson(ItemId(7));
    assert_eq!(
        refusal.to_string(),
        "refused: only the person answers a request to retire I-7"
    );
    assert_eq!(
        refusal.next_step(),
        "leave it to the person, who retires I-7 (`ris item retire I-7 --reason \"<why>\"`) or \
         refuses the request (`ris item retire-request I-7 --refuse --reason \"<why>\"`)"
    );
}

/// An item that others left in the work wait on lists them, and its next
/// step is to retire them with it.
#[test]
fn an_item_waited_on_names_what_waits_on_it() {
    let refusal = Refusal::RetireWaitedOn {
        item: ItemId(1),
        waiting: vec![ItemId(2)],
    };
    assert_eq!(refusal.to_string(), "refused: I-2 waits on I-1");
    let next = refusal.next_step();
    assert!(
        next.contains("retire I-2 in the same command as I-1"),
        "{next}"
    );
}

/// A retire of an item whose merge is under way says so, and its next
/// step is to wait for the merge to end and to run the command again.
#[test]
fn a_retire_while_the_merge_runs_says_to_run_it_again_once_the_merge_ends() {
    let refusal = Refusal::RetireWhileMerging(ItemId(4));
    assert_eq!(
        refusal.to_string(),
        "refused: the merge of I-4 is under way, so it is not retired now"
    );
    assert_eq!(
        refusal.next_step(),
        "wait for the merge to end, which `ris status` shows, and run the command again if I-4 \
         has not merged"
    );
}

/// A retire refused for the item's state says what follows from that
/// state: an item already retired and one superseded point at the item,
/// and a merged one at the rework that fixes it forward. That every
/// refusal of a retire has a next step is held in `command.rs`, on the
/// refusals the core gives.
#[test]
fn a_retire_refused_for_the_items_state_says_what_follows_from_it() {
    let by_state = |state| Refusal::IllegalItemTransition {
        item: ItemId(3),
        state,
        command: CommandKind::Retire,
    };
    assert!(by_state("retired").next_step().contains("`ris show I-3`"));
    assert!(
        by_state("superseded")
            .next_step()
            .contains("`ris show I-3`")
    );
    assert!(
        by_state("merged")
            .next_step()
            .contains("`ris item add --reworks I-3")
    );
}

/// A new item that would depend on a retired one is told that it is
/// retired.
#[test]
fn a_dependency_on_a_retired_item_says_it_is_retired() {
    let refusal = Refusal::DependsOnRetired(ItemId(1));
    assert_eq!(
        refusal.to_string(),
        "refused: I-1 is retired and will never merge"
    );
    assert!(refusal.next_step().contains("`ris show I-1`"));
}

/// A dependency that would make an item wait on itself says through
/// which item, or that the item is the one given; one the item has
/// already says there is nothing to do; and a done item says why it
/// takes none.
#[test]
fn a_refused_dependency_says_why_and_what_to_do() {
    let through = Refusal::WouldWaitOnItself {
        item: ItemId(1),
        on: ItemId(3),
    };
    assert_eq!(
        through.to_string(),
        "refused: I-3 waits on I-1, so I-1 would wait on itself"
    );
    assert_eq!(
        through.next_step(),
        "leave I-3 out; `ris show I-3` lists what it depends on"
    );
    let itself = Refusal::WouldWaitOnItself {
        item: ItemId(1),
        on: ItemId(1),
    };
    assert_eq!(itself.to_string(), "refused: I-1 cannot depend on itself");
    let already = Refusal::AlreadyDependsOn(ItemId(1));
    assert_eq!(
        already.to_string(),
        "refused: I-1 already depends on every item given"
    );
    assert_eq!(already.next_step(), "nothing to do; `ris show I-1`");
    let done = Refusal::IllegalItemTransition {
        item: ItemId(1),
        state: "done",
        command: CommandKind::Depend,
    };
    assert_eq!(
        done.next_step(),
        "nothing to record: a dependency holds back a claim, and it is finished"
    );
}

/// An item that would rework work not merged is told so, and sent to
/// the author with a finding.
#[test]
fn reworking_unmerged_work_names_the_finding_to_send_instead() {
    let refusal = Refusal::ReworksUnmerged(ItemId(1));
    assert!(
        refusal
            .to_string()
            .starts_with("refused: I-1 has not merged"),
        "{refusal}"
    );
    let next = refusal.next_step();
    assert!(next.contains("--kind finding --about I-1"), "{next}");
}

/// A second item for a finding gives the item already for it, and the
/// next step says to read that one and how to add a further item.
#[test]
fn a_second_item_for_a_finding_cites_the_item_already_for_it() {
    let refusal = Refusal::FindingHasItem {
        message: MessageId(4),
        item: ItemId(2),
    };
    assert_eq!(
        refusal.to_string(),
        "refused: the goal cites M-4, a finding I-2 is already for"
    );
    let next = refusal.next_step();
    assert!(next.starts_with("read I-2 (`ris show I-2`)"), "{next}");
    assert!(next.contains("`--further`"), "{next}");
    assert!(next.contains("`--no-rework`"), "{next}");
}

/// A command an item's state does not accept gives the item and the
/// state it is in.
#[test]
fn a_command_an_item_s_state_refuses_names_the_state() {
    let refusal = Refusal::IllegalItemTransition {
        item: ItemId(3),
        state: "claimed",
        command: CommandKind::Retire,
    };
    assert!(
        refusal.to_string().starts_with("refused: I-3 is claimed"),
        "{refusal}"
    );
}

/// A seat that does or raises a person action is told that it is the
/// person's; raising one, it is told to raise an item or a decision.
#[test]
fn a_seat_that_does_or_raises_a_person_action_is_told_it_is_the_person_s() {
    assert_eq!(
        Refusal::ActionIsForThePerson(ActionId(1)).to_string(),
        "refused: only the person does A-1"
    );
    let refusal = Refusal::RaiseActionIsForThePerson;
    assert_eq!(
        refusal.to_string(),
        "refused: only the person raises a person action"
    );
    let next = refusal.next_step();
    assert!(
        next.contains("`ris item add`") && next.contains("`ris decision raise`"),
        "{next}"
    );
}

/// A seat that takes a substantive decision is told the person takes it
/// at review, with `ris decide`; no check-in is given, since none is
/// held while the phase runs.
#[test]
fn a_seat_that_takes_a_substantive_decision_is_told_the_person_takes_it_at_review() {
    let refusal = Refusal::SubstantiveIsForThePerson(DecisionId(1));
    let next = refusal.next_step();
    assert!(next.contains("at review, with `ris decide`"), "{next}");
    let said = format!("{refusal}\n{next}");
    assert!(!said.contains("check-in"), "{said}");
}

/// A seat that takes a follow-up another holds is told who holds it,
/// and its next step sends it to another in the queue.
#[test]
fn a_follow_up_another_seat_holds_names_its_holder() {
    let refusal = Refusal::FollowUpHeld {
        decision: DecisionId(2),
        holder: Actor::Agent(AgentName("heron".to_owned())),
    };
    assert_eq!(
        refusal.to_string(),
        "refused: agent heron holds D-2's follow-up"
    );
    let next = refusal.next_step();
    assert!(next.contains("`ris decision follow-ups`"), "{next}");
}

/// A fact whose check cites what is not there is said by its place in
/// the case's whole list, unchecked facts included, and not as the
/// `--fact` given that many times: the second fact of a case whose first
/// is unchecked is fact 2, though it is the case's only `--fact`.
#[test]
fn a_fact_not_found_is_said_by_its_place_in_the_list() {
    let refusal = Refusal::FactNotFound {
        decision: DecisionId(4),
        fact: 2,
        missing: crate::fact::Missing::NoFile {
            path: "src/gone.rs".to_owned(),
        },
    };
    assert_eq!(
        refusal.to_string(),
        "refused: fact 2 of D-4's case cites src/gone.rs, \
         which is no file on the branch merges land on"
    );
}

/// A decision that fails the standard is refused with each point it
/// fails, in the standard's own words beside the field that fails it,
/// and the next step cites the skill.
#[test]
fn a_decision_below_the_standard_is_told_each_point_and_the_skill() {
    let fault = |field: &str, point| Fault {
        field: field.to_owned(),
        point,
    };
    let refusal = Refusal::NotAsADecisionIsWritten {
        faults: vec![
            fault("question", standard::Point::OneSentence),
            fault("option.1", standard::Point::NoId),
        ],
    };
    assert_eq!(
        refusal.to_string(),
        format!(
            "refused: the decision is not written as one put to the person is: \
             question: {}; option.1: {}",
            standard::Point::OneSentence.said(),
            standard::Point::NoId.said()
        )
    );
    assert_eq!(
        refusal.next_step(),
        "write it as `ris skill osiris-decide` says, and give the command again"
    );
}
