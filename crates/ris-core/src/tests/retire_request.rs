//! A seat's request that the person retire an item it found nothing
//! left to build in: what it sets aside, how the person answers it, and
//! who may ask.

use super::*;

/// The person refusing the request to retire `item`.
fn refuse(item: u32, actor: Actor) -> Command {
    Command::RetireRefuse {
        item: ItemId(item),
        reason: t("the fix misses the second case"),
        actor,
    }
}

/// The structure of the log's last `n` events, oldest first.
fn last(h: &Harness, n: usize) -> Vec<Structure> {
    h.log[h.log.len() - n..]
        .iter()
        .map(|e| e.structure.clone())
        .collect()
}

#[test]
fn a_request_sets_the_item_aside_until_the_person_retires_it() {
    let h = item_in(ItemStateKind::Ready).must(asks_retire(1, "heron"));
    assert_eq!(
        last(&h, 2),
        [
            Structure::RetireRequested {
                item: ItemId(1),
                by: agent("heron"),
                kind: None,
            },
            Structure::ItemBlocked {
                item: ItemId(1),
                on: vec![Blocker::RetireRequest],
            },
        ]
    );
    let asked = &h.log[h.log.len() - 2];
    assert_eq!(
        asked.text_field("reason").map(Text::as_str),
        Some("merged work already does it")
    );
    let requests: Vec<(ItemId, AgentName, u64)> = h
        .state
        .retire_requests()
        .map(|(i, r)| (i.id, r.by.clone(), r.at))
        .collect();
    assert_eq!(requests, [(ItemId(1), agent("heron"), asked.seq)]);
    // Set aside, no seat claims it.
    assert!(matches!(
        h.answer(&Command::Claim {
            item: ItemId(1),
            agent: agent("finch"),
        }),
        Err(Refusal::IllegalItemTransition {
            state: "blocked",
            ..
        })
    ));
    // The person's retirement closes the request.
    let h = h.must(retire(&[1], Actor::Person));
    assert!(matches!(
        h.state.items[&ItemId(1)].state,
        ItemState::Retired { .. }
    ));
    assert_eq!(h.state.retire_requests().count(), 0);
    // No decision is raised or taken anywhere in the flow.
    assert!(h.state.decisions.is_empty());
}

/// A supersede of an item set aside by a request closes the request,
/// which neither the retire nor its refusal can answer afterwards.
#[test]
fn superseding_the_item_closes_the_request() {
    let h = item_in(ItemStateKind::Ready)
        .must(asks_retire(1, "heron"))
        .must(Command::Supersede {
            item: ItemId(1),
            by: ItemId(2),
            actor: Actor::Person,
        });
    let i = &h.state.items[&ItemId(1)];
    assert_eq!(
        (&i.state, &i.retire_request),
        (&ItemState::Superseded { by: ItemId(2) }, &None)
    );
    assert_eq!(h.state.retire_requests().count(), 0);
}

/// The kind the last retire in `h`'s log records.
fn retired_as(h: &Harness) -> Option<RetireKind> {
    match &h.log.last().unwrap().structure {
        Structure::ItemsRetired { kind, .. } => *kind,
        other => panic!("{other:?} is no retire"),
    }
}

#[test]
fn a_retire_records_the_kind_it_gives_or_else_the_one_its_requests_agree_on() {
    let ready = || item_in(ItemStateKind::Ready);
    // I-1 with heron's request to retire it as already built.
    let asked = || ready().must(asks_retire_as(1, "heron", Some(RetireKind::Built)));
    // Given by the person: recorded, with no request.
    let given = ready().must(retire_as(&[1], Some(RetireKind::Unwanted), Actor::Person));
    assert_eq!(retired_as(&given), Some(RetireKind::Unwanted));
    // None given and no request: none recorded.
    assert_eq!(retired_as(&ready().must(retire(&[1], Actor::Person))), None);
    // None given: the kind of the seat's request.
    assert_eq!(
        h_request_kind(&asked(), 1),
        Some(RetireKind::Built),
        "the request keeps its kind"
    );
    assert_eq!(
        retired_as(&asked().must(retire(&[1], Actor::Person))),
        Some(RetireKind::Built)
    );
    // The person's kind stands over the request's.
    let over = asked().must(retire_as(&[1], Some(RetireKind::Duplicate), Actor::Person));
    assert_eq!(retired_as(&over), Some(RetireKind::Duplicate));
    // Two items, one with no request: the requests do not agree.
    assert_eq!(
        retired_as(&asked().must(retire(&[1, 2], Actor::Person))),
        None
    );
    // Two requests of different kinds: none recorded.
    let differing = asked().must(asks_retire_as(2, "wren", Some(RetireKind::Duplicate)));
    assert_eq!(
        retired_as(&differing.must(retire(&[1, 2], Actor::Person))),
        None
    );
}

/// The kind of the open request to retire I-<item> in `h`.
fn h_request_kind(h: &Harness, item: u32) -> Option<RetireKind> {
    h.state.items[&ItemId(item)]
        .retire_request
        .as_ref()
        .and_then(|r| r.kind)
}

/// An event written before retires recorded a kind has none, and one
/// written with none is stored as those were, so its hash is the same.
#[test]
fn a_retire_and_a_request_with_no_kind_are_stored_without_the_key() {
    let retired = |kind| Structure::ItemsRetired {
        items: vec![ItemId(1)],
        kind,
    };
    let old = r#"{"event":"items_retired","items":["I-1"]}"#;
    assert_eq!(serde_json::to_string(&retired(None)).unwrap(), old);
    assert_eq!(
        serde_json::from_str::<Structure>(old).unwrap(),
        retired(None)
    );
    assert_eq!(
        serde_json::to_string(&retired(Some(RetireKind::Built))).unwrap(),
        r#"{"event":"items_retired","items":["I-1"],"kind":"built"}"#
    );
    let asked = Structure::RetireRequested {
        item: ItemId(1),
        by: agent("heron"),
        kind: None,
    };
    let old = r#"{"event":"retire_requested","item":"I-1","by":"heron"}"#;
    assert_eq!(serde_json::to_string(&asked).unwrap(), old);
    assert_eq!(serde_json::from_str::<Structure>(old).unwrap(), asked);
}

#[test]
fn a_shown_cited_change_is_recorded_for_the_seat_that_holds_the_item() {
    let claimed = item_in(ItemStateKind::Claimed);
    let shown = |item, to: &str| Command::CitedChangeShow {
        item: ItemId(item),
        to: agent(to),
    };
    assert_eq!(
        claimed.answer(&shown(1, "wren")),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("heron"),
        })
    );
    assert_eq!(
        claimed.answer(&shown(99, "heron")),
        Err(Refusal::UnknownItem(ItemId(99)))
    );
    let h = claimed.must(shown(1, "heron"));
    assert_eq!(
        last(&h, 1),
        [Structure::CitedChangeShown {
            item: ItemId(1),
            to: agent("heron"),
        }]
    );
    // The claim stands as it was.
    assert_eq!(
        item_state_kind(&h.state.items[&ItemId(1)].state),
        ItemStateKind::Claimed
    );
}

#[test]
fn the_request_s_blocker_is_stored_by_its_kind_alone() {
    let stored = serde_json::to_value(Blocker::RetireRequest).unwrap();
    assert_eq!(stored, serde_json::json!({ "kind": "retire_request" }));
    assert_eq!(
        serde_json::from_value::<Blocker>(stored).unwrap(),
        Blocker::RetireRequest
    );
}

#[test]
fn the_holder_gives_up_the_item_it_asks_about() {
    let h = item_in(ItemStateKind::Claimed).must(asks_retire(1, "heron"));
    assert_eq!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked {
            on: vec![Blocker::RetireRequest]
        }
    );
    assert_eq!(h.state.in_hand(&agent("heron")).count(), 0);
}

#[test]
fn a_refusal_returns_the_item_to_ready_and_tells_the_seat() {
    let h = item_in(ItemStateKind::Claimed)
        .must(asks_retire(1, "heron"))
        .must(refuse(1, Actor::Person));
    let message = h.state.messages.last().expect("a message").id;
    assert_eq!(
        last(&h, 3),
        [
            Structure::RetireRefused {
                item: ItemId(1),
                message,
            },
            Structure::MessageSent {
                message,
                from: Actor::Person,
                to: agent("heron"),
                kind: MessageKind::Handoff,
                about: Some(ItemId(1)),
            },
            Structure::ItemReady {
                item: ItemId(1),
                by: None,
            },
        ]
    );
    assert_eq!(
        h.log[h.log.len() - 2].text_field("body").map(Text::as_str),
        Some("the fix misses the second case")
    );
    let i = &h.state.items[&ItemId(1)];
    assert_eq!((&i.state, &i.retire_request), (&ItemState::Ready, &None));
    assert!(h.state.decisions.is_empty());
    // Answered, the request is not refused a second time.
    assert_eq!(
        h.answer(&refuse(1, Actor::Person)),
        Err(Refusal::NoRetireRequest(ItemId(1)))
    );
}

#[test]
fn a_refusal_leaves_the_item_aside_on_what_else_holds_it() {
    let h = item_in(ItemStateKind::Ready)
        .must(Command::RaiseAction {
            by: Actor::Person,
            what: t("add the builder seat"),
            done_when: t("ris status lists it"),
            blocks: vec![ItemId(1)],
            informs: vec![],
        })
        .must(asks_retire(1, "heron"));
    let action = Blocker::Action(*h.state.actions.keys().next().expect("the action"));
    assert_eq!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked {
            on: vec![action.clone(), Blocker::RetireRequest]
        }
    );
    let h = h.must(refuse(1, Actor::Person));
    assert!(matches!(
        h.log.last().unwrap().structure,
        Structure::MessageSent { .. }
    ));
    assert_eq!(
        h.state.items[&ItemId(1)].state,
        ItemState::Blocked { on: vec![action] }
    );
}

#[test]
fn a_request_is_a_seat_s_of_an_unfinished_item_it_may_give_up() {
    let ready = item_in(ItemStateKind::Ready);
    assert_eq!(
        ready.answer(&Command::RetireRequest {
            item: ItemId(1),
            reason: t("nothing to build"),
            kind: None,
            actor: Actor::Person,
        }),
        Err(Refusal::RetireRequestIsForASeat(ItemId(1)))
    );
    assert_eq!(
        ready.answer(&Command::RetireRequest {
            item: ItemId(1),
            reason: t(" "),
            kind: None,
            actor: Actor::Agent(agent("heron")),
        }),
        Err(Refusal::RetireNeedsReason)
    );
    assert_eq!(
        ready
            .must(asks_retire(1, "heron"))
            .answer(&asks_retire(1, "wren")),
        Err(Refusal::RetireAlreadyRequested(ItemId(1)))
    );
    assert_eq!(
        item_in(ItemStateKind::Claimed).answer(&asks_retire(1, "finch")),
        Err(Refusal::NotTheClaimant {
            item: ItemId(1),
            holder: agent("heron"),
        })
    );
    for (kind, state) in [
        (ItemStateKind::Done, "done"),
        (ItemStateKind::Merged, "merged"),
    ] {
        assert_eq!(
            item_in(kind).answer(&asks_retire(1, "heron")),
            Err(Refusal::IllegalItemTransition {
                item: ItemId(1),
                state,
                command: CommandKind::RetireRequest,
            }),
            "{state}"
        );
    }
}

#[test]
fn only_the_person_refuses_a_request() {
    let asked = item_in(ItemStateKind::Ready).must(asks_retire(1, "heron"));
    assert_eq!(
        asked.answer(&refuse(1, Actor::Agent(agent("wren")))),
        Err(Refusal::RetireRefuseIsForThePerson(ItemId(1)))
    );
    assert_eq!(
        item_in(ItemStateKind::Ready).answer(&refuse(1, Actor::Person)),
        Err(Refusal::NoRetireRequest(ItemId(1)))
    );
}
