use super::*;

fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

/// An item in `state`, written by `author` and reviewed by `audited_by`.
fn item(state: ItemState, author: Option<&str>, audited_by: &[&str]) -> Item {
    Item {
        id: ItemId(1),
        phase: None,
        added_in: None,
        at: 1,
        checks: Vec::new(),
        depends_on: Vec::new(),
        check_runs: Vec::new(),
        author: author.map(seat),
        audited_by: audited_by.iter().copied().map(seat).collect(),
        state,
        carries: Vec::new(),
        reworks: None,
        added_by: None,
        findings: Vec::new(),
        retire_request: None,
    }
}

fn done() -> ItemState {
    ItemState::Done {
        evidence: Vec::new(),
    }
}

fn merged() -> ItemState {
    ItemState::Merged {
        evidence: Vec::new(),
        commit: CommitHash("abc".into()),
    }
}

#[test]
fn an_item_awaits_a_seat_s_review_when_done_or_merged_not_its_own_and_not_yet_reviewed_by_it() {
    let wren = seat("wren");
    assert!(item(done(), Some("heron"), &[]).awaits_review_by(&wren));
    assert!(item(merged(), Some("heron"), &[]).awaits_review_by(&wren));
    // Another seat's review does not take it out of this one's queue.
    assert!(item(merged(), Some("heron"), &["rook"]).awaits_review_by(&wren));

    // Not yet done.
    let claimed = ItemState::Claimed {
        agent: seat("heron"),
    };
    assert!(!item(ItemState::Ready, None, &[]).awaits_review_by(&wren));
    assert!(!item(claimed, Some("heron"), &[]).awaits_review_by(&wren));
    // Its own work.
    assert!(!item(merged(), Some("wren"), &[]).awaits_review_by(&wren));
    // Reviewed by it already.
    assert!(!item(merged(), Some("heron"), &["wren"]).awaits_review_by(&wren));
}

/// An answer of the person's own is recorded as a number past the
/// offered options: with three offered, 0 to 2 are offered options, and
/// 3 and past it are the person's own.
#[test]
fn an_answer_is_the_person_s_own_from_the_number_after_the_offered_options() {
    assert!(!Decision::is_own_answer_among(3, 2));
    assert_eq!(Decision::own_answer_number(3), 3);
    assert!(Decision::is_own_answer_among(
        3,
        Decision::own_answer_number(3)
    ));
    assert!(Decision::is_own_answer_among(3, 4));
}
