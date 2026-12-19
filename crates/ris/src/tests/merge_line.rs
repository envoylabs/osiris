//! The line of merges, from what a log records, written here by hand:
//! no process runs and nothing waits.

use ris_core::ids::CommitHash;
use ris_core::primitives::MergeReason;

use super::*;

fn asked(item: u32, seat: &str) -> Structure {
    Structure::MergeAsked {
        item: ItemId(item),
        seat: AgentName(seat.to_owned()),
    }
}

fn merged(item: u32) -> Structure {
    Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("abc".into()),
    }
}

fn refused(item: u32) -> Structure {
    Structure::MergeRefused {
        item: ItemId(item),
        reason: MergeReason::Check,
    }
}

fn left(item: u32) -> Structure {
    Structure::MergeLeft { item: ItemId(item) }
}

/// The line `records` give, each appended a second after the one before
/// it, the first at one second.
fn of(records: &[Structure]) -> Line {
    line_of((1u64..).map(|n| n * 1000).zip(records))
}

fn items(line: &Line) -> Vec<u32> {
    line.asked.iter().map(|a| a.item.0).collect()
}

fn all_alive(_: ItemId) -> bool {
    true
}

/// Three merges asked for are made in the order asked: each has its
/// turn only when every merge asked for before it has ended, whichever
/// of them looks first.
#[test]
fn merges_have_their_turn_in_the_order_they_were_asked_for() {
    let line = of(&[asked(7, "rook"), asked(3, "wren"), asked(9, "heron")]);
    assert_eq!(items(&line), [7, 3, 9]);
    assert_eq!(step(&line, ItemId(7), &all_alive), Step::Go);
    assert!(matches!(
        step(&line, ItemId(3), &all_alive),
        Step::Wait { ahead: 1, .. }
    ));
    assert!(matches!(
        step(&line, ItemId(9), &all_alive),
        Step::Wait { ahead: 2, .. }
    ));

    let line = of(&[
        asked(7, "rook"),
        asked(3, "wren"),
        asked(9, "heron"),
        merged(7),
    ]);
    assert_eq!(step(&line, ItemId(3), &all_alive), Step::Go);
    assert!(matches!(
        step(&line, ItemId(9), &all_alive),
        Step::Wait { ahead: 1, .. }
    ));

    let line = of(&[
        asked(7, "rook"),
        asked(3, "wren"),
        asked(9, "heron"),
        merged(7),
        merged(3),
    ]);
    assert_eq!(step(&line, ItemId(9), &all_alive), Step::Go);
}

/// A merge leaves the line when it is made, refused or gone, and by
/// nothing else; one that is not in the line asks.
#[test]
fn a_merge_leaves_the_line_however_it_ends() {
    assert_eq!(items(&of(&[asked(1, "rook"), merged(1)])), [0u32; 0]);
    assert_eq!(items(&of(&[asked(1, "rook"), refused(1)])), [0u32; 0]);
    assert_eq!(items(&of(&[asked(1, "rook"), left(1)])), [0u32; 0]);
    assert_eq!(
        items(&of(&[asked(1, "rook"), asked(2, "wren"), refused(2)])),
        [1]
    );
    let line = of(&[asked(1, "rook"), left(1)]);
    assert_eq!(step(&line, ItemId(1), &all_alive), Step::Ask);
    assert_eq!(place(&line, ItemId(1)), None);
}

/// A merge asked for again while it is in the line keeps its place, and
/// one asked for again after it left goes to the back.
#[test]
fn asking_again_keeps_a_place_that_stands_and_takes_the_last_otherwise() {
    let line = of(&[asked(1, "rook"), asked(2, "wren"), asked(1, "rook")]);
    assert_eq!(items(&line), [1, 2]);
    let line = of(&[
        asked(1, "rook"),
        asked(2, "wren"),
        refused(1),
        asked(1, "rook"),
    ]);
    assert_eq!(items(&line), [2, 1]);
}

/// A waiting merge is told which merge has its turn and since when: from
/// when that one was asked for with none before it, or from when the one
/// before it left.
#[test]
fn a_waiting_merge_learns_which_has_its_turn_and_since_when() {
    let line = of(&[asked(7, "rook"), asked(3, "wren")]);
    assert_eq!(
        step(&line, ItemId(3), &all_alive),
        Step::Wait {
            merging: Asked {
                item: ItemId(7),
                seat: AgentName("rook".into()),
                at: 1000,
            },
            since: 1000,
            ahead: 1,
        }
    );
    let line = of(&[
        asked(7, "rook"),
        asked(3, "wren"),
        asked(9, "heron"),
        merged(7),
    ]);
    assert_eq!(
        step(&line, ItemId(9), &all_alive),
        Step::Wait {
            merging: Asked {
                item: ItemId(3),
                seat: AgentName("wren".into()),
                at: 2000,
            },
            since: 4000,
            ahead: 1,
        }
    );
}

/// A merge ahead whose process is gone leaves the line by a record, and
/// the next is made: the waiting merge is told to record its leaving,
/// and has its turn once it is recorded. A merge behind is not looked
/// at, and neither is the merge's own.
#[test]
fn a_merge_whose_process_is_gone_leaves_the_line_and_the_next_is_made() {
    let line = of(&[asked(7, "rook"), asked(3, "wren"), asked(9, "heron")]);
    let rook_gone = |item: ItemId| item != ItemId(7);
    assert_eq!(items_of(&gone(&line, &rook_gone)), [7]);
    assert_eq!(
        step(&line, ItemId(3), &rook_gone),
        Step::Clear(vec![Asked {
            item: ItemId(7),
            seat: AgentName("rook".into()),
            at: 1000,
        }])
    );
    assert_eq!(step(&line, ItemId(7), &|_| false), Step::Go);
    let heron_gone = |item: ItemId| item != ItemId(9);
    assert!(matches!(
        step(&line, ItemId(3), &heron_gone),
        Step::Wait { ahead: 1, .. }
    ));

    let line = of(&[
        asked(7, "rook"),
        asked(3, "wren"),
        asked(9, "heron"),
        left(7),
    ]);
    assert_eq!(step(&line, ItemId(3), &all_alive), Step::Go);
}

fn items_of(asked: &[Asked]) -> Vec<u32> {
    asked.iter().map(|a| a.item.0).collect()
}

/// What a waiting merge says names the item being merged, its seat, for
/// how long, and how many merges are ahead.
#[test]
fn a_waiting_merge_says_what_is_merging_and_how_many_are_ahead() {
    let merging = Asked {
        item: ItemId(7),
        seat: AgentName("rook".into()),
        at: 0,
    };
    assert_eq!(
        waiting_said(&merging, 60_000, 1, 60_000 + 12 * 60_000),
        "waiting its turn to merge: I-7 (rook) is being merged, for 12m; 1 merge is ahead of \
         this one, and this one is made when they have ended, however long that takes. Until \
         its turn the commit may still be changed, and the merge takes the commit it finds then"
    );
    assert!(
        waiting_said(&merging, 0, 3, 5000).contains("for 5s; 3 merges are ahead of this one"),
        "{}",
        waiting_said(&merging, 0, 3, 5000)
    );
}
