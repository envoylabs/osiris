#[path = "command_inputs.rs"]
mod command_inputs;
#[path = "retire_request.rs"]
mod retire_request;
use super::*;
use crate::clock::AT;
use crate::fact::{Check, Checked, Missing, Stored};
use crate::ids::PhaseId;
use crate::primitives::PhaseState;
use crate::text::Policy;
use crate::transitions::PhaseStateKind;
use command_inputs::{salt_at, t};

fn agent(name: &str) -> AgentName {
    AgentName(name.into())
}

fn fault(field: &str, point: Point) -> Fault {
    Fault {
        field: field.to_owned(),
        point,
    }
}

fn evidence(n: u8) -> EvidenceId {
    EvidenceId(Hash([n; 32]))
}

/// A deterministic shell: applies, seals and folds, keeping the log.
struct Harness {
    state: State,
    log: Vec<Event>,
}

impl Harness {
    fn new() -> Self {
        Self {
            state: State::default(),
            log: Vec::new(),
        }
    }

    /// The harness once `effects` are sealed onto its log, as a value:
    /// each event is given the salt of its `seq`, and the state is the
    /// fold of the log. Every place in this file that seals does it
    /// here, so a log is the same however a test came by it.
    fn sealed(&self, effects: Vec<Effect>) -> Harness {
        let log = [self.log.clone(), seal(&self.state, effects, AT, salt_at)].concat();
        Harness {
            state: State::fold(&log).unwrap(),
            log,
        }
    }

    /// The harness once `c` is applied to it, as a value, or the
    /// refusal. This harness is left as it was, so a test asks the
    /// core's `apply` about the state after with no mutable binding.
    fn after(&self, c: &Command) -> Result<Harness, Refusal> {
        apply(&self.state, c).map(|effects| self.sealed(effects))
    }

    /// What the core answers `c` on this harness: nothing, or the
    /// refusal. This harness is left as it was.
    fn answer(&self, c: &Command) -> Result<(), Refusal> {
        self.after(c).map(|_| ())
    }

    /// The harness once `c` is applied to it, or this harness as it was
    /// where the core refuses `c`.
    fn tried(self, c: &Command) -> Harness {
        self.after(c).unwrap_or(self)
    }

    /// The harness once `c` is applied to it, as a value, for a command
    /// the test holds the core to apply: a refusal fails the test.
    fn must(&self, c: Command) -> Harness {
        self.after(&c)
            .unwrap_or_else(|r| panic!("{:?} refused: {r}", c.kind()))
    }
}

fn with_phase_and_item() -> Harness {
    Harness::new()
        .must(Command::PhaseOpen {
            goal: t("slice"),
            move_on: false,
            branch: None,
        })
        .must(Command::ItemAdd {
            tag: crate::command::Tag::Open,
            goal: t("an item"),
            checks: vec![CheckId("test".into())],
            depends_on: vec![],
            carries: vec![],
            reworks: Rework::Unstated,
            further: false,
            by: Actor::Person,
        })
}

/// Drive an item into each state kind, for the table test.
fn item_in(kind: ItemStateKind) -> Harness {
    let item = ItemId(1);
    // I-2 is there to replace I-1 for the Supersede rows.
    let ready = with_phase_and_item().must(Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("a replacement"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    let claimed = || {
        ready.must(Command::Claim {
            item,
            agent: agent("heron"),
        })
    };
    let done = || {
        claimed().must(Command::Done {
            item,
            by: agent("heron"),
            evidence: vec![evidence(1)],
        })
    };
    let h = match kind {
        ItemStateKind::Ready => ready,
        ItemStateKind::Superseded => ready.must(supersede(item, ItemId(2), Actor::Person)),
        ItemStateKind::Retired => ready.must(retire(&[1], Actor::Person)),
        ItemStateKind::Claimed => claimed(),
        ItemStateKind::Blocked => claimed().must(Command::DecisionRaise {
            by: Actor::Agent(agent("heron")),
            about: Some(item),
            class: DecisionClass::Substantive,
            question: t("which?"),
            options: vec![t("a"), t("b")],
            recommended: 0,
            rationale: t(""),
        }),
        ItemStateKind::Done => done(),
        ItemStateKind::Merged => done().must(Command::Merge {
            item,
            commit: CommitHash("abc".into()),
            lines: None,
        }),
    };
    assert_eq!(item_state_kind(&h.state.items[&item].state), kind);
    h
}

/// A well-formed command of each kind that acts on item I-1 as
/// agent heron, for the table test.
fn item_command(kind: CommandKind) -> Option<Command> {
    let item = ItemId(1);
    Some(match kind {
        CommandKind::Claim => Command::Claim {
            item,
            agent: agent("heron"),
        },
        CommandKind::RaiseMechanical => Command::DecisionRaise {
            by: Actor::Agent(agent("heron")),
            about: Some(item),
            class: DecisionClass::Mechanical,
            question: t("q"),
            options: vec![t("a"), t("b")],
            recommended: 1,
            rationale: t("because"),
        },
        CommandKind::RaiseSubstantive => Command::DecisionRaise {
            by: Actor::Agent(agent("heron")),
            about: Some(item),
            class: DecisionClass::Substantive,
            question: t("q"),
            options: vec![t("a"), t("b")],
            recommended: 0,
            rationale: t(""),
        },
        CommandKind::CheckStarted => Command::CheckStarted {
            item,
            check: CheckId("test".into()),
            stage: crate::primitives::CheckStage::Done,
        },
        CommandKind::CheckRan => Command::CheckRan {
            item,
            check: CheckId("test".into()),
            passed: true,
            evidence: evidence(2),
        },
        CommandKind::MergeChecked => Command::MergeChecked {
            item,
            commit: CommitHash("def".into()),
        },
        CommandKind::MergeRebasing => Command::MergeRebasing {
            item,
            commit: CommitHash("def".into()),
            onto: CommitHash("abc".into()),
        },
        CommandKind::MergeAsked => Command::MergeAsked {
            item,
            seat: agent("heron"),
        },
        CommandKind::Done => Command::Done {
            item,
            by: agent("heron"),
            evidence: vec![evidence(3)],
        },
        CommandKind::Merge => Command::Merge {
            item,
            commit: CommitHash("def".into()),
            lines: None,
        },
        CommandKind::HandOver => Command::HandOver {
            item,
            by: agent("heron"),
            commit: CommitHash("abc".into()),
        },
        CommandKind::Release => Command::Release {
            item,
            by: Actor::Agent(agent("heron")),
        },
        CommandKind::Audit => Command::Audit {
            item,
            by: agent("wren"),
        },
        CommandKind::PassOn => Command::PassOn {
            item,
            seat: agent("heron"),
            actor: Actor::Person,
            resets_at: None,
            files: None,
            words: None,
        },
        CommandKind::CheckpointTake => Command::CheckpointTake {
            item,
            seat: agent("heron"),
            commit: CommitHash("abc".into()),
        },
        CommandKind::Supersede => supersede(item, ItemId(2), Actor::Person),
        CommandKind::Retire => retire(&[1], Actor::Person),
        CommandKind::RetireRequest => asks_retire(1, "heron"),
        // Run by the table test after a new phase opens, so I-1 is
        // in the backlog.
        CommandKind::BringIn => Command::BringIn {
            item,
            actor: Actor::Person,
        },
        // I-1 is in the open phase, so this takes its tag away.
        CommandKind::Tag => Command::Tag {
            item,
            phase: None,
            actor: Actor::Person,
        },
        CommandKind::Depend => depend(1, &[2]),
        CommandKind::RaiseAction => Command::RaiseAction {
            by: Actor::Person,
            what: t("add the builder seat"),
            done_when: t("ris status lists it"),
            blocks: vec![item],
            informs: vec![],
        },
        // Decide acts on a decision, and reaches the item through
        // the blocker; covered by the decision table and a test
        // below. A refusal of a retire request needs an open request,
        // which none of the states built here has; the tests of the
        // request cover it.
        CommandKind::Decide
        | CommandKind::RetireRefuse
        | CommandKind::Explain
        | CommandKind::SendBack
        | CommandKind::Rewrite
        | CommandKind::ReadDecision
        | CommandKind::RaiseRefused
        | CommandKind::CitedChangeShow
        | CommandKind::PhaseOpen
        | CommandKind::PhaseClose
        | CommandKind::PhaseReview
        | CommandKind::ItemAdd
        | CommandKind::Pause
        | CommandKind::Resume
        | CommandKind::Up
        | CommandKind::ActionDone
        | CommandKind::SetActionCheck
        | CommandKind::RunStart
        | CommandKind::RunStop
        | CommandKind::SetupFault
        | CommandKind::Checkpoint
        | CommandKind::ConfigChange
        | CommandKind::MergeRefused
        | CommandKind::SupervisorStarted
        | CommandKind::SupervisorEnded
        | CommandKind::MergeLeft
        | CommandKind::WorkBegin
        | CommandKind::PhasePushed
        | CommandKind::PhaseCheckRan
        | CommandKind::JudgeRisk
        | CommandKind::SpotPick
        | CommandKind::SpotFinding
        | CommandKind::LeapDraw
        | CommandKind::LeapAnswer
        | CommandKind::LeapNothingWrong
        | CommandKind::RecordReview
        | CommandKind::SkipReviews
        | CommandKind::AskReviews
        | CommandKind::FollowUpTake
        | CommandKind::FollowUpReturn
        | CommandKind::FollowUpRecord
        | CommandKind::MessageSend => return None,
    })
}

#[test]
fn apply_follows_the_item_table() {
    for &state_kind in ItemStateKind::ALL {
        for &command_kind in CommandKind::ALL {
            let Some(command) = item_command(command_kind) else {
                continue;
            };
            let h = if command_kind == CommandKind::BringIn {
                item_in(state_kind)
                    .must(Command::PhaseClose)
                    .must(Command::PhaseOpen {
                        goal: t("next"),
                        move_on: false,
                        branch: None,
                    })
            } else {
                item_in(state_kind)
            };
            let expected = transitions::lookup(transitions::ITEM, state_kind, command_kind);
            let result = h.after(&command);
            let kind_after = |h: Harness| item_state_kind(&h.state.items[&ItemId(1)].state);
            match expected {
                None => {
                    let result = result.map(|_| ());
                    assert!(
                        matches!(result, Err(Refusal::IllegalItemTransition { .. })),
                        "{state_kind:?} + {command_kind:?}: expected a refusal, got {result:?}"
                    )
                }
                Some(Move::Stay) => assert_eq!(kind_after(result.unwrap()), state_kind),
                Some(Move::To(next)) => assert_eq!(kind_after(result.unwrap()), next),
            }
        }
    }
}

/// I-1 added in P-1, then P-1 closed and P-2 opened: I-1 lost its tag
/// at the close and is in the backlog, and I-2 is P-2's own.
fn backlog_item() -> Harness {
    with_phase_and_item()
        .must(Command::PhaseClose)
        .must(Command::PhaseOpen {
            goal: t("next"),
            move_on: false,
            branch: None,
        })
        .must(Command::ItemAdd {
            tag: crate::command::Tag::Open,
            goal: t("the phase's own"),
            checks: vec![],
            depends_on: vec![],
            carries: vec![],
            reworks: Rework::Unstated,
            further: false,
            by: Actor::Person,
        })
}

#[test]
fn an_agent_claims_only_the_open_phases_items() {
    let h = backlog_item();
    let claim = |item| Command::Claim {
        item,
        agent: agent("heron"),
    };
    assert_eq!(
        h.answer(&claim(ItemId(1))),
        Err(Refusal::NotInOpenPhase {
            item: ItemId(1),
            phase: None,
        })
    );
    h.must(claim(ItemId(2)));
    // With no phase open, nothing is claimed.
    let h = backlog_item();
    let h = h.must(Command::PhaseClose);
    assert_eq!(h.answer(&claim(ItemId(2))), Err(Refusal::NoOpenPhase));
}

#[test]
fn the_person_brings_a_backlog_item_into_the_open_phase() {
    let h = backlog_item();
    let bring = |actor| Command::BringIn {
        item: ItemId(1),
        actor,
    };
    assert_eq!(
        h.answer(&bring(Actor::Agent(agent("heron")))),
        Err(Refusal::BringInIsForThePerson(ItemId(1)))
    );
    let h = h.must(bring(Actor::Person));
    assert!(matches!(
        h.log.last().unwrap().structure,
        Structure::ItemScoped {
            item: ItemId(1),
            phase: Some(PhaseId(2)),
            by: Some(Actor::Person),
        }
    ));
    let i = &h.state.items[&ItemId(1)];
    assert_eq!((i.phase, i.added_in), (Some(PhaseId(2)), Some(PhaseId(1))));
    assert_eq!(i.state, ItemState::Ready);
    // Once in, it is not brought in twice, and is claimed like the
    // phase's own.
    assert_eq!(
        h.answer(&bring(Actor::Person)),
        Err(Refusal::AlreadyInOpenPhase(ItemId(1)))
    );
    let h = h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("heron"),
    });
    // Started work is not moved.
    let h = h.must(Command::PhaseClose);
    let h = h.must(Command::PhaseOpen {
        goal: t("third"),
        move_on: false,
        branch: None,
    });
    assert!(matches!(
        h.answer(&bring(Actor::Person)),
        Err(Refusal::IllegalItemTransition {
            state: "claimed",
            ..
        })
    ));
    // With no phase open there is nothing to bring it into.
    let h = backlog_item();
    let h = h.must(Command::PhaseClose);
    assert_eq!(h.answer(&bring(Actor::Person)), Err(Refusal::NoOpenPhase));
}

#[test]
fn a_brought_in_item_folds_the_same_from_the_log() {
    let h = backlog_item();
    let h = h.must(Command::BringIn {
        item: ItemId(1),
        actor: Actor::Person,
    });
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn decide_unblocks_the_item_and_follows_the_decision_table() {
    let h = item_in(ItemStateKind::Blocked);
    let decide = |by: Actor| Command::Decide {
        decision: DecisionId(1),
        by,
        chosen: Choice::Option(1),
        rationale: t("b is cheaper to reverse"),
    };
    // Substantive: the person's to take.
    assert_eq!(
        h.answer(&decide(Actor::Agent(agent("heron")))),
        Err(Refusal::SubstantiveIsForThePerson(DecisionId(1)))
    );
    let h = h.must(decide(Actor::Person));
    assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
    assert!(matches!(
        h.state.decisions[&DecisionId(1)].state,
        DecisionState::Taken { chosen: 1, .. }
    ));
    // Taken is terminal.
    assert!(matches!(
        h.answer(&decide(Actor::Person)),
        Err(Refusal::IllegalDecisionTransition { state: "taken", .. })
    ));
    assert_eq!(
        transitions::lookup(
            transitions::DECISION,
            DecisionStateKind::Taken,
            CommandKind::Decide
        ),
        None
    );
}

#[test]
fn an_open_decision_is_explained_by_its_raiser_or_the_person() {
    // D-1 is heron's substantive decision on I-1, with two options.
    let h = item_in(ItemStateKind::Blocked);
    let explain =
        |by: Actor, pros: Vec<(usize, Text)>, cons: Vec<(usize, Text)>| Command::Explain {
            decision: DecisionId(1),
            by,
            summary: t("which way, and what happens today"),
            pros,
            cons,
            why: t("a is cheaper to reverse"),
            facts: no_facts(),
        };
    let full = || (vec![(0, t("simple")), (0, t("fast"))], vec![(1, t("slow"))]);
    let (p, c) = full();
    assert_eq!(
        h.answer(&explain(Actor::Agent(agent("wren")), p, c)),
        Err(Refusal::NotTheRaiser(DecisionId(1)))
    );
    assert_eq!(
        h.answer(&explain(
            Actor::Agent(agent("heron")),
            vec![(0, t("simple"))],
            vec![]
        )),
        Err(Refusal::NotAsADecisionIsWritten {
            faults: vec![fault("option.1", Point::EveryOption)]
        }),
        "option 1 has neither a pro nor a con"
    );
    assert_eq!(
        h.answer(&explain(Actor::Person, vec![(0, t("simple"))], vec![])),
        Err(Refusal::ThinExplanation(DecisionId(1))),
        "the person's own case is thin, and not held to the standard"
    );
    assert!(matches!(
        h.answer(&explain(
            Actor::Agent(agent("heron")),
            vec![(2, t("x"))],
            vec![(0, t("y")), (1, t("z"))]
        )),
        Err(Refusal::NoSuchOption { chosen: 2, .. })
    ));
    let (p, c) = full();
    let h = h.must(explain(Actor::Agent(agent("heron")), p, c));
    let e = h.state.decisions[&DecisionId(1)].explained.clone().unwrap();
    assert_eq!((e.pros, e.cons), (vec![2, 0], vec![0, 1]));
    let (p, c) = full();
    let h = h.must(explain(Actor::Person, p, c));
    // Explaining changes nothing about the decision or its item.
    assert_eq!(h.state.decisions[&DecisionId(1)].state, DecisionState::Open);
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked { .. }
    ));
    // Once taken, it is history: no more explaining.
    let h = h.must(Command::Decide {
        decision: DecisionId(1),
        by: Actor::Person,
        chosen: Choice::Option(0),
        rationale: t("ok"),
    });
    let (p, c) = full();
    assert!(matches!(
        h.answer(&explain(Actor::Person, p, c)),
        Err(Refusal::IllegalDecisionTransition { state: "taken", .. })
    ));
}

/// A case that says why it rests on no fact.
fn no_facts() -> Facts {
    Facts::NoneBecause(t("it rests on nothing but the question"))
}

/// A fact checked as `check`.
fn fact_checked(check: Check) -> Fact {
    Fact {
        fact: t("the item asks for it"),
        how: t("as cited"),
        check,
    }
}

/// heron's case for D-1 resting on `facts`.
fn case_with(facts: Facts) -> Command {
    let Command::Explain {
        decision,
        by,
        summary,
        pros,
        cons,
        why,
        ..
    } = case_of_d1()
    else {
        unreachable!("case_of_d1 gives an Explain")
    };
    Command::Explain {
        decision,
        by,
        summary,
        pros,
        cons,
        why,
        facts,
    }
}

#[test]
fn a_case_a_seat_writes_lists_its_facts_or_says_why_none() {
    // D-1 is heron's substantive decision on I-1, with two options.
    let h = item_in(ItemStateKind::Blocked);
    assert_eq!(
        h.answer(&case_with(Facts::Listed(vec![]))),
        Err(Refusal::NoFactsListed(DecisionId(1)))
    );
    assert_eq!(
        h.answer(&case_with(Facts::NoneBecause(t("  ")))),
        Err(Refusal::NoFactsListed(DecisionId(1))),
        "resting on none needs a reason"
    );
    let Command::Explain {
        decision,
        summary,
        pros,
        cons,
        why,
        ..
    } = case_with(Facts::Listed(vec![]))
    else {
        unreachable!("case_with gives an Explain")
    };
    let persons = Command::Explain {
        decision,
        by: Actor::Person,
        summary,
        pros,
        cons,
        why,
        facts: Facts::Listed(vec![]),
    };
    assert!(
        h.after(&persons).is_ok(),
        "the person's own case is not held to it"
    );
    let none = h.must(case_with(no_facts()));
    let e = none.state.decisions[&DecisionId(1)]
        .explained
        .clone()
        .unwrap();
    assert_eq!((e.facts, e.no_facts), (vec![], true));
    let unchecked = Fact {
        fact: t("the old flag is still read"),
        how: t("its reader is in a crate that will not build here"),
        check: Check::Unchecked,
    };
    let listed = h.must(case_with(Facts::Listed(vec![
        fact_checked(Check::Item(ItemId(1))),
        unchecked,
    ])));
    let e = listed.state.decisions[&DecisionId(1)]
        .explained
        .clone()
        .unwrap();
    assert_eq!(
        (e.facts, e.no_facts),
        (vec![Checked::Checked, Checked::Unchecked], false)
    );
    let event = listed.log.last().unwrap();
    let text = event.text.as_ref().unwrap();
    assert_eq!(
        (
            text.get(&key::fact(1)).map(Text::as_str),
            text.get(&key::fact_how(1)).map(Text::as_str),
        ),
        (
            Some("the old flag is still read"),
            Some("its reader is in a crate that will not build here")
        )
    );
}

#[test]
fn a_fact_whose_check_cites_what_is_not_there_is_refused() {
    // D-1 is heron's on I-1; the log holds no I-9, D-9 or M-9.
    let h = item_in(ItemStateKind::Blocked);
    let refused = |check: Check| {
        h.answer(&case_with(Facts::Listed(vec![
            fact_checked(Check::Ran),
            fact_checked(check),
        ])))
    };
    let not_found = |missing: Missing| {
        Err(Refusal::FactNotFound {
            decision: DecisionId(1),
            fact: 2,
            missing,
        })
    };
    assert_eq!(
        refused(Check::Item(ItemId(9))),
        not_found(Missing::NoId { id: "I-9".into() })
    );
    assert_eq!(
        refused(Check::Decision(DecisionId(9))),
        not_found(Missing::NoId { id: "D-9".into() })
    );
    assert_eq!(
        refused(Check::Message(MessageId(9))),
        not_found(Missing::NoId { id: "M-9".into() })
    );
    let last = h.state.len;
    assert_eq!(
        refused(Check::Event(last + 1)),
        not_found(Missing::NoEvent {
            event: last + 1,
            last
        })
    );
    assert_eq!(
        refused(Check::Place {
            path: "src/a.rs".into(),
            line: 9,
            lines: Some(3),
        }),
        not_found(Missing::PastEnd {
            path: "src/a.rs".into(),
            line: 9,
            lines: 3
        })
    );
    assert_eq!(
        refused(Check::Place {
            path: "src/b.rs".into(),
            line: 1,
            lines: None,
        }),
        not_found(Missing::NoFile {
            path: "src/b.rs".into()
        })
    );
    assert_eq!(
        refused(Check::Evidence {
            start: "abcdef01".into(),
            stored: Stored::None,
        }),
        not_found(Missing::NoEvidence {
            start: "abcdef01".into()
        })
    );
    assert_eq!(
        refused(Check::Evidence {
            start: "abcdef01".into(),
            stored: Stored::Changed,
        }),
        not_found(Missing::ChangedEvidence {
            start: "abcdef01".into()
        })
    );
    for found in [
        Check::Item(ItemId(1)),
        Check::Decision(DecisionId(1)),
        Check::Event(last),
        Check::Place {
            path: "src/a.rs".into(),
            line: 3,
            lines: Some(3),
        },
        Check::Evidence {
            start: "abcdef01".into(),
            stored: Stored::One,
        },
    ] {
        assert!(refused(found.clone()).is_ok(), "{found:?}");
    }
}

/// A fact not found is numbered by its place in the list as given, an
/// unchecked fact before it counted, whatever order a caller lists them.
#[test]
fn a_fact_not_found_is_numbered_by_its_place_in_the_list() {
    let h = item_in(ItemStateKind::Blocked);
    let unchecked = Fact {
        fact: t("the old flag is still read"),
        how: t("its reader is in a crate that will not build here"),
        check: Check::Unchecked,
    };
    assert_eq!(
        h.answer(&case_with(Facts::Listed(vec![
            unchecked,
            fact_checked(Check::Item(ItemId(9))),
        ]))),
        Err(Refusal::FactNotFound {
            decision: DecisionId(1),
            fact: 2,
            missing: Missing::NoId { id: "I-9".into() },
        })
    );
}

fn send_back(by: Actor, why: &str) -> Command {
    Command::SendBack {
        decision: DecisionId(1),
        by,
        why: t(why),
    }
}

/// The parts of D-1's new wording a test varies.
struct Wording {
    options: Vec<Text>,
    recommended: usize,
    pros: Vec<(usize, Text)>,
    cons: Vec<(usize, Text)>,
}

/// Three options, the last recommended, and a point on each.
fn good_wording() -> Wording {
    Wording {
        options: vec![t("a file"), t("sqlite"), t("both")],
        recommended: 2,
        pros: vec![(0, t("simple")), (2, t("safe"))],
        cons: vec![(1, t("a dependency"))],
    }
}

/// D-1 written again by `by` in `wording`.
fn rewrite_as(by: Actor, wording: Wording) -> Command {
    Command::Rewrite {
        decision: DecisionId(1),
        by,
        question: t("Which store does ris keep its log in?"),
        options: wording.options,
        recommended: wording.recommended,
        summary: t("where the log lives, which today is a file"),
        pros: wording.pros,
        cons: wording.cons,
        why: t("both keeps a reader of either"),
        facts: no_facts(),
    }
}

/// D-1 written again in the good wording.
fn rewrite(by: Actor) -> Command {
    rewrite_as(by, good_wording())
}

#[test]
fn the_person_sends_a_decision_back_and_its_raiser_writes_it_again() {
    // D-1 is heron's substantive decision on I-1, "which?", options a
    // and b.
    let h = item_in(ItemStateKind::Blocked);
    let heron = Actor::Agent(agent("heron"));
    assert_eq!(
        h.answer(&send_back(heron.clone(), "unclear")),
        Err(Refusal::SendBackIsForThePerson(DecisionId(1)))
    );
    assert_eq!(
        h.answer(&send_back(Actor::Person, "  ")),
        Err(Refusal::SendBackNeedsReason(DecisionId(1)))
    );
    // Open decisions can only be sent back: there is nothing to write
    // again yet.
    assert!(matches!(
        h.answer(&rewrite(heron.clone())),
        Err(Refusal::IllegalDecisionTransition { state: "open", .. })
    ));
    let h = h.must(send_back(Actor::Person, "what is a and what is b?"));
    let d = &h.state.decisions[&DecisionId(1)];
    assert!(matches!(
        d.state,
        DecisionState::SentBack {
            by: Actor::Person,
            ..
        }
    ));
    // Out of the person's queue, and not taken, while its item stays
    // set aside.
    assert_eq!(h.state.open_decisions().count(), 0);
    assert_eq!(
        h.state
            .sent_back_to(&heron)
            .map(|d| d.id)
            .collect::<Vec<_>>(),
        vec![DecisionId(1)]
    );
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked { .. }
    ));
    assert!(matches!(
        h.answer(&Command::Decide {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: Choice::Option(0),
            rationale: t("a"),
        }),
        Err(Refusal::IllegalDecisionTransition {
            state: "sent_back",
            ..
        })
    ));
    // Not sent back twice.
    assert!(matches!(
        h.answer(&send_back(Actor::Person, "again")),
        Err(Refusal::IllegalDecisionTransition {
            state: "sent_back",
            ..
        })
    ));
    // Only its raiser writes it again: not another seat, nor the person.
    for other in [Actor::Agent(agent("wren")), Actor::Person] {
        assert_eq!(
            h.answer(&rewrite(other)),
            Err(Refusal::RewriteIsForTheRaiser(DecisionId(1)))
        );
    }
    let h = h.must(rewrite(heron.clone()));
    let d = h.state.decisions[&DecisionId(1)].clone();
    assert_eq!(d.state, DecisionState::Open);
    assert_eq!((d.options, d.recommended), (3, 2));
    let e = d.explained.clone().unwrap();
    assert_eq!((e.pros, e.cons), (vec![1, 0, 1], vec![0, 1, 0]));
    // Back in the queue under its number, its item still set aside.
    assert_eq!(
        h.state.open_decisions().map(|d| d.id).collect::<Vec<_>>(),
        vec![DecisionId(1)]
    );
    assert_eq!(h.state.sent_back_to(&heron).count(), 0);
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked { .. }
    ));
    // The new wording is on the event the decision now cites; the one
    // it raised with stays on its own.
    let text = |seq: u64, field: &str| {
        h.log[seq as usize - 1]
            .text_field(field)
            .map(|t| t.as_str().to_owned())
    };
    assert_ne!(d.worded, d.at);
    assert_eq!(
        text(d.worded, "question").as_deref(),
        Some("Which store does ris keep its log in?")
    );
    assert_eq!(text(d.worded, "option.2").as_deref(), Some("both"));
    assert_eq!(text(d.at, "question").as_deref(), Some("which?"));
    assert_eq!(text(d.at, "option.1").as_deref(), Some("b"));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
    // Taken now as any open one is.
    let h = h.must(Command::Decide {
        decision: DecisionId(1),
        by: Actor::Person,
        chosen: Choice::Option(2),
        rationale: t("both"),
    });
    assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
}

#[test]
fn a_decision_written_again_is_held_to_what_a_raised_one_is() {
    let sent_back = item_in(ItemStateKind::Blocked)
        .after(&send_back(Actor::Person, "unclear"))
        .expect("the person sends D-1 back");
    assert!(matches!(
        sent_back.state.decisions[&DecisionId(1)].state,
        DecisionState::SentBack { .. }
    ));
    let refusal = |c: Command| sent_back.after(&c).err();
    let heron = Actor::Agent(agent("heron"));
    let one_option = rewrite_as(
        heron.clone(),
        Wording {
            options: vec![t("a file")],
            recommended: 0,
            ..good_wording()
        },
    );
    assert_eq!(refusal(one_option), Some(Refusal::MalformedDecision));
    let thin = rewrite_as(
        heron.clone(),
        Wording {
            pros: vec![(0, t("simple"))],
            ..good_wording()
        },
    );
    assert_eq!(
        refusal(thin),
        Some(Refusal::NotAsADecisionIsWritten {
            faults: vec![fault("option.2", Point::EveryOption)]
        }),
        "option 2 has neither a pro nor a con"
    );
    // A point is checked against the options written now, not those
    // it had.
    let past = rewrite_as(
        heron.clone(),
        Wording {
            cons: vec![(1, t("a dependency")), (3, t("x"))],
            ..good_wording()
        },
    );
    assert!(matches!(
        refusal(past),
        Some(Refusal::NoSuchOption {
            chosen: 3,
            options: 3,
            ..
        })
    ));
}

#[test]
fn an_answer_outside_the_options_is_recorded_as_one_more() {
    let h = item_in(ItemStateKind::Blocked);
    assert_eq!(
        h.answer(&Command::Decide {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: Choice::Option(2),
            rationale: t("x"),
        }),
        Err(Refusal::NoSuchOption {
            decision: DecisionId(1),
            chosen: 2,
            options: 2
        })
    );
    let h = h.must(Command::Decide {
        decision: DecisionId(1),
        by: Actor::Person,
        chosen: Choice::Other(t("neither: do c")),
        rationale: t("both options assume the daemon exists"),
    });
    let d = &h.state.decisions[&DecisionId(1)];
    let DecisionState::Taken { chosen, at, .. } = &d.state else {
        panic!("taken");
    };
    assert_eq!(*chosen, d.options, "one past the offered options");
    let taken = h.log.iter().find(|e| e.seq == *at).unwrap();
    assert_eq!(taken.text_field("other").unwrap().as_str(), "neither: do c");
    assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
}

#[test]
fn a_mechanical_decision_is_taken_at_once_by_its_raiser() {
    let h = item_in(ItemStateKind::Claimed);
    let before = h.log.len();
    let h = h.must(item_command(CommandKind::RaiseMechanical).unwrap());
    let d = &h.state.decisions[&DecisionId(1)];
    assert!(matches!(
        d.state,
        DecisionState::Taken {
            by: Actor::Agent(_),
            chosen: 1,
            ..
        }
    ));
    assert_eq!(h.log.len(), before + 2, "raised and taken are two events");
    assert_eq!(
        h.log[before + 1].text_field("rationale").unwrap().as_str(),
        "because"
    );
}

#[test]
fn a_second_claim_is_refused_and_only_the_holder_finishes() {
    let h = item_in(ItemStateKind::Claimed);
    assert!(matches!(
        h.answer(&Command::Claim {
            item: ItemId(1),
            agent: agent("wren")
        }),
        Err(Refusal::IllegalItemTransition {
            state: "claimed",
            command: CommandKind::Claim,
            ..
        })
    ));
    assert_eq!(
        h.answer(&Command::Done {
            item: ItemId(1),
            by: agent("wren"),
            evidence: vec![evidence(1)],
        }),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("heron")
        })
    );
    assert_eq!(
        h.answer(&Command::Done {
            item: ItemId(1),
            by: agent("heron"),
            evidence: vec![],
        }),
        Err(Refusal::NoEvidence(ItemId(1)))
    );
}

#[test]
fn an_auditor_reviews_others_work_once() {
    let h = item_in(ItemStateKind::Merged);
    assert_eq!(
        h.answer(&Command::Audit {
            item: ItemId(1),
            by: agent("heron"),
        }),
        Err(Refusal::AuditOwnWork(ItemId(1))),
        "heron wrote it"
    );
    let h = h.must(Command::Audit {
        item: ItemId(1),
        by: agent("wren"),
    });
    assert_eq!(h.state.items[&ItemId(1)].audited_by, vec![agent("wren")]);
    assert_eq!(
        h.answer(&Command::Audit {
            item: ItemId(1),
            by: agent("wren"),
        }),
        Err(Refusal::AlreadyAudited {
            item: ItemId(1),
            by: agent("wren")
        })
    );
}

#[test]
fn a_claim_is_released_by_its_holder_or_the_person_only() {
    let h = item_in(ItemStateKind::Claimed);
    assert_eq!(
        h.answer(&Command::Release {
            item: ItemId(1),
            by: Actor::Agent(agent("wren")),
        }),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("heron")
        })
    );
    let h = h.must(Command::Release {
        item: ItemId(1),
        by: Actor::Person,
    });
    assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
    h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("wren"),
    });
}

fn supersede(item: ItemId, by: ItemId, actor: Actor) -> Command {
    Command::Supersede { item, by, actor }
}

#[test]
fn only_the_person_supersedes_and_only_with_a_live_item() {
    let h = item_in(ItemStateKind::Ready);
    let heron = Actor::Agent(agent("heron"));
    assert_eq!(
        h.answer(&supersede(ItemId(1), ItemId(2), heron)),
        Err(Refusal::SupersedeIsForThePerson(ItemId(1)))
    );
    assert_eq!(
        h.answer(&supersede(ItemId(1), ItemId(1), Actor::Person)),
        Err(Refusal::NotAReplacement {
            item: ItemId(1),
            by: ItemId(1)
        })
    );
    assert_eq!(
        h.answer(&supersede(ItemId(1), ItemId(9), Actor::Person)),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
    let h = h.must(supersede(ItemId(1), ItemId(2), Actor::Person));
    assert_eq!(h.state.ready().count(), 1, "the superseded item left ready");
    // A chain cannot loop back: I-2 cannot be replaced by I-1.
    assert_eq!(
        h.answer(&supersede(ItemId(2), ItemId(1), Actor::Person)),
        Err(Refusal::NotAReplacement {
            item: ItemId(2),
            by: ItemId(1)
        })
    );
}

/// A supersede that would make the replacement wait on itself is
/// refused, so the graph never holds a cycle: directly (I-3 depends on
/// I-1, which it would replace) and through another item (I-4 depends
/// on I-3, which depends on I-1). A replacement outside the chain is
/// accepted.
#[test]
fn a_supersede_that_closes_a_cycle_through_the_dependencies_is_refused() {
    let depending = |goal: &str, on: u32| Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t(goal),
        checks: vec![],
        depends_on: vec![ItemId(on)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    };
    let state = item_in(ItemStateKind::Ready)
        .after(&depending("second", 1))
        .expect("I-3 is added")
        .after(&depending("third", 3))
        .expect("I-4 is added")
        .state;
    for by in [3, 4] {
        assert_eq!(
            apply(&state, &supersede(ItemId(1), ItemId(by), Actor::Person)).err(),
            Some(Refusal::NotAReplacement {
                item: ItemId(1),
                by: ItemId(by)
            }),
            "supersede I-1 by I-{by}"
        );
    }
    assert!(apply(&state, &supersede(ItemId(1), ItemId(2), Actor::Person)).is_ok());
}

/// A superseded item is final: it is not claimed and not superseded
/// again, and nothing is replaced by it.
#[test]
fn a_superseded_item_is_not_claimed_or_replaced_again_and_replaces_nothing() {
    let state = item_in(ItemStateKind::Superseded)
        .after(&Command::ItemAdd {
            tag: crate::command::Tag::Open,
            goal: t("a third"),
            checks: vec![],
            depends_on: vec![],
            carries: vec![],
            reworks: Rework::Unstated,
            further: false,
            by: Actor::Person,
        })
        .expect("a third item is added")
        .state;
    let claimed = apply(
        &state,
        &Command::Claim {
            item: ItemId(1),
            agent: agent("heron"),
        },
    )
    .err();
    assert!(
        matches!(
            claimed,
            Some(Refusal::IllegalItemTransition {
                state: "superseded",
                ..
            })
        ),
        "{claimed:?}"
    );
    let again = apply(&state, &supersede(ItemId(1), ItemId(3), Actor::Person)).err();
    assert!(
        matches!(
            again,
            Some(Refusal::IllegalItemTransition {
                state: "superseded",
                ..
            })
        ),
        "{again:?}"
    );
    assert_eq!(
        apply(&state, &supersede(ItemId(3), ItemId(1), Actor::Person)).err(),
        Some(Refusal::NotAReplacement {
            item: ItemId(3),
            by: ItemId(1)
        })
    );
}

#[test]
fn a_dependency_on_a_superseded_item_waits_on_its_replacement() {
    let h = item_in(ItemStateKind::Ready);
    let h = h.must(Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("depends on the first"),
        checks: vec![],
        depends_on: vec![ItemId(1)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    let h = h.must(supersede(ItemId(1), ItemId(2), Actor::Person));
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(3),
            agent: agent("wren")
        }),
        Err(Refusal::DependenciesOpen {
            item: ItemId(3),
            waiting_on: vec![ItemId(2)]
        })
    );
    let h = h.must(Command::Claim {
        item: ItemId(2),
        agent: agent("heron"),
    });
    let h = h.must(Command::Done {
        item: ItemId(2),
        by: agent("heron"),
        evidence: vec![evidence(1)],
    });
    let h = h.must(Command::Merge {
        item: ItemId(2),
        commit: CommitHash("abc".into()),
        lines: None,
    });
    h.must(Command::Claim {
        item: ItemId(3),
        agent: agent("wren"),
    });
}

fn depend(item: u32, on: &[u32]) -> Command {
    Command::Depend {
        item: ItemId(item),
        on: on.iter().map(|n| ItemId(*n)).collect(),
        by: Actor::Agent(agent("wren")),
    }
}

/// An item found to wait on one a seat holds leaves ready, and a claim
/// of it is refused, until that item merges; then it is ready again.
/// The event holds the dependency and who recorded it, and a fold of
/// the log gives the same state and index.
#[test]
fn an_item_given_a_dependency_on_a_claimed_item_leaves_ready_until_it_merges() {
    let ready = |h: &Harness| h.state.ready().map(|i| i.id.0).collect::<Vec<_>>();
    let h = item_in(ItemStateKind::Claimed);
    assert_eq!(ready(&h), [2]);
    let h = h.must(depend(2, &[1]));
    assert_eq!(
        h.log.last().unwrap().structure,
        Structure::ItemDependencyAdded {
            item: ItemId(2),
            depends_on: vec![ItemId(1)],
            by: Actor::Agent(agent("wren")),
        }
    );
    assert_eq!(ready(&h), [0u32; 0]);
    assert_eq!(h.state.dependents(ItemId(1)), [ItemId(2)]);
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(2),
            agent: agent("wren")
        }),
        Err(Refusal::DependenciesOpen {
            item: ItemId(2),
            waiting_on: vec![ItemId(1)]
        })
    );
    let h = h
        .must(Command::Done {
            item: ItemId(1),
            by: agent("heron"),
            evidence: vec![evidence(1)],
        })
        .must(Command::Merge {
            item: ItemId(1),
            commit: CommitHash("abc".into()),
            lines: None,
        });
    assert_eq!(ready(&h), [2]);
    assert_eq!(h.state.check_index(), Ok(()));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// A seat that holds an item records what it waits on and releases it:
/// the item is then left out of ready. A dependency is added beside
/// those the item has, each once, and one it has already is not
/// recorded again.
#[test]
fn a_claimed_item_takes_a_dependency_and_one_held_already_is_not_recorded_again() {
    let h = item_in(ItemStateKind::Claimed)
        .must(depend(1, &[2]))
        .must(Command::Release {
            item: ItemId(1),
            by: Actor::Agent(agent("heron")),
        });
    assert_eq!(h.state.ready().map(|i| i.id.0).collect::<Vec<_>>(), [2]);
    assert_eq!(
        h.answer(&depend(1, &[2])),
        Err(Refusal::AlreadyDependsOn(ItemId(1)))
    );
    assert_eq!(
        h.answer(&depend(1, &[])),
        Err(Refusal::AlreadyDependsOn(ItemId(1)))
    );
    let h = h.must(unlinked_item()).must(depend(1, &[3, 2, 3]));
    assert_eq!(
        h.log.last().unwrap().structure,
        Structure::ItemDependencyAdded {
            item: ItemId(1),
            depends_on: vec![ItemId(3)],
            by: Actor::Agent(agent("wren")),
        },
        "only the new one, once"
    );
    assert_eq!(h.state.items[&ItemId(1)].depends_on, [ItemId(2), ItemId(3)]);
}

/// A dependency that would make the item wait on itself is refused, so
/// the graph never holds a cycle: on itself, on an item that depends on
/// it (I-3 on I-1), on one that waits on it through another (I-4 on
/// I-3), and on one that waits on it through a replacement (I-6 on I-5,
/// which I-1 replaces). One outside the chain is accepted.
#[test]
fn a_dependency_that_closes_a_cycle_is_refused() {
    let depending = |on: u32| Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("built on another"),
        checks: vec![],
        depends_on: vec![ItemId(on)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    };
    let h = item_in(ItemStateKind::Ready)
        .must(depending(1))
        .must(depending(3))
        .must(unlinked_item())
        .must(depending(5))
        .must(supersede(ItemId(5), ItemId(1), Actor::Person));
    for on in [1, 3, 4, 6] {
        assert_eq!(
            h.answer(&depend(1, &[on])),
            Err(Refusal::WouldWaitOnItself {
                item: ItemId(1),
                on: ItemId(on)
            }),
            "I-1 on I-{on}"
        );
    }
    // Named beside one that is allowed, it refuses both.
    assert_eq!(
        h.answer(&depend(1, &[2, 4])),
        Err(Refusal::WouldWaitOnItself {
            item: ItemId(1),
            on: ItemId(4)
        })
    );
    assert_eq!(h.state.items[&ItemId(1)].depends_on, []);
    h.must(depend(1, &[2]));
}

/// A dependency is on an item that exists and will merge, and is given
/// to an item nobody has finished: a done or merged item is past the
/// claim a dependency holds back.
#[test]
fn a_dependency_is_on_a_live_item_and_for_an_item_not_finished() {
    let h = item_in(ItemStateKind::Ready);
    assert_eq!(
        h.answer(&depend(1, &[9])),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
    assert_eq!(
        h.answer(&depend(9, &[1])),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
    let retired = h.must(retire(&[2], Actor::Person));
    assert_eq!(
        retired.answer(&depend(1, &[2])),
        Err(Refusal::DependsOnRetired(ItemId(2)))
    );
    for (kind, state) in [
        (ItemStateKind::Done, "done"),
        (ItemStateKind::Merged, "merged"),
    ] {
        assert_eq!(
            item_in(kind).answer(&depend(1, &[2])),
            Err(Refusal::IllegalItemTransition {
                item: ItemId(1),
                state,
                command: CommandKind::Depend,
            })
        );
    }
    // An item set aside takes one, and stays set aside.
    let blocked = item_in(ItemStateKind::Blocked).must(depend(1, &[2]));
    assert_eq!(
        item_state_kind(&blocked.state.items[&ItemId(1)].state),
        ItemStateKind::Blocked
    );
}

fn retire(items: &[u32], actor: Actor) -> Command {
    retire_as(items, None, actor)
}

/// A retire of `items` that gives `kind`.
fn retire_as(items: &[u32], kind: Option<RetireKind>, actor: Actor) -> Command {
    Command::Retire {
        items: items.iter().map(|n| ItemId(*n)).collect(),
        reason: t("will not be built"),
        kind,
        actor,
    }
}

/// `seat` asking the person to retire `item`, with a reason.
fn asks_retire(item: u32, seat: &str) -> Command {
    asks_retire_as(item, seat, None)
}

/// `seat` asking the person to retire `item`, with a reason and `kind`.
fn asks_retire_as(item: u32, seat: &str, kind: Option<RetireKind>) -> Command {
    Command::RetireRequest {
        item: ItemId(item),
        reason: t("merged work already does it"),
        kind,
        actor: Actor::Agent(agent(seat)),
    }
}

#[test]
fn only_the_person_retires_with_a_reason_and_a_merged_item_stands() {
    let h = item_in(ItemStateKind::Merged);
    assert_eq!(
        h.answer(&retire(&[2], Actor::Agent(agent("heron")))),
        Err(Refusal::RetireIsForThePerson)
    );
    assert_eq!(
        h.answer(&Command::Retire {
            items: vec![ItemId(2)],
            reason: t(" "),
            kind: None,
            actor: Actor::Person,
        }),
        Err(Refusal::RetireNeedsReason)
    );
    assert_eq!(
        h.answer(&retire(&[], Actor::Person)),
        Err(Refusal::NothingToRetire)
    );
    // The merged I-1 given beside the ready I-2 refuses both.
    assert!(matches!(
        h.answer(&retire(&[2, 1], Actor::Person)),
        Err(Refusal::IllegalItemTransition {
            item: ItemId(1),
            state: "merged",
            command: CommandKind::Retire,
        })
    ));
    assert_eq!(
        item_state_kind(&h.state.items[&ItemId(2)].state),
        ItemStateKind::Ready
    );
    let h = h.must(retire(&[2, 2], Actor::Person));
    let e = h.log.last().unwrap();
    assert_eq!(
        e.structure,
        Structure::ItemsRetired {
            items: vec![ItemId(2)],
            kind: None,
        },
        "each item once"
    );
    assert_eq!(
        h.state.items[&ItemId(2)].state,
        ItemState::Retired { at: e.seq }
    );
}

#[test]
fn an_item_waited_on_through_a_replacement_is_retired_only_with_its_waiter() {
    // I-3 depends on I-1, which I-2 replaces: I-3 waits on I-2.
    let h = item_in(ItemStateKind::Ready);
    let h = h.must(Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("depends on the first"),
        checks: vec![],
        depends_on: vec![ItemId(1)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    let h = h.must(supersede(ItemId(1), ItemId(2), Actor::Person));
    assert_eq!(
        h.answer(&retire(&[2], Actor::Person)),
        Err(Refusal::RetireWaitedOn {
            item: ItemId(2),
            waiting: vec![ItemId(3)]
        })
    );
    let h = h.must(retire(&[2, 3], Actor::Person));
    assert_eq!(h.state.ready().count(), 0);
    // Nothing new may wait on it, directly or through what it replaced.
    for dep in [ItemId(1), ItemId(2)] {
        assert_eq!(
            h.answer(&Command::ItemAdd {
                tag: crate::command::Tag::Open,
                goal: t("late"),
                checks: vec![],
                depends_on: vec![dep],
                carries: vec![],
                reworks: Rework::Unstated,
                further: false,
                by: Actor::Person,
            }),
            Err(Refusal::DependsOnRetired(dep))
        );
    }
    // A retired item is out of the phase's tagged work, and a fold of
    // the log gives the same state.
    assert_eq!(h.state.tagged(PhaseId(1)).count(), 0);
    assert_eq!(State::fold(&h.log).unwrap().items, h.state.items);
}

/// I-3 depends on I-1 directly: I-1 is retired only with I-3, and no
/// item that is not there is retired.
#[test]
fn an_item_waited_on_directly_is_retired_only_with_its_waiter() {
    let h = item_in(ItemStateKind::Ready)
        .after(&Command::ItemAdd {
            tag: crate::command::Tag::Open,
            goal: t("built on the first"),
            checks: vec![],
            depends_on: vec![ItemId(1)],
            carries: vec![],
            reworks: Rework::Unstated,
            further: false,
            by: Actor::Person,
        })
        .unwrap();
    assert!(matches!(
        h.after(&retire(&[1], Actor::Person)),
        Err(Refusal::RetireWaitedOn { item: ItemId(1), waiting }) if waiting == [ItemId(3)]
    ));
    assert!(matches!(
        h.after(&retire(&[99], Actor::Person)),
        Err(Refusal::UnknownItem(ItemId(99)))
    ));
    let retired = h.after(&retire(&[1, 3], Actor::Person)).unwrap();
    assert!(matches!(
        retired.state.items[&ItemId(3)].state,
        ItemState::Retired { .. }
    ));
}

/// The person retires an item a seat holds, and the claim ends with it:
/// the item is retired, and no seat holds it. A seat's retire of it, even
/// the holder's, is refused as before.
#[test]
fn the_person_retires_a_claimed_item_and_its_claim_ends() {
    let h = item_in(ItemStateKind::Claimed);
    assert_eq!(
        h.answer(&retire(&[1], Actor::Agent(agent("heron")))),
        Err(Refusal::RetireIsForThePerson)
    );
    let retired = h.must(retire(&[1], Actor::Person));
    assert!(matches!(
        retired.state.items[&ItemId(1)].state,
        ItemState::Retired { .. }
    ));
    assert_eq!(retired.state.in_hand(&agent("heron")).count(), 0);
    assert!(matches!(
        retired.answer(&Command::Done {
            item: ItemId(1),
            by: agent("heron"),
            evidence: vec![evidence(3)],
        }),
        Err(Refusal::IllegalItemTransition {
            state: "retired",
            ..
        })
    ));
}

/// A done item whose merge is in the line of merges is not retired until
/// the merge has ended: refused, left the line, or made.
#[test]
fn an_item_whose_merge_is_in_the_line_is_retired_only_once_the_merge_ends() {
    let asked = item_in(ItemStateKind::Done).must(Command::MergeAsked {
        item: ItemId(1),
        seat: agent("heron"),
    });
    assert!(asked.state.merging.contains(&ItemId(1)));
    assert_eq!(
        asked.answer(&retire(&[1], Actor::Person)),
        Err(Refusal::RetireWhileMerging(ItemId(1)))
    );
    for ended in [
        Command::MergeLeft { item: ItemId(1) },
        Command::MergeRefused {
            item: ItemId(1),
            reason: crate::primitives::MergeReason::Conflict,
        },
    ] {
        let after = asked.must(ended);
        assert!(!after.state.merging.contains(&ItemId(1)));
        after.must(retire(&[1], Actor::Person));
    }
    let merged = asked.must(Command::Merge {
        item: ItemId(1),
        commit: CommitHash("def".into()),
        lines: None,
    });
    assert!(merged.state.merging.is_empty());
}

/// Every refusal of a retire ends with a step that says what to do next,
/// and no step is the general one that only points at the report. The
/// refusals are those the core gives a retire, over a grid of logs and
/// commands: an item in each state, one waited on and one whose merge is
/// in the line; the person and a seat; a reason and a blank one; no
/// item, the item and one that is not there. A refusal retire comes to
/// give on that grid is held to the rule without being listed here.
#[test]
fn every_refusal_of_a_retire_says_what_to_do_next() {
    let waited_on = item_in(ItemStateKind::Ready).must(Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("built on the first"),
        checks: vec![],
        depends_on: vec![ItemId(1)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    let merging = item_in(ItemStateKind::Done).must(Command::MergeAsked {
        item: ItemId(1),
        seat: agent("heron"),
    });
    let logs: Vec<Harness> = ItemStateKind::ALL
        .iter()
        .map(|kind| item_in(*kind))
        .chain([waited_on, merging])
        .collect();
    let commands: Vec<Command> = [Actor::Person, Actor::Agent(agent("heron"))]
        .into_iter()
        .flat_map(|actor| {
            [t("will not be built"), t(" ")]
                .into_iter()
                .flat_map(move |reason| {
                    let actor = actor.clone();
                    [vec![], vec![ItemId(1)], vec![ItemId(99)]]
                        .into_iter()
                        .map(move |items| Command::Retire {
                            items,
                            reason: reason.clone(),
                            kind: None,
                            actor: actor.clone(),
                        })
                })
        })
        .collect();
    let refusals: Vec<Refusal> = logs
        .iter()
        .flat_map(|h| commands.iter().filter_map(|c| h.answer(c).err()))
        .collect();
    let general = Refusal::IllegalItemTransition {
        item: ItemId(1),
        state: "ready",
        command: CommandKind::MergeAsked,
    }
    .next_step();
    for r in &refusals {
        let next = r.next_step();
        assert!(!next.is_empty(), "{r}");
        assert_ne!(next, general, "{r}");
    }
    // The grid reaches each refusal the retire gives today, so the rule
    // above is held on every one of them.
    let reached = |found: &dyn Fn(&Refusal) -> bool| refusals.iter().any(found);
    assert!(reached(&|r| matches!(r, Refusal::RetireIsForThePerson)));
    assert!(reached(&|r| matches!(r, Refusal::RetireNeedsReason)));
    assert!(reached(&|r| matches!(r, Refusal::NothingToRetire)));
    assert!(reached(&|r| matches!(r, Refusal::UnknownItem(_))));
    assert!(reached(&|r| matches!(r, Refusal::RetireWaitedOn { .. })));
    assert!(reached(&|r| matches!(r, Refusal::RetireWhileMerging(_))));
    for state in ["retired", "superseded", "merged"] {
        assert!(
            reached(&|r| matches!(
                r,
                Refusal::IllegalItemTransition { state: s, command: CommandKind::Retire, .. }
                    if *s == state
            )),
            "{state}"
        );
    }
}

/// A retired item, left in the backlog by the phase that closed, is
/// neither brought into the next phase nor tagged for any phase.
#[test]
fn a_retired_item_is_neither_brought_in_nor_tagged() {
    let next = item_in(ItemStateKind::Retired)
        .after(&Command::PhaseClose)
        .and_then(|h| {
            h.after(&Command::PhaseOpen {
                goal: t("next"),
                move_on: false,
                branch: None,
            })
        })
        .unwrap();
    let refused = |c: Command| {
        matches!(
            next.after(&c),
            Err(Refusal::IllegalItemTransition {
                item: ItemId(1),
                state: "retired",
                ..
            })
        )
    };
    assert!(refused(Command::BringIn {
        item: ItemId(1),
        actor: Actor::Person,
    }));
    for phase in [Some(PhaseId(3)), None] {
        assert!(refused(Command::Tag {
            item: ItemId(1),
            phase,
            actor: Actor::Person,
        }));
    }
}

/// A linear congruential generator, as a value: enough to vary a
/// history, and the same on every run. Each draw gives the generator
/// after it beside what was drawn.
#[derive(Clone, Copy)]
struct Rng(u64);

impl Rng {
    /// A number below `n`, or 0 where `n` is 0.
    fn below(self, n: u32) -> (u32, Rng) {
        let rng = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (((rng >> 33) % u64::from(n.max(1))) as u32, Rng(rng))
    }

    /// One of the first `items` items.
    fn item(self, items: u32) -> (ItemId, Rng) {
        let (n, rng) = self.below(items);
        (ItemId(n + 1), rng)
    }

    /// Fewer than `most` of the first `items` items: how many is drawn
    /// first, then each in turn.
    fn some_items(self, most: u32, items: u32) -> (Vec<ItemId>, Rng) {
        let (count, rng) = self.below(most);
        (0..count).fold((Vec::new(), rng), |(drawn, rng), _| {
            let (item, rng) = rng.item(items);
            ([drawn, vec![item]].concat(), rng)
        })
    }
}

/// The harness after one more command of the pseudo-random history
/// `rng` draws, and the generator after it: an add, a dependency, a
/// decision, a replacement, an action, a merge, a rework or a
/// dependency given to an item there already. A command
/// the core refuses leaves the harness as it was.
fn random_step(h: Harness, rng: Rng) -> (Harness, Rng) {
    let items = h.state.items.size() as u32;
    let (arm, rng) = rng.below(9);
    match arm {
        0 | 1 => {
            let (drawn, rng) = if items == 0 {
                (vec![], rng)
            } else {
                rng.some_items(3, items)
            };
            // Each once, in id order.
            let depends_on = drawn
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let added = h.must(Command::ItemAdd {
                tag: crate::command::Tag::Open,
                goal: t("an item"),
                checks: vec![],
                depends_on,
                carries: vec![],
                reworks: Rework::Unstated,
                further: false,
                by: Actor::Person,
            });
            (added, rng)
        }
        2 if items > 0 => {
            let (item, rng) = rng.item(items);
            let agent = agent("heron");
            let claimed = h.after(&Command::Claim {
                item,
                agent: agent.clone(),
            });
            let released = match claimed {
                Ok(claimed) => claimed
                    .must(Command::DecisionRaise {
                        by: Actor::Agent(agent.clone()),
                        about: Some(item),
                        class: DecisionClass::Mechanical,
                        question: t("q"),
                        options: vec![t("a"), t("b")],
                        recommended: 0,
                        rationale: t("r"),
                    })
                    .must(Command::Release {
                        item,
                        by: Actor::Agent(agent),
                    }),
                Err(_) => h,
            };
            (released, rng)
        }
        3 if items > 1 => {
            // Refused when the pair is not allowed; either
            // way the index must still match.
            let (item, rng) = rng.item(items);
            let (by, rng) = rng.item(items);
            (h.tried(&supersede(item, by, Actor::Person)), rng)
        }
        4 if items > 0 => {
            // Refused when an item cannot take it.
            let (blocks, rng) = rng.some_items(2, items);
            let (informs, rng) = rng.some_items(3, items);
            let raised = h.tried(&Command::RaiseAction {
                by: Actor::Person,
                what: t("do it"),
                done_when: t("done"),
                blocks,
                informs,
            });
            (raised, rng)
        }
        5 if !h.state.actions.is_empty() => {
            let (n, rng) = rng.below(h.state.actions.size() as u32);
            let done = h.tried(&Command::ActionDone {
                action: crate::ids::ActionId(n + 1),
                by: Actor::Person,
                evidence: vec![],
                note: Some(t("did it")),
            });
            (done, rng)
        }
        6 if items > 0 => {
            // Merged where it can be, so that it can be reworked.
            let (item, rng) = rng.item(items);
            let by = agent("heron");
            let merged = h
                .tried(&Command::Claim {
                    item,
                    agent: by.clone(),
                })
                .tried(&Command::Done {
                    item,
                    by,
                    evidence: vec![evidence(1)],
                })
                .tried(&Command::Merge {
                    item,
                    commit: CommitHash(format!("c{item}")),
                    lines: None,
                });
            (merged, rng)
        }
        7 if items > 0 => {
            // Refused unless the item it cites has merged.
            let (item, rng) = rng.item(items);
            (h.tried(&rework_of(item)), rng)
        }
        8 if items > 1 => {
            // Refused where the item is finished or would wait on itself.
            let (item, rng) = rng.item(items);
            let (on, rng) = rng.item(items);
            (h.tried(&depend(item.0, &[on.0])), rng)
        }
        _ => (h, rng),
    }
}

/// The reverse index is a second copy of facts the log already
/// holds, so it is checked against a full scan after every command
/// of a long pseudo-random history of adds, dependencies, decisions
/// and replacements, and against a fresh fold of the log.
#[test]
fn the_reverse_index_always_matches_a_scan() {
    let reworked: usize = (1..=20u64)
        .map(|seed| {
            let opened = Harness::new().must(Command::PhaseOpen {
                goal: t("index"),
                move_on: false,
                branch: None,
            });
            let (h, _) = (0..150).fold((opened, Rng(seed)), |(h, rng), _| {
                let (h, rng) = random_step(h, rng);
                assert_eq!(h.state.check_index(), Ok(()), "seed {seed}");
                // No item waits on itself, whatever was added, replaced
                // or given a dependency.
                let waiting_on_itself: Vec<ItemId> = h
                    .state
                    .items
                    .values()
                    .filter(|i| !i.state.is_withdrawn())
                    .filter(|i| i.depends_on.iter().any(|d| h.state.waits_on(*d, i.id)))
                    .map(|i| i.id)
                    .collect();
                assert_eq!(waiting_on_itself, [], "seed {seed}");
                (h, rng)
            });
            assert!(
                !h.state.index.replaced.is_empty()
                    && !h.state.index.dependents.is_empty()
                    && !h.state.index.actions_about.is_empty(),
                "seed {seed} exercised too little"
            );
            assert_eq!(State::fold(&h.log).unwrap(), h.state, "seed {seed}");
            h.state.index.reworked_by.size()
        })
        .sum();
    assert!(reworked > 0, "no history reworked an item");
}

/// The rework link is not a dependency: an item whose `reworks` cites
/// an item that has not merged is still ready, waits on nothing, and is
/// no dependent of it. The command never adds such a link, so the state
/// is given one directly; a ready computation or a dependency walk that
/// followed `reworks` would hold the item back here.
#[test]
fn ready_and_the_dependency_walk_ignore_the_rework_link() {
    let h = item_in(ItemStateKind::Ready);
    let h = h.must(unlinked_item());
    let fix = *h.state.items.last().unwrap().0;
    let linked = crate::primitives::Item {
        reworks: Some(ItemId(1)),
        ..h.state.items[&fix].clone()
    };
    let state = State {
        items: h.state.items.insert(fix, linked),
        ..h.state
    };
    assert!(matches!(state.items[&ItemId(1)].state, ItemState::Ready));
    assert!(state.ready().any(|i| i.id == fix));
    assert!(state.unlanded_dependencies(&state.items[&fix]).is_empty());
    assert!(!state.dependents(ItemId(1)).contains(&fix));
}

/// An item added with no link of any kind.
fn unlinked_item() -> Command {
    Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("fix what it left"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    }
}

#[test]
fn a_wrong_index_is_caught() {
    let h = item_in(ItemStateKind::Ready);
    let h = h.must(supersede(ItemId(1), ItemId(2), Actor::Person));
    assert_eq!(h.state.check_index(), Ok(()));
    let wrong = State {
        index: crate::state::Index {
            replaced: Default::default(),
            ..h.state.index.clone()
        },
        ..h.state
    };
    assert!(wrong.check_index().is_err());
}

#[test]
fn a_paused_seat_finishes_what_it_holds_and_takes_nothing_new() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = agent("heron");
    let pause = |actor| Command::Pause {
        seats: vec![agent("heron"), agent("wren")],
        at: StopAt::Claim,
        actor,
    };
    assert_eq!(
        h.answer(&pause(Actor::Agent(heron.clone()))),
        Err(Refusal::SeatControlIsForThePerson)
    );
    let h = h.must(pause(Actor::Person));
    // What it holds, it finishes.
    let h = h.must(Command::Done {
        item: ItemId(1),
        by: heron.clone(),
        evidence: vec![evidence(1)],
    });
    let h = h.must(Command::Merge {
        item: ItemId(1),
        commit: CommitHash("abc".into()),
        lines: None,
    });
    // Nothing new: no claim, and no audit for the paused auditor.
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(2),
            agent: heron.clone()
        }),
        Err(Refusal::SeatPaused(heron.clone()))
    );
    assert_eq!(
        h.answer(&Command::Audit {
            item: ItemId(1),
            by: agent("wren")
        }),
        Err(Refusal::SeatPaused(agent("wren")))
    );
    let h = h.must(Command::Resume {
        seats: vec![heron.clone()],
        actor: Actor::Person,
    });
    let h = h.must(Command::Claim {
        item: ItemId(2),
        agent: heron,
    });
    assert!(h.state.paused.contains(&agent("wren")));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_pause_says_how_far_the_seat_goes_and_a_resume_forgets_it() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = agent("heron");
    let pause = |at| Command::Pause {
        seats: vec![agent("heron")],
        at,
        actor: Actor::Person,
    };
    assert_eq!(h.state.stop_at(&heron), None);
    let h = h.must(pause(StopAt::Commit));
    assert_eq!(h.state.stop_at(&heron), Some(StopAt::Commit));
    let h = h.must(pause(StopAt::Now));
    assert_eq!(h.state.stop_at(&heron), Some(StopAt::Now));
    let h = h.must(pause(StopAt::Claim));
    assert_eq!(h.state.stop_at(&heron), Some(StopAt::Claim));
    let h = h.must(pause(StopAt::Commit));
    let h = h.must(Command::Resume {
        seats: vec![heron.clone()],
        actor: Actor::Person,
    });
    assert_eq!(h.state.stop_at(&heron), None);
    assert!(h.state.stops_at.is_empty());
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// A seat paused at its commit has its merge wait for `ris up`, and is
/// told that its commit is kept; paused another way, or not paused, its
/// merge may start.
#[test]
fn a_merge_waits_for_up_only_while_its_seat_is_paused_at_its_commit() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = agent("heron");
    assert_eq!(merge_may_start(&h.state, &heron, ItemId(1)), Ok(()));
    let pause = |at| Command::Pause {
        seats: vec![agent("heron")],
        at,
        actor: Actor::Person,
    };
    let h = h.must(pause(StopAt::Commit));
    let refused = merge_may_start(&h.state, &heron, ItemId(1)).unwrap_err();
    assert_eq!(
        refused,
        Refusal::MergeWaitsForUp {
            seat: heron.clone(),
            item: ItemId(1)
        }
    );
    assert_eq!(
        refused.to_string(),
        "refused: heron is paused by the person at its commit: the commit of I-1 is kept, and \
         its merge waits for `ris up heron`"
    );
    [StopAt::Claim, StopAt::Now].into_iter().fold(h, |h, at| {
        let h = h.must(pause(at));
        assert_eq!(
            merge_may_start(&h.state, &heron, ItemId(1)),
            Ok(()),
            "{at:?}"
        );
        h
    });
}

#[test]
fn a_seat_brought_up_to_finish_takes_nothing_new_and_is_down_once_its_run_stops() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = agent("heron");
    let h = h.must(Command::Pause {
        seats: vec![heron.clone()],
        at: StopAt::Commit,
        actor: Actor::Person,
    });
    let h = h.must(Command::Up {
        seats: vec![heron.clone()],
        finish: true,
        actor: Actor::Person,
    });
    // Not paused, so that its run may start, and brought up for the
    // supervisor to start it.
    assert_eq!(h.state.stop_at(&heron), None);
    assert!(h.state.brought_up.contains(&heron));
    let h = h.must(Command::RunStart {
        seat: heron.clone(),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    });
    // What it holds it finishes; nothing new does it take.
    let h = h.must(Command::Done {
        item: ItemId(1),
        by: heron.clone(),
        evidence: vec![evidence(1)],
    });
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(2),
            agent: heron.clone()
        }),
        Err(Refusal::SeatPaused(heron.clone()))
    );
    let h = h.must(Command::RunStop {
        seat: heron.clone(),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    });
    assert_eq!(h.state.stop_at(&heron), Some(StopAt::Claim));
    assert!(h.state.finishing.is_empty());
    // A plain bringing up after a resume lets it take work again.
    let h = h.must(Command::Resume {
        seats: vec![heron.clone()],
        actor: Actor::Person,
    });
    let h = h.must(Command::Up {
        seats: vec![heron.clone()],
        finish: false,
        actor: Actor::Person,
    });
    assert!(!h.state.takes_nothing_new(&heron));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_person_action_blocks_or_informs_and_only_the_person_does_it() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = Actor::Agent(agent("heron"));
    let raise = |by: Actor, blocks: Vec<ItemId>, informs: Vec<ItemId>| Command::RaiseAction {
        by,
        what: t("add the builder seat"),
        done_when: t("ris status lists it"),
        blocks,
        informs,
    };
    // An agent cannot raise one, blocking or not: the log is unchanged.
    let before = h.log.len();
    for (blocks, informs) in [(vec![ItemId(1)], vec![]), (vec![], vec![ItemId(2)])] {
        assert_eq!(
            h.answer(&raise(heron.clone(), blocks, informs)),
            Err(Refusal::RaiseActionIsForThePerson)
        );
    }
    assert_eq!(h.log.len(), before);
    assert_eq!(
        h.answer(&Command::RaiseAction {
            by: Actor::Person,
            what: t(" "),
            done_when: t("x"),
            blocks: vec![],
            informs: vec![],
        }),
        Err(Refusal::MalformedAction)
    );
    // The person raises it: I-1 (claimed) is set aside, I-2 proceeds.
    let h = h.must(raise(Actor::Person, vec![ItemId(1)], vec![ItemId(2)]));
    let a = crate::ids::ActionId(1);
    assert_eq!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked {
            on: vec![Blocker::Action(a)]
        }
    );
    assert_eq!(h.state.items[&ItemId(2)].state, ItemState::Ready);
    assert_eq!(h.state.actions_about(ItemId(2)), &[a]);
    // A second action also blocks I-1: both must clear.
    let h = h.must(Command::RaiseAction {
        by: Actor::Person,
        what: t("run the trial"),
        done_when: t("the transcript is attached"),
        blocks: vec![ItemId(1)],
        informs: vec![],
    });
    let done = |action, by, note: Option<&str>| Command::ActionDone {
        action,
        by,
        evidence: vec![],
        note: note.map(t),
    };
    assert_eq!(
        h.answer(&done(a, heron, Some("done"))),
        Err(Refusal::ActionIsForThePerson(a))
    );
    assert_eq!(
        h.answer(&done(a, Actor::Person, None)),
        Err(Refusal::ActionNeedsResult(a))
    );
    let h = h.must(done(a, Actor::Person, Some("rook added")));
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked { .. }
    ));
    assert!(matches!(
        h.answer(&done(a, Actor::Person, Some("again"))),
        Err(Refusal::IllegalActionTransition { .. })
    ));
    let h = h.must(done(crate::ids::ActionId(2), Actor::Person, Some("ran it")));
    assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
    assert_eq!(h.state.check_index(), Ok(()));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// Only the person gives an action a check: the person's own ris runs
/// it.
#[test]
fn only_the_person_gives_an_action_a_check() {
    let h = item_in(ItemStateKind::Ready)
        .after(&Command::RaiseAction {
            by: Actor::Person,
            what: t("add rook"),
            done_when: t("rook is in the config"),
            blocks: vec![ItemId(1)],
            informs: vec![],
        })
        .unwrap();
    let a = crate::ids::ActionId(1);
    let check = |by| Command::SetActionCheck {
        action: a,
        by,
        check: t("true"),
    };
    assert_eq!(
        h.after(&check(Actor::Agent(agent("heron")))).err(),
        Some(Refusal::ActionIsForThePerson(a))
    );
    let checked = h.after(&check(Actor::Person)).unwrap();
    assert!(checked.state.actions[&a].check.is_some());
}

/// An item blocked on a decision and an action together becomes
/// ready only when both have cleared, in either order.
#[test]
fn a_decision_and_an_action_together_must_both_clear() {
    let a = crate::ids::ActionId(1);
    let d = DecisionId(1);
    for decision_first in [true, false] {
        // I-1 is claimed and set aside on D-1, a substantive decision.
        let h = item_in(ItemStateKind::Blocked);
        let h = h.must(Command::RaiseAction {
            by: Actor::Person,
            what: t("run the trial"),
            done_when: t("the transcript is attached"),
            blocks: vec![ItemId(1)],
            informs: vec![],
        });
        assert_eq!(
            h.state.items[&ItemId(1)].state,
            ItemState::Blocked {
                on: vec![Blocker::Decision(d), Blocker::Action(a)]
            }
        );
        let decide = Command::Decide {
            decision: d,
            by: Actor::Person,
            chosen: Choice::Option(0),
            rationale: t("a"),
        };
        let done = Command::ActionDone {
            action: a,
            by: Actor::Person,
            evidence: vec![],
            note: Some(t("ran it")),
        };
        let (first, second, left) = if decision_first {
            (decide, done, Blocker::Action(a))
        } else {
            (done, decide, Blocker::Decision(d))
        };
        let h = h.must(first);
        assert_eq!(
            h.state.items[&ItemId(1)].state,
            ItemState::Blocked { on: vec![left] },
            "decision first: {decision_first}"
        );
        let h = h.must(second);
        assert_eq!(h.state.items[&ItemId(1)].state, ItemState::Ready);
        assert_eq!(h.state.check_index(), Ok(()));
        assert_eq!(State::fold(&h.log).unwrap(), h.state);
    }
}

#[test]
fn a_worker_that_began_is_recorded_for_an_item_the_log_holds_in_any_state() {
    let h = with_phase_and_item();
    let begin = |item, kind| Command::WorkBegin {
        item: ItemId(item),
        kind,
        by: Actor::Agent(agent("heron")),
        process: Process { id: 41, group: 40 },
    };
    // I-1 is ready: the command the worker goes on to run refuses what
    // it refuses, and the worker is in the log whichever it is.
    let before = h.state.clone();
    let h = h.must(begin(1, WorkKind::Done));
    assert_eq!(
        h.log.last().unwrap().structure,
        Structure::WorkBegun {
            item: ItemId(1),
            kind: WorkKind::Done,
            by: Actor::Agent(agent("heron")),
            process: Process { id: 41, group: 40 },
        }
    );
    let h = h.must(begin(1, WorkKind::Merge));
    assert_eq!(
        h.answer(&begin(99, WorkKind::Done)),
        Err(Refusal::UnknownItem(ItemId(99)))
    );
    // Nothing in the state depends on it but the length of the log.
    assert_eq!(h.state.items, before.items);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_run_is_started_and_stopped_by_the_person_once_at_a_time() {
    let h = with_phase_and_item();
    let start = |actor| Command::RunStart {
        seat: agent("rook"),
        actor,
        runner: t("claude"),
        model: None,
        reasoning: Some(t("medium")),
        process: Some(Process { id: 41, group: 41 }),
        at_reset: true,
        held_back_until: None,
    };
    assert_eq!(
        h.answer(&start(Actor::Agent(agent("heron")))),
        Err(Refusal::SeatControlIsForThePerson)
    );
    let h = h.must(start(Actor::Person));
    // The event records what the run was given, and nothing it was not.
    let started = h.log.last().unwrap();
    let said = |field| started.text_field(field).map(|t| t.as_str().to_owned());
    assert_eq!(said("runner").as_deref(), Some("claude"));
    assert_eq!(said("reasoning").as_deref(), Some("medium"));
    assert_eq!(said("model"), None);
    // And the process that runs it, and that it was started at a
    // limit's reset, as they were given.
    assert!(matches!(
        started.structure,
        Structure::RunStarted {
            process: Some(Process { id: 41, group: 41 }),
            at_reset: true,
            ..
        }
    ));
    assert!(matches!(
        h.answer(&start(Actor::Person)),
        Err(Refusal::AlreadyRunning { .. })
    ));
    let stop = Command::RunStop {
        seat: agent("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    };
    let h = h.must(stop.clone());
    assert_eq!(h.answer(&stop), Err(Refusal::NotRunning(agent("rook"))));
    let h = h.must(Command::Pause {
        seats: vec![agent("rook")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    assert_eq!(
        h.answer(&start(Actor::Person)),
        Err(Refusal::SeatPaused(agent("rook")))
    );
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// What became of a seat's unfinished work is recorded by whoever
/// starts the seats, about an item the log holds: a checkpoint by its
/// commit, whether it left unmerged paths and the earlier checkpoint it
/// keeps, or that none was made, with why in the event's text. Neither
/// changes an item.
#[test]
fn a_checkpoint_is_recorded_by_the_person_about_an_item_the_log_holds() {
    use crate::command::Checkpointed;
    let h = with_phase_and_item();
    let checkpoint = |item, actor, outcome| Command::Checkpoint {
        item: ItemId(item),
        seat: agent("rook"),
        actor,
        outcome,
    };
    let made = || Checkpointed::Made {
        commit: CommitHash("abc".into()),
        left_unmerged: true,
        keeps: Some(CommitHash("def".into())),
    };
    assert_eq!(
        h.answer(&checkpoint(1, Actor::Agent(agent("rook")), made())),
        Err(Refusal::SeatControlIsForThePerson)
    );
    assert_eq!(
        h.answer(&checkpoint(9, Actor::Person, made())),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
    let kept = h.must(checkpoint(1, Actor::Person, made()));
    assert_eq!(
        kept.log.last().unwrap().structure,
        Structure::CheckpointMade {
            item: ItemId(1),
            seat: agent("rook"),
            commit: CommitHash("abc".into()),
            left_unmerged: true,
            keeps: Some(CommitHash("def".into())),
        }
    );
    let refused = kept.must(checkpoint(
        1,
        Actor::Person,
        Checkpointed::Refused {
            why: t("git could not make its commit"),
        },
    ));
    let last = refused.log.last().unwrap();
    assert_eq!(
        last.structure,
        Structure::CheckpointRefused {
            item: ItemId(1),
            seat: agent("rook"),
        }
    );
    assert_eq!(
        last.text_field("why").map(|t| t.as_str()),
        Some("git could not make its commit")
    );
    assert_eq!(refused.state.items, h.state.items);
    assert_eq!(State::fold(&refused.log).unwrap(), refused.state);
}

/// That a seat took an item's checkpoint into its worktree is recorded
/// for the seat that holds the item claimed, with the commit taken in:
/// not for an item no seat has claimed, and not for another seat. It
/// changes no item.
#[test]
fn taking_a_checkpoint_in_is_recorded_for_the_seat_that_holds_the_item() {
    let ready = with_phase_and_item();
    let take = |seat: &str| Command::CheckpointTake {
        item: ItemId(1),
        seat: agent(seat),
        commit: CommitHash("abc".into()),
    };
    assert_eq!(
        ready.answer(&take("rook")),
        Err(Refusal::IllegalItemTransition {
            item: ItemId(1),
            state: "ready",
            command: CommandKind::CheckpointTake,
        })
    );
    let h = ready.must(Command::Claim {
        item: ItemId(1),
        agent: agent("rook"),
    });
    assert_eq!(
        h.answer(&take("heron")),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("rook"),
        })
    );
    let taken = h.must(take("rook"));
    assert_eq!(
        taken.log.last().unwrap().structure,
        Structure::CheckpointTaken {
            item: ItemId(1),
            seat: agent("rook"),
            commit: CommitHash("abc".into()),
        }
    );
    assert_eq!(taken.state.items, h.state.items);
    assert_eq!(State::fold(&taken.log).unwrap(), taken.state);
}

/// An item claimed by a seat whose run stopped on a usage limit is
/// passed on by whoever starts the seats, and only from the seat that
/// holds it: the log records what it was passed on with, and the item
/// is ready again, held by no seat.
#[test]
fn an_item_is_passed_on_by_the_person_from_the_seat_that_holds_it() {
    let h = with_phase_and_item().must(Command::Claim {
        item: ItemId(1),
        agent: agent("rook"),
    });
    let pass_on = |seat: &str, actor| Command::PassOn {
        item: ItemId(1),
        seat: agent(seat),
        actor,
        resets_at: Some(7_200_000),
        files: Some(t("src/a.rs\nsrc/b.rs")),
        words: Some(t("halfway through the parser")),
    };
    assert_eq!(
        h.answer(&pass_on("rook", Actor::Agent(agent("rook")))),
        Err(Refusal::SeatControlIsForThePerson)
    );
    assert_eq!(
        h.answer(&pass_on("heron", Actor::Person)),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("rook"),
        })
    );
    let passed = h.must(pass_on("rook", Actor::Person));
    let [on, ready] = &passed.log[passed.log.len() - 2..] else {
        panic!("two events: {:?}", passed.log);
    };
    assert_eq!(
        on.structure,
        Structure::ItemPassedOn {
            item: ItemId(1),
            seat: agent("rook"),
            resets_at: Some(7_200_000),
        }
    );
    assert_eq!(
        on.text_field("files").map(|t| t.as_str()),
        Some("src/a.rs\nsrc/b.rs")
    );
    assert_eq!(
        on.text_field("words").map(|t| t.as_str()),
        Some("halfway through the parser")
    );
    assert_eq!(
        ready.structure,
        Structure::ItemReady {
            item: ItemId(1),
            by: Some(Actor::Person),
        }
    );
    assert_eq!(passed.state.items[&ItemId(1)].state, ItemState::Ready);
    assert_eq!(State::fold(&passed.log).unwrap(), passed.state);
}

#[test]
fn a_run_start_names_the_items_its_seat_holds() {
    let h = ["second", "third", "fourth"]
        .into_iter()
        .fold(with_phase_and_item(), |h, goal| {
            h.must(Command::ItemAdd {
                tag: crate::command::Tag::Open,
                goal: t(goal),
                checks: vec![CheckId("test".into())],
                depends_on: vec![],
                carries: vec![],
                reworks: Rework::Unstated,
                further: false,
                by: Actor::Person,
            })
        });
    let claim = |n, by| Command::Claim {
        item: ItemId(n),
        agent: agent(by),
    };
    // rook holds I-1, claimed, and I-2, done and not merged; I-3 is
    // another seat's, and I-4 nobody's.
    let h = h.must(claim(1, "rook"));
    let h = h.must(claim(2, "rook"));
    let h = h.must(Command::Done {
        item: ItemId(2),
        by: agent("rook"),
        evidence: vec![evidence(1)],
    });
    let h = h.must(claim(3, "heron"));
    let start = |seat| Command::RunStart {
        seat: agent(seat),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    };
    let holding = |h: &Harness| match &h.log.last().unwrap().structure {
        Structure::RunStarted { holding, .. } => holding.clone(),
        other => panic!("not a run's start: {other:?}"),
    };
    let h = h.must(start("rook"));
    assert_eq!(holding(&h), [ItemId(1), ItemId(2)]);
    let h = h.must(start("kite"));
    assert_eq!(holding(&h), [], "a seat that holds nothing lists none");
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_stop_with_use_records_one_run_used_naming_its_run_and_models() {
    let h = with_phase_and_item();
    let h = h.must(Command::RunStart {
        seat: agent("rook"),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    });
    let run = h.log.last().unwrap().seq;
    let usage = crate::primitives::RunUsage {
        partial: false,
        models: vec![
            crate::primitives::ModelTokens {
                input: 8,
                output: Some(744),
                ..Default::default()
            },
            crate::primitives::ModelTokens::default(),
            crate::primitives::ModelTokens::default(),
        ],
        turns: Some(6),
        messages: 3,
        tool_calls: 2,
        largest_prompt: Some(159_085),
        shares: vec![],
    };
    let before = h.log.len();
    let h = h.must(Command::RunStop {
        seat: agent("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: Some(crate::command::RunUsed::new(
            usage.clone(),
            [
                ModelName::Named(t("a-model")),
                ModelName::LeftOut,
                ModelName::NotGiven,
            ]
            .into_iter()
            .zip(usage.models.clone()),
        )),
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    });
    let written = &h.log[before..];
    assert_eq!(written.len(), 2, "the stop and one record of its use");
    assert!(matches!(written[0].structure, Structure::RunStopped { .. }));
    assert_eq!(
        written[1].structure,
        Structure::RunUsed {
            seat: agent("rook"),
            run,
            usage,
            left_out: vec![1],
        },
        "only the name the text checks refused is listed as left out"
    );
    let said = |field| written[1].text_field(field).map(|t| t.as_str().to_owned());
    assert_eq!(said("model.0").as_deref(), Some("a-model"));
    assert_eq!(said("model.1"), None);
    assert_eq!(said("model.2"), None);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_hold_is_recorded_once_as_it_begins_and_once_as_it_ends() {
    let rook = agent("rook");
    let start = |held_back_until| Command::RunStart {
        seat: agent("rook"),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until,
    };
    let stop = |held_back_until| Command::RunStop {
        seat: agent("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until,
        unreachable: false,
        usage_limit: None,
    };
    let written = |h: &Harness, before: usize| -> Vec<Structure> {
        h.log[before..]
            .iter()
            .map(|e| e.structure.clone())
            .collect()
    };
    let h = with_phase_and_item().must(start(None));
    let before = h.log.len();
    let h = h.must(stop(Some(9_000)));
    let began = h.log.last().unwrap().seq;
    assert!(matches!(
        written(&h, before).as_slice(),
        [
            Structure::RunStopped { .. },
            Structure::HoldBegan { seat, until: 9_000 },
        ] if *seat == rook
    ));
    assert_eq!(h.state.holding_back.get(&rook), Some(&began));
    // Started and stopped again while it holds back, as a seat is to
    // finish the item it has in hand: the hold that stands is not
    // recorded again, whatever the time its windows reset.
    let before = h.log.len();
    let h = h.must(start(Some(9_000))).must(stop(Some(9_500)));
    assert!(matches!(
        written(&h, before).as_slice(),
        [Structure::RunStarted { .. }, Structure::RunStopped { .. }]
    ));
    assert_eq!(h.state.holding_back.get(&rook), Some(&began));
    // Started again with nothing holding it: the hold ends with the start.
    let before = h.log.len();
    let h = h.must(start(None));
    assert!(matches!(
        written(&h, before).as_slice(),
        [
            Structure::RunStarted { .. },
            Structure::HoldEnded { seat },
        ] if *seat == rook
    ));
    assert!(h.state.holding_back.is_empty());
    // And a stop with nothing holding it, with no hold standing,
    // records nothing of a hold.
    let before = h.log.len();
    let h = h.must(stop(None));
    assert!(matches!(
        written(&h, before).as_slice(),
        [Structure::RunStopped { .. }]
    ));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_run_used_takes_its_models_tokens_from_the_names_beside_them() {
    let h = with_phase_and_item();
    let h = h.must(Command::RunStart {
        seat: agent("rook"),
        actor: Actor::Person,
        runner: t("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    });
    let tokens = |input| crate::primitives::ModelTokens {
        input,
        ..Default::default()
    };
    // The use given holds three models' tokens; the run's models are the
    // two pairs, and they replace them.
    let usage = crate::primitives::RunUsage {
        models: vec![tokens(1), tokens(2), tokens(3)],
        ..Default::default()
    };
    let used = crate::command::RunUsed::new(
        usage,
        [
            (ModelName::LeftOut, tokens(10)),
            (ModelName::Named(t("b-model")), tokens(20)),
        ],
    );
    let before = h.log.len();
    let h = h.must(Command::RunStop {
        seat: agent("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: Some(used),
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    });
    let recorded = &h.log[before + 1];
    let Structure::RunUsed {
        usage, left_out, ..
    } = &recorded.structure
    else {
        panic!("not a run's use: {:?}", recorded.structure)
    };
    assert_eq!(usage.models, [tokens(10), tokens(20)]);
    assert_eq!(*left_out, [0]);
    let said = |field| recorded.text_field(field).map(|t| t.as_str().to_owned());
    assert_eq!(said("model.0"), None);
    assert_eq!(said("model.1").as_deref(), Some("b-model"));
    assert_eq!(said("model.2"), None, "no name past the run's models");
}

#[test]
fn a_seat_has_in_hand_what_it_claimed_and_what_it_finished_until_the_merge() {
    let heron = agent("heron");
    let held = |kind| {
        let h = item_in(kind);
        h.state.in_hand(&heron).map(|i| i.id).collect::<Vec<_>>()
    };
    assert_eq!(held(ItemStateKind::Claimed), [ItemId(1)]);
    assert_eq!(held(ItemStateKind::Done), [ItemId(1)]);
    for kind in [
        ItemStateKind::Ready,
        ItemStateKind::Blocked,
        ItemStateKind::Merged,
        ItemStateKind::Superseded,
        ItemStateKind::Retired,
    ] {
        assert!(held(kind).is_empty(), "{kind:?}");
    }
    // Only its own.
    let h = item_in(ItemStateKind::Done);
    assert_eq!(h.state.in_hand(&agent("kite")).count(), 0);
}

/// A done item whose phase closed without its merge has no merge left
/// to be carried to, so its seat does not hold it: not once the phase
/// has closed, and not in the phase opened after it.
#[test]
fn a_done_item_of_a_closed_phase_is_not_in_hand() {
    let heron = agent("heron");
    let h = item_in(ItemStateKind::Done);
    assert_eq!(h.state.held_by(&heron), [ItemId(1)]);
    let h = h.must(Command::PhaseClose);
    assert!(h.state.held_by(&heron).is_empty(), "with no phase open");
    let h = h.must(Command::PhaseOpen {
        goal: t("next"),
        move_on: false,
        branch: None,
    });
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Done { .. }
    ));
    assert!(h.state.held_by(&heron).is_empty(), "in the phase after");
}

/// An item added to correct `reworked`'s work.
fn rework_of(reworked: ItemId) -> Command {
    Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("fix what it left"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Of(reworked),
        further: false,
        by: Actor::Person,
    }
}

#[test]
fn an_item_names_the_merged_work_it_reworks_and_is_not_held_back() {
    let h = item_in(ItemStateKind::Merged);
    let h = h.must(rework_of(ItemId(1)));
    let rework = *h.state.items.last().unwrap().0;
    assert_eq!(h.state.items[&rework].reworks, Some(ItemId(1)));
    assert!(h.state.items[&rework].depends_on.is_empty());
    assert_eq!(h.state.reworked_by(ItemId(1)), [rework]);
    assert!(
        h.state.ready().any(|i| i.id == rework),
        "a rework link holds nothing back"
    );
    assert_eq!(h.state.check_index(), Ok(()));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn reworking_an_item_that_has_not_merged_is_refused() {
    for kind in [
        ItemStateKind::Ready,
        ItemStateKind::Claimed,
        ItemStateKind::Done,
    ] {
        let h = item_in(kind);
        assert_eq!(
            h.answer(&rework_of(ItemId(1))),
            Err(Refusal::ReworksUnmerged(ItemId(1))),
            "{kind:?}"
        );
    }
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&rework_of(ItemId(9))),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
}

/// I-1 merged and I-2 ready, with three messages from an auditor: M-1 a
/// finding about I-1, M-2 a question about I-1, M-3 a finding about I-2.
fn findings_sent() -> Harness {
    [
        (MessageKind::Finding, 1),
        (MessageKind::Question, 1),
        (MessageKind::Finding, 2),
    ]
    .into_iter()
    .fold(item_in(ItemStateKind::Merged), |h, (kind, about)| {
        h.must(Command::MessageSend {
            from: Actor::Agent(agent("wren")),
            to: agent("heron"),
            kind,
            about: Some(ItemId(about)),
            body: t("what was seen"),
        })
    })
}

/// An item with `goal`, saying `reworks` of the work it corrects.
fn add_saying(goal: &str, reworks: Rework) -> Command {
    add_for(goal, reworks, false)
}

/// An item with `goal`, saying `reworks` of the work it corrects, and
/// with `further` whether it is meant as a further item for a finding
/// another item is already for.
fn add_for(goal: &str, reworks: Rework, further: bool) -> Command {
    Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t(goal),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks,
        further,
        by: Actor::Person,
    }
}

/// The event that added the last item of `h`.
fn last_added(h: &Harness) -> &Structure {
    &h.log.last().expect("an item was added").structure
}

/// A second item for a finding that an item is already for is refused,
/// citing that item; with `further` it is added and its event says so.
#[test]
fn a_second_item_for_a_finding_is_refused_unless_meant_as_a_further_one() {
    let h = findings_sent().must(add_saying("Fix what M-3 found.", Rework::Unstated));
    let first = *h.state.items.last().unwrap().0;
    assert_eq!(h.state.items[&first].findings, vec![MessageId(3)]);
    // M-2 is a question, so it is no finding the item is for.
    assert_eq!(
        h.answer(&add_saying("M-2 and M-3 again", Rework::Unstated)),
        Err(Refusal::FindingHasItem {
            message: MessageId(3),
            item: first
        })
    );
    let h = h.must(add_for("M-3, the part not done", Rework::Unstated, true));
    assert!(matches!(
        last_added(&h),
        Structure::ItemAdded {
            further: true,
            findings,
            ..
        } if *findings == vec![MessageId(3)]
    ));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// An add given `further` where no other item is for a finding it cites,
/// or where it cites no finding, needed no flag: it is applied, and its
/// event records no further item.
#[test]
fn a_further_item_is_recorded_only_where_another_item_is_for_the_finding() {
    let h = findings_sent();
    let alone = h.must(add_for("Fix what M-3 found.", Rework::Unstated, true));
    assert!(matches!(
        last_added(&alone),
        Structure::ItemAdded {
            further: false,
            findings,
            ..
        } if *findings == vec![MessageId(3)]
    ));
    let none = h.must(add_for("Tidy the docs.", Rework::Unstated, true));
    assert!(matches!(
        last_added(&none),
        Structure::ItemAdded {
            further: false,
            findings,
            ..
        } if findings.is_empty()
    ));
}

/// An item retired, or superseded, is set aside by the work: the
/// finding it was for may have a new item.
#[test]
fn a_finding_whose_only_item_is_retired_or_superseded_takes_another() {
    let h = findings_sent().must(add_saying("Fix what M-3 found.", Rework::Unstated));
    let first = *h.state.items.last().unwrap().0;
    let retired = h.must(Command::Retire {
        items: vec![first],
        reason: t("not needed"),
        kind: None,
        actor: Actor::Person,
    });
    let h2 = retired.must(add_saying("Fix what M-3 found.", Rework::Unstated));
    let second = *h2.state.items.last().unwrap().0;
    assert_eq!(h2.state.items[&second].findings, vec![MessageId(3)]);
    // A third, while the second stands, is refused for the second.
    assert_eq!(
        h2.answer(&add_saying("M-3", Rework::Unstated)),
        Err(Refusal::FindingHasItem {
            message: MessageId(3),
            item: second
        })
    );
    let replacement = h.must(add_for("Do M-3 another way", Rework::Unstated, true));
    let by = *replacement.state.items.last().unwrap().0;
    let superseded = replacement.must(Command::Supersede {
        item: first,
        by,
        actor: Actor::Person,
    });
    assert_eq!(
        superseded.answer(&add_saying("M-3 once more", Rework::Unstated)),
        Err(Refusal::FindingHasItem {
            message: MessageId(3),
            item: by
        })
    );
}

/// An item given --no-rework cites its findings only as examples: it is
/// added though another item is for one, and is for none of them, so it
/// refuses no later item.
#[test]
fn an_item_that_disclaims_a_rework_is_for_none_of_the_findings_it_cites() {
    let h = findings_sent().must(add_saying("Test what M-1 found.", Rework::Disclaimed));
    let example = *h.state.items.last().unwrap().0;
    assert_eq!(h.state.items[&example].findings, vec![]);
    assert!(matches!(
        last_added(&h),
        Structure::ItemAdded {
            further: false,
            findings,
            ..
        } if findings.is_empty()
    ));
    let h = h.must(add_saying("Fix what M-1 found.", Rework::Of(ItemId(1))));
    let fixing = *h.state.items.last().unwrap().0;
    assert_eq!(h.state.items[&fixing].findings, vec![MessageId(1)]);
    let h = h.must(add_saying("M-1 seen as an example", Rework::Disclaimed));
    assert_eq!(h.state.items.last().unwrap().1.findings, vec![]);
}

#[test]
fn an_item_naming_a_finding_about_merged_work_says_whether_it_reworks_it() {
    let h = findings_sent();
    assert_eq!(
        h.answer(&add_saying("Fix what M-1 found.", Rework::Unstated)),
        Err(Refusal::FindingNotReworked {
            message: MessageId(1),
            item: ItemId(1)
        })
    );
    // The first id the goal cites that is such a finding is the one given.
    assert_eq!(
        h.answer(&add_saying("M-2, M-3 and M-1", Rework::Unstated)),
        Err(Refusal::FindingNotReworked {
            message: MessageId(1),
            item: ItemId(1)
        })
    );
    let h = h.must(add_saying("Fix what M-1 found.", Rework::Of(ItemId(1))));
    let reworking = *h.state.items.last().unwrap().0;
    assert_eq!(h.state.items[&reworking].reworks, Some(ItemId(1)));
    let h = h.must(add_saying("Test what M-1 found.", Rework::Disclaimed));
    let disclaiming = *h.state.items.last().unwrap().0;
    assert_ne!(disclaiming, reworking);
    assert_eq!(h.state.items[&disclaiming].reworks, None);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// The first spot-check pick of P-1, of one place.
fn first_spot_pick() -> Command {
    Command::SpotPick {
        by: agent("wren"),
        phase: PhaseId(1),
        previous: None,
        tip: CommitHash("abc".into()),
        places: t("1. a place"),
        count: 1,
    }
}

/// A spot finding at place 1 of the pick `pick`, saying `goal`, about
/// `about`.
fn spot_finding(pick: u64, about: Option<ItemId>, goal: &str) -> Command {
    Command::SpotFinding {
        by: agent("wren"),
        phase: PhaseId(1),
        pick,
        place: 1,
        about,
        goal: t(goal),
        checks: vec![],
    }
}

#[test]
fn a_spot_finding_citing_a_finding_about_merged_work_reworks_only_what_it_is_about() {
    // ris audit --pick has no --reworks or --no-rework, so the rule an
    // item add keeps cannot refuse it: it reworks the item --about cites
    // where that has merged, and otherwise nothing.
    let h = findings_sent();
    let h = h.must(first_spot_pick());
    let pick = h.log.last().unwrap().seq;
    let h = [
        (None, None),
        (Some(ItemId(2)), None),
        (Some(ItemId(1)), Some(ItemId(1))),
    ]
    .into_iter()
    .fold(h, |h, (about, reworks)| {
        let h = h.must(spot_finding(pick, about, "Read again what M-1 found."));
        let added = *h.state.items.last().unwrap().0;
        assert_eq!(h.state.items[&added].reworks, reworks, "{about:?}");
        h
    });
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// A leap into the code of P-1 by `by`, of one place.
fn leap(by: Actor) -> Command {
    Command::LeapDraw {
        by,
        phase: PhaseId(1),
        tip: CommitHash("abc".into()),
        places: t("1. a place"),
        count: 1,
    }
}

/// The person's answer at place 1 of the leap `draw`, about `about`.
fn leap_answer(by: Actor, draw: u64, about: Option<ItemId>) -> Command {
    Command::LeapAnswer {
        by,
        phase: PhaseId(1),
        draw,
        place: 1,
        about,
        goal: t("The function reads its input twice."),
        checks: vec![],
    }
}

#[test]
fn a_leap_and_its_answer_are_the_persons_alone() {
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&leap(Actor::Agent(agent("wren")))),
        Err(Refusal::LeapIsForThePerson)
    );
    let h = h.must(leap(Actor::Person));
    let draw = h.log.last().unwrap().seq;
    assert_eq!(h.state.leaps[&PhaseId(1)], vec![draw]);
    assert!(h.state.is_leap(PhaseId(1), draw));
    assert!(!h.state.is_leap(PhaseId(2), draw));
    assert!(!h.state.is_leap(PhaseId(1), draw + 1));
    assert_eq!(
        h.answer(&leap_answer(Actor::Agent(agent("wren")), draw, None)),
        Err(Refusal::LeapIsForThePerson)
    );
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_leap_answer_names_a_leap_of_the_open_phase() {
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&leap_answer(Actor::Person, 1, None)),
        Err(Refusal::NotALeap(1))
    );
    let h = h.must(leap(Actor::Person));
    let draw = h.log.last().unwrap().seq;
    let elsewhere = Command::LeapAnswer {
        by: Actor::Person,
        phase: PhaseId(2),
        draw,
        place: 1,
        about: None,
        goal: t("The function reads its input twice."),
        checks: vec![],
    };
    assert_eq!(
        h.answer(&elsewhere),
        Err(Refusal::LeapPhaseChanged(PhaseId(2)))
    );
}

/// That nothing is wrong at a place is the person's to say, of a leap
/// of the open phase; it is recorded for the place and adds no item.
#[test]
fn nothing_wrong_at_a_place_of_a_leap_is_recorded_and_adds_no_item() {
    let nothing = |by, phase, draw| Command::LeapNothingWrong {
        by,
        phase,
        draw,
        place: 1,
    };
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&nothing(Actor::Person, PhaseId(1), 1)),
        Err(Refusal::NotALeap(1))
    );
    let h = h.must(leap(Actor::Person));
    let draw = h.log.last().unwrap().seq;
    assert_eq!(
        h.answer(&nothing(Actor::Agent(agent("wren")), PhaseId(1), draw)),
        Err(Refusal::LeapIsForThePerson)
    );
    assert_eq!(
        h.answer(&nothing(Actor::Person, PhaseId(2), draw)),
        Err(Refusal::LeapPhaseChanged(PhaseId(2)))
    );
    let items = h.state.items.size();
    let h = h.must(nothing(Actor::Person, PhaseId(1), draw));
    assert_eq!(
        h.log.last().unwrap().structure,
        Structure::LeapNothingWrong {
            phase: PhaseId(1),
            draw,
            place: 1,
        }
    );
    assert_eq!(h.state.items.size(), items);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_leap_answer_adds_its_item_where_a_spot_finding_would() {
    // About no item, the backlog; about a phase item, the phase, and a
    // rework of it where it has merged; each recorded as the leap's.
    let h = findings_sent().must(leap(Actor::Person));
    let draw = h.log.last().unwrap().seq;
    let h = [
        (None, None, None),
        (Some(ItemId(2)), Some(PhaseId(1)), None),
        (Some(ItemId(1)), Some(PhaseId(1)), Some(ItemId(1))),
    ]
    .into_iter()
    .fold(h, |h, (about, phase, reworks)| {
        let h = h.must(leap_answer(Actor::Person, draw, about));
        let added = *h.state.items.last().unwrap().0;
        assert_eq!(h.state.items[&added].phase, phase, "{about:?}");
        assert_eq!(h.state.items[&added].reworks, reworks, "{about:?}");
        assert_eq!(
            h.log.last().unwrap().structure,
            Structure::LeapFinding {
                phase: PhaseId(1),
                draw,
                place: 1,
                item: added,
                about,
            }
        );
        h
    });
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn an_item_naming_no_finding_about_merged_work_is_added_as_before() {
    [
        "a question about merged work: M-2",
        "a finding about work not merged: M-3",
        "a message the log does not hold: M-9",
        "the input form of a finding's id, m1",
        "Fix: a finding, with no id",
    ]
    .into_iter()
    .fold(findings_sent(), |h, goal| {
        let h = h.must(add_saying(goal, Rework::Unstated));
        let added = *h.state.items.last().unwrap().0;
        assert_eq!(h.state.items[&added].reworks, None, "{goal}");
        h
    });
}

#[test]
fn an_item_added_before_reworks_existed_loads_and_is_stored_as_written() {
    // The stored form is what the chain hashes: an event without the key
    // loads with none and serialises as it was written.
    let before = r#"{"event":"item_added","item":"I-1","phase":"P-1","checks":[],"depends_on":[]}"#;
    let s: Structure = serde_json::from_str(before).unwrap();
    assert!(matches!(
        s,
        Structure::ItemAdded {
            reworks: None,
            by: None,
            ..
        }
    ));
    assert_eq!(serde_json::to_string(&s).unwrap(), before);
    let with = Structure::ItemAdded {
        item: ItemId(2),
        phase: None,
        checks: vec![],
        depends_on: vec![],
        reworks: Some(ItemId(1)),
        by: Some(Actor::Agent(agent("heron"))),
        findings: vec![],
        further: false,
    };
    let stored = serde_json::to_value(&with).unwrap();
    assert_eq!(stored["reworks"], "I-1");
    assert_eq!(stored["depends_on"], serde_json::json!([]));
    assert_eq!(
        stored["by"],
        serde_json::json!({"kind": "agent", "seat": "heron"})
    );
}

/// An item records who added it, the person or a seat, and one added by
/// an event written before that was recorded has no one.
#[test]
fn an_item_records_who_added_it() {
    let h = with_phase_and_item().must(Command::ItemAdd {
        tag: Tag::Open,
        goal: t("added by a seat"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Agent(agent("heron")),
    });
    let added_by: Vec<Option<Actor>> = h.state.items.values().map(|i| i.added_by.clone()).collect();
    assert_eq!(
        added_by,
        vec![Some(Actor::Person), Some(Actor::Agent(agent("heron")))]
    );
    // The same log with I-1's event as one written before `by` existed.
    let older = r#"{"event":"item_added","item":"I-1","phase":"P-1","checks":[],"depends_on":[]}"#;
    let log: Vec<Event> = h
        .log
        .iter()
        .map(|e| match e.structure {
            Structure::ItemAdded {
                item: ItemId(1), ..
            } => Event {
                structure: serde_json::from_str(older).unwrap(),
                ..e.clone()
            },
            _ => e.clone(),
        })
        .collect();
    assert_eq!(State::fold(&log).unwrap().items[&ItemId(1)].added_by, None);
}

#[test]
fn a_runs_use_with_no_shares_is_stored_as_before_shares_existed() {
    // The stored form is what the chain hashes, so a record of use
    // written before shares existed must serialise as it was written.
    let before = r#"{"partial":false,"models":[],"turns":null,"messages":1,"tool_calls":0,"largest_prompt":null}"#;
    let usage: crate::primitives::RunUsage = serde_json::from_str(before).unwrap();
    assert!(usage.shares.is_empty());
    assert_eq!(serde_json::to_string(&usage).unwrap(), before);
    let shared = crate::primitives::RunUsage {
        shares: vec![crate::primitives::Share {
            to: crate::primitives::ShareTo::Shared(vec![ItemId(1), ItemId(2)]),
            models: vec![],
        }],
        ..usage
    };
    let stored = serde_json::to_value(&shared).unwrap();
    assert_eq!(
        stored["shares"],
        serde_json::json!([{"to": {"shared": ["I-1", "I-2"]}, "models": []}])
    );
}

#[test]
fn a_run_used_event_with_no_name_left_out_serialises_as_before() {
    // An event written before left_out existed must serialise as it was
    // written, so its hash holds.
    let before = r#"{"event":"run_used","seat":"rook","run":4,"usage":{"partial":false,"models":[],"turns":null,"messages":1,"tool_calls":0,"largest_prompt":null}}"#;
    let event: Structure = serde_json::from_str(before).unwrap();
    assert!(matches!(&event, Structure::RunUsed { left_out, .. } if left_out.is_empty()));
    assert_eq!(serde_json::to_string(&event).unwrap(), before);
    let Structure::RunUsed {
        seat, run, usage, ..
    } = event
    else {
        unreachable!()
    };
    let refused = Structure::RunUsed {
        seat,
        run,
        usage,
        left_out: vec![0],
    };
    assert_eq!(
        serde_json::to_value(&refused).unwrap()["left_out"],
        serde_json::json!([0])
    );
}

#[test]
fn dependencies_must_merge_before_a_claim() {
    let h = with_phase_and_item();
    let h = h.must(Command::ItemAdd {
        tag: crate::command::Tag::Open,
        goal: t("second"),
        checks: vec![],
        depends_on: vec![ItemId(1)],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    assert_eq!(h.state.ready().count(), 1);
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(2),
            agent: agent("wren")
        }),
        Err(Refusal::DependenciesOpen {
            item: ItemId(2),
            waiting_on: vec![ItemId(1)]
        })
    );
    let h = h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("heron"),
    });
    let h = h.must(Command::Done {
        item: ItemId(1),
        by: agent("heron"),
        evidence: vec![evidence(1)],
    });
    let h = h.must(Command::Merge {
        item: ItemId(1),
        commit: CommitHash("abc".into()),
        lines: None,
    });
    h.must(Command::Claim {
        item: ItemId(2),
        agent: agent("wren"),
    });
}

#[test]
fn phases_follow_their_table() {
    let h = Harness::new();
    assert_eq!(h.answer(&Command::PhaseClose), Err(Refusal::NoOpenPhase));
    let h = h.must(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    assert_eq!(
        h.answer(&Command::PhaseOpen {
            goal: t("two"),
            move_on: false,
            branch: None,
        }),
        Err(Refusal::PhaseAlreadyOpen)
    );
    let head_before_close = h.state.head;
    let h = h.must(Command::PhaseClose);
    let PhaseState::Closed { report } = h.state.phases[&PhaseId(1)].state else {
        panic!("phase should be closed");
    };
    assert_eq!(report, report_hash(&Hash::ZERO, &head_before_close));
    assert_eq!(h.state.last_report, report);
    let h = h.must(Command::PhaseOpen {
        goal: t("two"),
        move_on: false,
        branch: None,
    });
    assert_eq!(h.state.open_phase().unwrap().id, PhaseId(2));
    assert!(
        transitions::lookup(
            transitions::PHASE,
            PhaseStateKind::Open,
            CommandKind::PhaseOpen
        )
        .is_none()
    );
}

/// A review is the person's, of the open phase, at a tip; it stands
/// until one of the phase's items merges, and a later review replaces
/// it.
#[test]
fn a_review_stands_until_the_phase_merges_again() {
    let review = |by: Actor, tip: &str| Command::PhaseReview {
        by,
        tip: Some(CommitHash(tip.into())),
    };
    let h = Harness::new();
    assert_eq!(
        h.answer(&review(Actor::Person, "a1")),
        Err(Refusal::NoOpenPhase)
    );
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&review(Actor::Agent(agent("heron")), "a1")),
        Err(Refusal::ReviewIsForThePerson)
    );
    let h = h.must(review(Actor::Person, "a1"));
    let r = &h.state.reviews[&PhaseId(1)];
    assert_eq!(r.tip, Some(CommitHash("a1".into())));
    assert!(matches!(
        h.log.last().unwrap().structure,
        Structure::PhaseReviewed {
            phase: PhaseId(1),
            ..
        }
    ));
    assert_eq!(r.at, h.state.len);
    // Reviewed again, the later one stands.
    let h = h.must(review(Actor::Person, "b2"));
    assert_eq!(
        h.state.reviews[&PhaseId(1)].tip,
        Some(CommitHash("b2".into()))
    );
    // A merge moves the phase on: the review no longer covers it.
    let h = h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("heron"),
    });
    let h = h.must(Command::Done {
        item: ItemId(1),
        by: agent("heron"),
        evidence: vec![evidence(1)],
    });
    assert!(h.state.reviews.contains_key(&PhaseId(1)));
    let h = h.must(Command::Merge {
        item: ItemId(1),
        commit: CommitHash("c3".into()),
        lines: None,
    });
    assert!(!h.state.reviews.contains_key(&PhaseId(1)));
    // The fold gives the same from the log alone.
    assert_eq!(State::fold(&h.log).unwrap().reviews, h.state.reviews);
}

fn add(tag: Tag) -> Command {
    Command::ItemAdd {
        tag,
        goal: t("planned"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    }
}

fn tag(item: u32, phase: Option<u32>, actor: Actor) -> Command {
    Command::Tag {
        item: ItemId(item),
        phase: phase.map(PhaseId),
        actor,
    }
}

fn phases(h: &Harness, item: u32) -> (Option<PhaseId>, Option<PhaseId>) {
    let i = &h.state.items[&ItemId(item)];
    (i.phase, i.added_in)
}

#[test]
fn an_item_is_added_with_no_phase_open_and_has_none() {
    // Before any phase, and between two.
    let h = Harness::new();
    let h = h.must(add(Tag::Open));
    assert_eq!(phases(&h, 1), (None, None));
    assert!(matches!(
        h.log.last().unwrap().structure,
        Structure::ItemAdded { phase: None, .. }
    ));
    let h = h.must(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let h = h.must(Command::PhaseClose);
    let h = h.must(add(Tag::Open));
    assert_eq!(phases(&h, 2), (None, None));
    // Neither is in the phase that opens next: nothing tagged them.
    let h = h.must(Command::PhaseOpen {
        goal: t("two"),
        move_on: false,
        branch: None,
    });
    assert_eq!(phases(&h, 1), (None, None));
    assert_eq!(
        h.answer(&Command::Claim {
            item: ItemId(1),
            agent: agent("heron"),
        }),
        Err(Refusal::NotInOpenPhase {
            item: ItemId(1),
            phase: None,
        })
    );
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn an_item_is_added_tagged_for_the_open_phase_a_later_one_or_none() {
    let h = Harness::new();
    let h = h.must(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    let h = h.must(Command::PhaseClose);
    let h = h.must(Command::PhaseOpen {
        goal: t("two"),
        move_on: false,
        branch: None,
    });
    // Where it was added is the open phase, whatever the tag.
    let h = h.must(add(Tag::Phase(PhaseId(2))));
    assert_eq!(phases(&h, 1), (Some(PhaseId(2)), Some(PhaseId(2))));
    let h = h.must(add(Tag::Phase(PhaseId(4))));
    assert_eq!(phases(&h, 2), (Some(PhaseId(4)), Some(PhaseId(2))));
    let h = h.must(add(Tag::None));
    assert_eq!(phases(&h, 3), (None, Some(PhaseId(2))));
    // A closed phase takes no more items.
    assert_eq!(
        h.answer(&add(Tag::Phase(PhaseId(1)))),
        Err(Refusal::PhaseIsClosed(PhaseId(1)))
    );
    // With none open, the phase that was open last is closed too.
    let h = h.must(Command::PhaseClose);
    assert_eq!(
        h.answer(&add(Tag::Phase(PhaseId(2)))),
        Err(Refusal::PhaseIsClosed(PhaseId(2)))
    );
    let h = h.must(add(Tag::Phase(PhaseId(3))));
    assert_eq!(phases(&h, 4), (Some(PhaseId(3)), None));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn an_unstarted_item_is_tagged_and_the_open_phase_is_the_persons() {
    let h = with_phase_and_item();
    let seat = || Actor::Agent(agent("kestrel"));
    let h = h.must(add(Tag::None));
    // Into the open phase, or out of it: the person's only.
    assert_eq!(
        h.answer(&tag(1, Some(2), seat())),
        Err(Refusal::ScopeIsForThePerson(ItemId(1)))
    );
    assert_eq!(
        h.answer(&tag(2, Some(1), seat())),
        Err(Refusal::ScopeIsForThePerson(ItemId(2)))
    );
    // Between a later phase and none, a seat may.
    let h = h.must(tag(2, Some(3), seat()));
    assert_eq!(phases(&h, 2), (Some(PhaseId(3)), Some(PhaseId(1))));
    assert_eq!(
        h.answer(&tag(2, Some(3), seat())),
        Err(Refusal::AlreadyTagged {
            item: ItemId(2),
            phase: Some(PhaseId(3)),
        })
    );
    let h = h.must(tag(2, None, seat()));
    assert_eq!(
        h.answer(&tag(2, None, Actor::Person)),
        Err(Refusal::AlreadyTagged {
            item: ItemId(2),
            phase: None,
        })
    );
    let h = h.must(tag(1, Some(2), Actor::Person));
    let h = h.must(tag(1, Some(1), Actor::Person));
    assert_eq!(
        h.answer(&tag(9, None, Actor::Person)),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
    // Started work keeps its tag.
    let h = h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("heron"),
    });
    assert!(matches!(
        h.answer(&tag(1, None, Actor::Person)),
        Err(Refusal::IllegalItemTransition {
            state: "claimed",
            ..
        })
    ));
    // With no phase open, a seat tags for the next one.
    let h = h.must(Command::PhaseClose);
    assert_eq!(
        h.answer(&tag(2, Some(1), Actor::Person)),
        Err(Refusal::PhaseIsClosed(PhaseId(1)))
    );
    let h = h.must(tag(2, Some(2), seat()));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_phase_opens_with_the_items_tagged_for_it_or_moves_their_tags_on() {
    let plan = || {
        Harness::new()
            .must(add(Tag::Phase(PhaseId(1))))
            .must(add(Tag::Phase(PhaseId(2))))
            .must(add(Tag::None))
    };
    let h = plan();
    let before = h.log.len();
    let h = h.must(Command::PhaseOpen {
        goal: t("one"),
        move_on: false,
        branch: None,
    });
    // Opening writes nothing about the items: the tag already says it.
    assert_eq!(h.log.len(), before + 1);
    assert_eq!(phases(&h, 1).0, Some(PhaseId(1)));
    let h = h.must(Command::Claim {
        item: ItemId(1),
        agent: agent("heron"),
    });
    assert!(
        h.answer(&Command::Claim {
            item: ItemId(2),
            agent: agent("wren")
        })
        .is_err()
    );

    let h = plan();
    let h = h.must(Command::PhaseOpen {
        goal: t("one"),
        move_on: true,
        branch: None,
    });
    // I-1 moved on beside I-2; the untagged item is not touched.
    assert_eq!(phases(&h, 1).0, Some(PhaseId(2)));
    assert_eq!(phases(&h, 2).0, Some(PhaseId(2)));
    assert_eq!(phases(&h, 3).0, None);
    assert_eq!(h.state.tagged(PhaseId(1)).count(), 0);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn closing_a_phase_clears_the_tag_of_what_has_not_merged() {
    let h = item_in(ItemStateKind::Merged);
    // I-1 merged; I-2 is ready; I-3 is tagged for a later phase.
    let h = h.must(add(Tag::Phase(PhaseId(3))));
    let head_before_close = h.state.head;
    let h = h.must(Command::PhaseClose);
    assert_eq!(phases(&h, 1), (Some(PhaseId(1)), Some(PhaseId(1))));
    assert_eq!(phases(&h, 2), (None, Some(PhaseId(1))));
    assert_eq!(phases(&h, 3), (Some(PhaseId(3)), Some(PhaseId(1))));
    // The report is taken over the head before the close, and the
    // close comes before the events that clear the tags.
    let PhaseState::Closed { report } = h.state.phases[&PhaseId(1)].state else {
        panic!("phase should be closed");
    };
    assert_eq!(report, report_hash(&Hash::ZERO, &head_before_close));
    let tail: Vec<&Structure> = h.log.iter().rev().take(2).map(|e| &e.structure).collect();
    assert!(matches!(
        tail[..],
        [
            Structure::ItemScoped {
                item: ItemId(2),
                phase: None,
                by: None,
            },
            Structure::PhaseClosed { .. }
        ]
    ));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// A substantive decision still open does not hold the close: the phase
/// closes with the item set aside on it, which keeps waiting, with no
/// phase, and the decision stays in the person's queue.
#[test]
fn a_phase_closes_holding_an_item_set_aside_on_an_open_decision() {
    let closed = item_in(ItemStateKind::Blocked)
        .after(&Command::PhaseClose)
        .unwrap();
    assert!(matches!(
        closed.state.phases[&PhaseId(1)].state,
        PhaseState::Closed { .. }
    ));
    assert_eq!(
        closed.state.items[&ItemId(1)].state,
        ItemState::Blocked {
            on: vec![Blocker::Decision(DecisionId(1))]
        }
    );
    assert_eq!(phases(&closed, 1), (None, Some(PhaseId(1))));
    assert_eq!(
        closed.state.decisions[&DecisionId(1)].state,
        DecisionState::Open
    );
    assert_eq!(State::fold(&closed.log).unwrap(), closed.state);
}

#[test]
fn the_report_hash_follows_the_log_not_the_rendering() {
    let h = item_in(ItemStateKind::Claimed);
    let before = report_hash(&Hash::ZERO, &h.state.head);
    // The same log head gives the same hash however it is rendered.
    assert_eq!(before, report_hash(&Hash::ZERO, &h.state.head));
    // One more event changes it.
    let h = h.must(item_command(CommandKind::RaiseMechanical).unwrap());
    let after = report_hash(&Hash::ZERO, &h.state.head);
    assert_ne!(before, after);
    // Removing text from the log does not: the head is unchanged.
    let stripped: Vec<Event> = h.log.iter().cloned().map(Event::redacted).collect();
    assert_eq!(State::fold(&stripped).unwrap().head, h.state.head);
    // Chained: the previous report feeds the next.
    assert_ne!(report_hash(&before, &h.state.head), after);
}

#[test]
fn messages_go_to_another_agent() {
    let h = with_phase_and_item();
    let send = |from: Actor, to: &str| Command::MessageSend {
        from,
        to: agent(to),
        kind: MessageKind::Question,
        about: Some(ItemId(1)),
        body: t("is the interface settled?"),
    };
    assert_eq!(
        h.answer(&send(Actor::Agent(agent("heron")), "heron")),
        Err(Refusal::MessageToSelf)
    );
    let h = h.must(send(Actor::Agent(agent("wren")), "heron"));
    let h = h.must(send(Actor::Person, "heron"));
    assert_eq!(h.state.messages.len(), 2);
}

#[test]
fn a_spot_check_is_recorded_only_once_its_places_are_picked() {
    let review = Command::RecordReview {
        by: agent("wren"),
        kind: ReviewKind::SpotCheck,
        tip: None,
        raised: vec![],
    };
    let h = with_phase_and_item();
    assert_eq!(h.after(&review).err(), Some(Refusal::SpotPickChanged));
    let picked = h.after(&first_spot_pick()).ok().unwrap();
    assert_eq!(picked.after(&review).err(), None);
}

#[test]
fn a_review_of_a_kind_is_recorded_for_the_open_phase_and_stays_after_a_merge() {
    let record = |kind, tip: &str| Command::RecordReview {
        by: agent("wren"),
        kind,
        tip: Some(CommitHash(tip.into())),
        raised: vec![],
    };
    let h = Harness::new();
    assert_eq!(
        h.answer(&record(ReviewKind::Code, "a1")),
        Err(Refusal::NoOpenPhase)
    );

    let h = with_phase_and_item();
    assert_eq!(h.state.reviews_missing(PhaseId(1)), ReviewKind::ALL);
    let h = h.must(record(ReviewKind::Code, "a1"));
    let h = h.must(record(ReviewKind::Security, "a1"));
    assert_eq!(
        h.state.reviews_missing(PhaseId(1)),
        vec![ReviewKind::Simplify]
    );
    // Recorded again, the later record stands beside the earlier and is
    // the one read.
    let h = h.must(record(ReviewKind::Code, "b2"));
    assert_eq!(h.state.kind_reviews[&PhaseId(1)].len(), 3);
    let latest = h.state.kind_review(PhaseId(1), ReviewKind::Code).unwrap();
    assert_eq!(latest.tip, Some(CommitHash("b2".into())));
    assert_eq!(latest.seat, agent("wren"));

    // The items a review raised are listed with it, and must exist.
    let raising = |item| Command::RecordReview {
        by: agent("wren"),
        kind: ReviewKind::Simplify,
        tip: None,
        raised: vec![ItemId(item)],
    };
    assert_eq!(
        h.answer(&raising(99)),
        Err(Refusal::UnknownItem(ItemId(99)))
    );
    let h = h.must(raising(1));
    let simplify = h.state.kind_review(PhaseId(1), ReviewKind::Simplify);
    assert_eq!(simplify.unwrap().raised, vec![ItemId(1)]);
    assert!(h.state.reviews_missing(PhaseId(1)).is_empty());

    // A paused seat records nothing.
    let h = h.must(Command::Pause {
        seats: vec![agent("wren")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    assert_eq!(
        h.answer(&record(ReviewKind::Simplify, "b2")),
        Err(Refusal::SeatPaused(agent("wren")))
    );
}

#[test]
fn the_kinds_a_close_goes_without_are_recorded_before_it() {
    let h = Harness::new();
    let skip = || Command::SkipReviews {
        kinds: vec![ReviewKind::Simplify, ReviewKind::Security],
    };
    assert_eq!(h.answer(&skip()), Err(Refusal::NoOpenPhase));

    let h = with_phase_and_item();
    let h = h.must(skip());
    assert_eq!(
        h.state.skipped_reviews[&PhaseId(1)],
        vec![ReviewKind::Simplify, ReviewKind::Security]
    );
    // A skip is not a review: the kinds are still missing.
    assert_eq!(h.state.reviews_missing(PhaseId(1)), ReviewKind::ALL);
}

#[test]
fn a_risk_judgement_is_recorded_against_the_open_phase() {
    let judge = |level| Command::JudgeRisk {
        by: agent("wren"),
        level,
        path: t("src/store.rs"),
        why: t("writes the store with no lock"),
    };
    // With no phase open there is no change set to judge.
    let h = Harness::new();
    assert_eq!(h.answer(&judge(RiskLevel::High)), Err(Refusal::NoOpenPhase));

    let h = with_phase_and_item();
    let h = h.must(judge(RiskLevel::Medium));
    let h = h.must(judge(RiskLevel::High));
    // Both are kept, oldest first; which stands for a path is the
    // reader's to say, since the path is text the fold does not read.
    let seqs = h.state.risks[&PhaseId(1)].clone();
    assert_eq!(seqs.len(), 2);
    let last = h.log.iter().find(|e| e.seq == seqs[1]).unwrap();
    assert_eq!(
        last.structure,
        Structure::RiskJudged {
            phase: PhaseId(1),
            seat: agent("wren"),
            level: RiskLevel::High,
        }
    );
    assert_eq!(last.text_field("path").unwrap().as_str(), "src/store.rs");
    assert_eq!(State::fold(&h.log).unwrap(), h.state);

    // A paused seat records none.
    let h = h.must(Command::Pause {
        seats: vec![agent("wren")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    assert_eq!(
        h.answer(&judge(RiskLevel::Low)),
        Err(Refusal::SeatPaused(agent("wren")))
    );
    assert!(RiskLevel::High > RiskLevel::Medium && RiskLevel::Medium > RiskLevel::Low);
}

#[test]
fn fold_of_the_log_equals_the_live_state_and_ignores_text() {
    let h = item_in(ItemStateKind::Merged);
    let h = h.must(Command::PhaseClose);
    let replayed = State::fold(&h.log).unwrap();
    assert_eq!(replayed, h.state);
    let stripped: Vec<Event> = h.log.iter().cloned().map(Event::redacted).collect();
    assert_eq!(State::fold(&stripped).unwrap(), h.state);
    assert!(crate::event::verify(&h.log).is_ok());
    assert_eq!(
        crate::event::verify(&stripped).unwrap().missing_text.len(),
        h.log.len()
    );
}

// ---- follow-ups ----

/// A substantive decision raised by heron, about `about` or no item.
fn substantive(about: Option<ItemId>) -> Command {
    Command::DecisionRaise {
        by: Actor::Agent(agent("heron")),
        about,
        class: DecisionClass::Substantive,
        question: t("which way?"),
        options: vec![t("this way"), t("that way")],
        recommended: 0,
        rationale: t(""),
    }
}

fn take(decision: u32, chosen: Choice) -> Command {
    Command::Decide {
        decision: DecisionId(decision),
        by: Actor::Person,
        chosen,
        rationale: t("as the person sees it"),
    }
}

fn queue(h: &Harness) -> Vec<DecisionId> {
    h.state.follow_ups().iter().map(|d| d.id).collect()
}

fn record(decision: u32, by: Actor, items: &[u32], why: Option<&str>) -> Command {
    Command::FollowUpRecord {
        decision: DecisionId(decision),
        by,
        items: items.iter().map(|n| ItemId(*n)).collect(),
        why: why.map(t),
    }
}

/// The harness gives each event of a command a salt of its own, in
/// turn, whichever way the command is applied: `must`, `tried` and
/// `answer` are each written with `after`.
#[test]
fn the_harness_gives_each_event_of_one_command_the_next_salt() {
    let before = with_phase_and_item()
        .after(&substantive(None))
        .expect("a decision is raised");
    let taken = before
        .after(&take(1, Choice::Option(0)))
        .expect("the decision is taken");
    let salts: Vec<Option<Salt>> = taken.log[before.log.len()..]
        .iter()
        .map(|e| e.salt)
        .collect();
    assert!(salts.len() > 1, "taking a decision is several events");
    assert_eq!(
        salts,
        (before.log.len() + 1..=taken.log.len())
            .map(|seq| Some(salt_at(seq as u64)))
            .collect::<Vec<_>>()
    );
    assert!(
        salts.iter().map(|s| s.map(|s| s.0)).all_unique(),
        "each event of the command has a salt of its own"
    );
    assert_eq!(taken.state.head, taken.log.last().unwrap().hash);
    assert_eq!(before.log, taken.log[..before.log.len()]);
}

#[test]
fn an_item_added_for_a_decision_carries_it_and_is_shown_under_it() {
    // I-1 is blocked on D-1.
    let h = item_in(ItemStateKind::Blocked);
    let h = h.must(Command::ItemAdd {
        tag: Tag::Open,
        goal: t("carry it out"),
        checks: vec![],
        depends_on: vec![],
        carries: vec![DecisionId(1), DecisionId(1)],
        reworks: Rework::Unstated,
        further: false,
        by: Actor::Person,
    });
    assert_eq!(h.state.items[&ItemId(3)].carries, vec![DecisionId(1)]);
    assert_eq!(h.state.carried_by(DecisionId(1)), &[ItemId(3)]);
    assert_eq!(
        h.answer(&Command::ItemAdd {
            tag: Tag::Open,
            goal: t("for nothing"),
            checks: vec![],
            depends_on: vec![],
            carries: vec![DecisionId(9)],
            reworks: Rework::Unstated,
            further: false,
            by: Actor::Person,
        }),
        Err(Refusal::UnknownDecision(DecisionId(9)))
    );
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_decision_about_a_waiting_item_answered_by_an_option_is_carried_by_it() {
    let h = item_in(ItemStateKind::Blocked);
    let h = h.must(take(1, Choice::Option(1)));
    assert!(queue(&h).is_empty());
    assert_eq!(
        h.state.decisions[&DecisionId(1)].follow_up,
        FollowUp::Done {
            by: Actor::Person,
            items: vec![ItemId(1)],
            at: h.state.len - 1,
        }
    );
    assert_eq!(h.state.carried_by(DecisionId(1)), &[ItemId(1)]);
    assert_eq!(h.state.items[&ItemId(1)].carries, vec![DecisionId(1)]);
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn a_decision_with_no_item_in_the_work_or_answered_outside_its_options_is_queued() {
    // About no item.
    let h = with_phase_and_item();
    let h = h.must(substantive(None));
    let h = h.must(take(1, Choice::Option(0)));
    assert_eq!(queue(&h), vec![DecisionId(1)]);

    // About a waiting item, answered in the person's own words.
    let h = item_in(ItemStateKind::Blocked);
    let h = h.must(take(1, Choice::Other(t("neither way"))));
    assert_eq!(queue(&h), vec![DecisionId(1)]);
    assert!(h.state.carried_by(DecisionId(1)).is_empty());

    // About an item the person retired while it waited.
    let h = item_in(ItemStateKind::Blocked);
    let h = h.must(retire(&[1], Actor::Person));
    let h = h.must(take(1, Choice::Option(0)));
    assert_eq!(queue(&h), vec![DecisionId(1)]);

    // About a merged item. The log cannot take a decision about an
    // item that merged while it was open, so the deciding function is
    // called on a state that has one.
    let h = item_in(ItemStateKind::Merged);
    let h = h.must(substantive(None));
    let about_merged = crate::primitives::Decision {
        about: Some(ItemId(1)),
        ..h.state.decisions[&DecisionId(1)].clone()
    };
    let state = State {
        decisions: h.state.decisions.insert(DecisionId(1), about_merged),
        ..h.state
    };
    assert_eq!(
        follow_up_on_taking(&state, DecisionId(1), &Actor::Person, true).structure,
        Structure::FollowUpQueued {
            decision: DecisionId(1)
        }
    );
}

#[test]
fn the_queue_is_oldest_taken_first() {
    let h = with_phase_and_item();
    let h = h.must(substantive(None));
    let h = h.must(substantive(None));
    let h = h.must(take(2, Choice::Option(0)));
    let h = h.must(take(1, Choice::Option(0)));
    assert_eq!(queue(&h), vec![DecisionId(2), DecisionId(1)]);
}

#[test]
fn a_second_seat_is_refused_a_follow_up_the_first_holds() {
    let heron = Actor::Agent(agent("heron"));
    let wren = Actor::Agent(agent("wren"));
    let h = with_phase_and_item();
    let h = h.must(substantive(None));
    let h = h.must(take(1, Choice::Option(0)));
    let h = h.must(Command::FollowUpTake {
        decision: DecisionId(1),
        by: heron.clone(),
    });
    let held = Refusal::FollowUpHeld {
        decision: DecisionId(1),
        holder: heron.clone(),
    };
    assert_eq!(
        h.answer(&Command::FollowUpTake {
            decision: DecisionId(1),
            by: wren.clone(),
        }),
        Err(held.clone())
    );
    assert_eq!(
        h.answer(&record(1, wren.clone(), &[1], None)),
        Err(held.clone())
    );
    assert_eq!(
        h.answer(&Command::FollowUpReturn {
            decision: DecisionId(1),
            by: wren.clone(),
        }),
        Err(held)
    );
    // Still in the queue while held, with its holder.
    assert_eq!(queue(&h), vec![DecisionId(1)]);
    // Given back, another seat takes it.
    let h = h.must(Command::FollowUpReturn {
        decision: DecisionId(1),
        by: heron,
    });
    assert_eq!(
        h.answer(&Command::FollowUpReturn {
            decision: DecisionId(1),
            by: wren.clone(),
        }),
        Err(Refusal::FollowUpNotHeld(DecisionId(1)))
    );
    let h = h.must(Command::FollowUpTake {
        decision: DecisionId(1),
        by: wren,
    });
    // The person records it whoever holds it.
    let h = h.must(record(1, Actor::Person, &[1], None));
    assert!(queue(&h).is_empty());
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

#[test]
fn recording_items_or_that_none_is_needed_takes_a_decision_out_of_the_queue() {
    let heron = Actor::Agent(agent("heron"));
    let h = with_phase_and_item();
    let h = h.must(substantive(None));
    let h = h.must(substantive(None));
    let h = h.must(take(1, Choice::Option(0)));
    let h = h.must(take(2, Choice::Option(1)));
    assert_eq!(queue(&h), vec![DecisionId(1), DecisionId(2)]);

    let h = h.must(Command::FollowUpTake {
        decision: DecisionId(1),
        by: heron.clone(),
    });
    assert_eq!(
        h.answer(&record(1, heron.clone(), &[7], None)),
        Err(Refusal::UnknownItem(ItemId(7)))
    );
    let h = h.must(record(1, heron.clone(), &[1], None));
    assert_eq!(queue(&h), vec![DecisionId(2)]);
    assert_eq!(h.state.carried_by(DecisionId(1)), &[ItemId(1)]);

    // Recorded without being held first: nobody else holds it.
    assert_eq!(
        h.answer(&record(2, heron.clone(), &[], Some("  "))),
        Err(Refusal::FollowUpNeedsReason(DecisionId(2)))
    );
    let h = h.must(record(
        2,
        heron.clone(),
        &[],
        Some("the code already does it"),
    ));
    assert!(queue(&h).is_empty());
    assert_eq!(
        h.log.last().unwrap().text_field("why").unwrap().as_str(),
        "the code already does it"
    );
    assert_eq!(
        h.answer(&record(2, heron.clone(), &[1], None)),
        Err(Refusal::AlreadyFollowedUp(DecisionId(2)))
    );
    assert_eq!(
        h.answer(&Command::FollowUpTake {
            decision: DecisionId(2),
            by: heron,
        }),
        Err(Refusal::AlreadyFollowedUp(DecisionId(2)))
    );
    let replayed = State::fold(&h.log).unwrap();
    assert_eq!(replayed, h.state);
    let stripped: Vec<Event> = h.log.iter().cloned().map(Event::redacted).collect();
    assert_eq!(State::fold(&stripped).unwrap(), h.state);
}

#[test]
fn only_a_taken_substantive_decision_has_a_follow_up_and_a_paused_seat_takes_none() {
    let heron = Actor::Agent(agent("heron"));
    let h = item_in(ItemStateKind::Claimed);
    // Open.
    let h = h.must(substantive(None));
    assert_eq!(
        h.answer(&Command::FollowUpTake {
            decision: DecisionId(1),
            by: heron.clone(),
        }),
        Err(Refusal::NoFollowUp(DecisionId(1)))
    );
    // Mechanical, taken as raised.
    let h = h.must(Command::DecisionRaise {
        by: heron.clone(),
        about: Some(ItemId(1)),
        class: DecisionClass::Mechanical,
        question: t("which name?"),
        options: vec![t("a"), t("b")],
        recommended: 0,
        rationale: t("shorter"),
    });
    assert!(queue(&h).is_empty());
    assert_eq!(
        h.answer(&record(2, heron.clone(), &[1], None)),
        Err(Refusal::NoFollowUp(DecisionId(2)))
    );
    let h = h.must(take(1, Choice::Option(0)));
    let h = h.must(Command::Pause {
        seats: vec![agent("heron")],
        at: StopAt::Claim,
        actor: Actor::Person,
    });
    assert_eq!(
        h.answer(&Command::FollowUpTake {
            decision: DecisionId(1),
            by: heron,
        }),
        Err(Refusal::SeatPaused(agent("heron")))
    );
}

#[test]
fn a_decision_taken_before_follow_ups_were_recorded_is_not_queued() {
    let h = with_phase_and_item();
    let h = h.must(substantive(None));
    // Taken as a ris that recorded no follow-ups took it: the same
    // events, without the follow-up.
    let effects: Vec<Effect> = apply(&h.state, &take(1, Choice::Option(0)))
        .unwrap()
        .into_iter()
        .filter(|e| !matches!(e.structure, Structure::FollowUpQueued { .. }))
        .collect();
    let h = h.sealed(effects);
    // A later decision is queued; the earlier one is not.
    let h = h.must(substantive(None));
    let h = h.must(take(2, Choice::Option(0)));
    assert_eq!(queue(&h), vec![DecisionId(2)]);
    assert_eq!(
        h.answer(&Command::FollowUpTake {
            decision: DecisionId(1),
            by: Actor::Agent(agent("heron")),
        }),
        Err(Refusal::AlreadyFollowedUp(DecisionId(1)))
    );
    // What followed from it may still be recorded.
    let h = h.must(record(1, Actor::Person, &[1], None));
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

fn pushed(phase: u32, at: u64, source: PushSource) -> Command {
    Command::PhasePushed {
        phase: PhaseId(phase),
        pushed_at: at,
        source,
    }
}

#[test]
fn a_closed_phase_s_push_is_recorded_once() {
    let h = with_phase_and_item();
    assert_eq!(
        h.answer(&pushed(2, 5, PushSource::Pushed)),
        Err(Refusal::UnknownPhase(PhaseId(2)))
    );
    assert_eq!(
        h.answer(&pushed(1, 5, PushSource::Pushed)),
        Err(Refusal::PhaseNotClosed(PhaseId(1)))
    );
    let h = h.must(Command::PhaseClose);
    let h = h.must(pushed(1, 5, PushSource::Fetched));
    assert_eq!(
        h.state.pushed[&PhaseId(1)],
        crate::state::Pushed {
            at: 5,
            source: PushSource::Fetched
        }
    );
    assert_eq!(
        h.answer(&pushed(1, 9, PushSource::ByHand)),
        Err(Refusal::PushRecorded(PhaseId(1)))
    );
    assert_eq!(h.state.pushed[&PhaseId(1)].at, 5, "the first record stands");
    assert_eq!(State::fold(&h.log).unwrap(), h.state);
}

/// A decision about I-1 with a question that cites code, an id and
/// asks two things, and an option that cites a file.
fn raised_unclear(by: Actor, about: Option<ItemId>, class: DecisionClass) -> Command {
    Command::DecisionRaise {
        by,
        about,
        class,
        question: t("Should claim_state keep covering a done item per I-7? And what starts it?"),
        options: vec![t("keep"), t("revert, in src/state.rs")],
        recommended: 0,
        rationale: t("cheap to reverse"),
    }
}

#[test]
fn a_substantive_decision_a_seat_raises_is_held_to_how_one_is_written() {
    let h = item_in(ItemStateKind::Claimed);
    let heron = Actor::Agent(agent("heron"));
    let unclear = raised_unclear(heron.clone(), Some(ItemId(1)), DecisionClass::Substantive);
    assert_eq!(
        h.answer(&unclear),
        Err(Refusal::NotAsADecisionIsWritten {
            faults: vec![
                fault("question", Point::OneSentence),
                fault("question", Point::OneQuestion),
                fault("question", Point::NoId),
                fault("question", Point::NoCodeName),
                fault("option.1", Point::NoPath),
            ]
        })
    );
    // A mechanical decision is taken as it is raised, and the person's
    // own is read by nobody else: neither is held to the standard.
    let mechanical = raised_unclear(heron.clone(), Some(ItemId(1)), DecisionClass::Mechanical);
    assert!(h.after(&mechanical).is_ok());
    let own = raised_unclear(Actor::Person, None, DecisionClass::Substantive);
    assert!(h.after(&own).is_ok());
    // Written plainly, it is queued and sets its item aside.
    let plain = Command::DecisionRaise {
        by: heron,
        about: Some(ItemId(1)),
        class: DecisionClass::Substantive,
        question: t("Does a seat stay shown as holding an item it has finished?"),
        options: vec![t("It stays, from ris claim until its merge"), t("It goes")],
        recommended: 0,
        rationale: t(""),
    };
    let after = h.after(&plain).unwrap();
    assert!(matches!(
        after.state.items[&ItemId(1)].state,
        ItemState::Blocked { .. }
    ));
}

#[test]
fn a_case_a_seat_attaches_says_what_happens_today() {
    // D-1 is heron's substantive decision on I-1, with two options.
    let h = item_in(ItemStateKind::Blocked);
    let case = |by: Actor, summary: &str| Command::Explain {
        decision: DecisionId(1),
        by,
        summary: t(summary),
        pros: vec![(0, t("simple"))],
        cons: vec![(1, t("slow"))],
        why: t("a is cheaper to reverse"),
        facts: no_facts(),
    };
    let heron = Actor::Agent(agent("heron"));
    assert_eq!(
        h.answer(&case(heron.clone(), "which way")),
        Err(Refusal::NotAsADecisionIsWritten {
            faults: vec![fault("summary", Point::Today)]
        })
    );
    assert!(h.after(&case(Actor::Person, "which way")).is_ok());
    assert!(
        h.after(&case(heron, "Today ris takes a; the question is which way"))
            .is_ok()
    );
}

#[test]
fn a_decision_written_again_is_held_to_how_one_is_written() {
    let h = item_in(ItemStateKind::Blocked);
    let sent_back = h.after(&send_back(Actor::Person, "unclear")).unwrap();
    let heron = Actor::Agent(agent("heron"));
    assert!(sent_back.after(&rewrite(heron.clone())).is_ok());
    let Command::Rewrite {
        decision,
        by,
        recommended,
        summary,
        pros,
        cons,
        why,
        facts,
        ..
    } = rewrite(heron)
    else {
        unreachable!("rewrite gives a Rewrite")
    };
    let named = Command::Rewrite {
        decision,
        by,
        question: t("Which store does ris keep its log in, per D-9?"),
        options: vec![t("a file"), t("sqlite"), t("both, behind open_store()")],
        recommended,
        summary,
        pros,
        cons,
        why,
        facts,
    };
    assert_eq!(
        sent_back.answer(&named),
        Err(Refusal::NotAsADecisionIsWritten {
            faults: vec![
                fault("question", Point::NoId),
                fault("option.2", Point::NoCodeName),
            ]
        })
    );
}

/// heron's case for D-1, of two options, as the standard has it.
fn case_of_d1() -> Command {
    Command::Explain {
        decision: DecisionId(1),
        by: Actor::Agent(agent("heron")),
        summary: t("Today ris takes a; the question is which way"),
        pros: vec![(0, t("simple"))],
        cons: vec![(1, t("slow"))],
        why: t("a is cheaper to reverse"),
        facts: no_facts(),
    }
}

/// `by`'s reading of D-1: passed with no point, failed with any.
fn reading(by: &str, fails: &[ReaderPoint]) -> Command {
    Command::ReadDecision {
        decision: DecisionId(1),
        by: agent(by),
        verdict: if fails.is_empty() {
            Verdict::Passed
        } else {
            Verdict::Failed {
                points: fails.to_vec(),
                finding: t("say which option is what happens now"),
            }
        },
    }
}

#[test]
fn an_auditor_s_reading_of_a_decision_is_of_the_case_it_has() {
    // D-1 is heron's substantive decision on I-1, with no case yet.
    let h = item_in(ItemStateKind::Blocked);
    assert_eq!(
        h.answer(&reading("wren", &[])),
        Err(Refusal::NoCaseToRead(DecisionId(1)))
    );
    let explained = h.after(&case_of_d1()).unwrap();
    assert_eq!(explained.state.decisions[&DecisionId(1)].reading(), None);
    assert_eq!(
        explained.answer(&reading("heron", &[])),
        Err(Refusal::ReadOwnDecision(DecisionId(1)))
    );

    let passed = explained.after(&reading("wren", &[])).unwrap();
    let read = passed.state.decisions[&DecisionId(1)].reading().unwrap();
    assert_eq!((&read.by, &read.failed), (&agent("wren"), &Vec::new()));
    assert_eq!(passed.state.messages.len(), explained.state.messages.len());

    // A case attached after the reading is not the one that was read,
    // and it is read again.
    let replaced = passed.after(&case_of_d1()).unwrap();
    assert_eq!(replaced.state.decisions[&DecisionId(1)].reading(), None);
    let again = replaced
        .after(&reading("wren", &[ReaderPoint::OneThing]))
        .unwrap();
    assert_eq!(
        again.state.decisions[&DecisionId(1)]
            .reading()
            .map(|read| read.failed.clone()),
        Some(vec![ReaderPoint::OneThing])
    );
    assert_eq!(State::fold(&again.log).unwrap(), again.state);
}

#[test]
fn a_failed_reading_goes_to_the_raiser_as_a_finding_about_the_decision_s_item() {
    let explained = item_in(ItemStateKind::Blocked)
        .after(&case_of_d1())
        .unwrap();
    let failed = explained
        .after(&reading("wren", &[ReaderPoint::OptionsSeen]))
        .unwrap();
    let sent = failed.state.messages.last().unwrap();
    assert_eq!(
        (&sent.from, &sent.to, sent.kind, sent.about),
        (
            &Actor::Agent(agent("wren")),
            &agent("heron"),
            MessageKind::Finding,
            Some(ItemId(1))
        )
    );
    assert_eq!(
        failed.state.messages.len(),
        explained.state.messages.len() + 1
    );
    // A reading that fails lists what it fails.
    let pointless = Command::ReadDecision {
        decision: DecisionId(1),
        by: agent("wren"),
        verdict: Verdict::Failed {
            points: Vec::new(),
            finding: t("unclear"),
        },
    };
    assert_eq!(
        explained.answer(&pointless),
        Err(Refusal::FailedReadingNamesNoPoint(DecisionId(1)))
    );
}

#[test]
fn a_reading_is_of_an_open_decision_a_seat_wrote() {
    let explained = item_in(ItemStateKind::Blocked)
        .after(&case_of_d1())
        .unwrap();
    // Taken, it is no longer in the person's queue to be read.
    let taken = explained
        .after(&Command::Decide {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: Choice::Option(0),
            rationale: t("the first"),
        })
        .unwrap();
    assert!(matches!(
        taken.answer(&reading("wren", &[])),
        Err(Refusal::IllegalDecisionTransition { .. })
    ));
    // The person's own is held to no standard: D-2 is theirs.
    let own = explained
        .after(&Command::DecisionRaise {
            by: Actor::Person,
            about: None,
            class: DecisionClass::Substantive,
            question: t("Which way?"),
            options: vec![t("a"), t("b")],
            recommended: 0,
            rationale: t(""),
        })
        .unwrap();
    assert_eq!(
        own.answer(&Command::ReadDecision {
            decision: DecisionId(2),
            by: agent("wren"),
            verdict: Verdict::Passed,
        }),
        Err(Refusal::ReadIsOfASeatsDecision(DecisionId(2)))
    );
}

#[test]
fn a_refused_raise_is_recorded_and_raises_nothing() {
    let h = item_in(ItemStateKind::Claimed);
    let refused = h
        .after(&Command::RaiseRefused {
            by: Actor::Agent(agent("heron")),
            points: vec![Point::NoId, Point::NoPath],
        })
        .unwrap();
    assert!(matches!(
        refused.log.last().unwrap().structure,
        Structure::DecisionRefused { ref points, .. } if *points == [Point::NoId, Point::NoPath]
    ));
    assert_eq!(refused.state.decisions, h.state.decisions);
    assert_eq!(State::fold(&refused.log).unwrap(), refused.state);
}

/// A setup fault records the item it is about only where the seat that
/// reports it has that item in hand, and records none where it gives
/// none.
#[test]
fn a_setup_fault_is_about_an_item_only_its_seat_holds() {
    let h = item_in(ItemStateKind::Claimed);
    let fault = |seat: &str, about: Option<u32>| Command::SetupFault {
        seat: agent(seat),
        what: t("cannot reach the mirror"),
        about: about.map(ItemId),
    };
    let recorded = |h: &Harness| h.log.last().unwrap().structure.clone();
    assert_eq!(
        recorded(&h.must(fault("heron", Some(1)))),
        Structure::SetupFault {
            seat: agent("heron"),
            about: Some(ItemId(1)),
        }
    );
    assert_eq!(
        recorded(&h.must(fault("finch", None))),
        Structure::SetupFault {
            seat: agent("finch"),
            about: None,
        }
    );
    // Another seat's item, an item no one holds, and one there is not.
    assert_eq!(
        h.answer(&fault("finch", Some(1))),
        Err(Refusal::FaultAboutItemNotHeld {
            item: ItemId(1),
            seat: agent("finch"),
        })
    );
    assert_eq!(
        h.answer(&fault("heron", Some(2))),
        Err(Refusal::FaultAboutItemNotHeld {
            item: ItemId(2),
            seat: agent("heron"),
        })
    );
    assert_eq!(
        h.answer(&fault("heron", Some(9))),
        Err(Refusal::UnknownItem(ItemId(9)))
    );
}
