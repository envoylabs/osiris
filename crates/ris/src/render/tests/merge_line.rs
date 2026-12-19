use ris_core::ids::ItemId;

use super::{merge_waits, seat_waits, waits};
use crate::schema::SeatMergeLine;

fn line(ahead: usize, merging_seconds: u64) -> SeatMergeLine {
    SeatMergeLine {
        ahead,
        merging: ItemId(7),
        merging_seat: "rook".into(),
        merging_seconds,
    }
}

/// What a waiting merge waits for names the item being merged, its seat,
/// for how long, and how many merges are ahead, one or several.
#[test]
fn a_waiting_merge_is_said_to_wait_for_the_one_being_merged_and_those_ahead() {
    assert_eq!(
        waits(&line(1, 12 * 60)),
        "I-7 (rook) is being merged, for 12m, and 1 merge is ahead of it"
    );
    assert_eq!(
        waits(&line(3, 5)),
        "I-7 (rook) is being merged, for 5s, and 3 merges are ahead of it"
    );
}

/// A seat's line and `ris merge` say the same of it, each in its own
/// sentence; `ris merge` adds that the commit may still be changed.
#[test]
fn a_seats_line_and_the_merge_itself_say_the_same_of_the_wait() {
    let line = line(2, 240);
    let said = waits(&line);
    assert_eq!(
        seat_waits(&line),
        format!("it waits its turn to merge: {said}")
    );
    assert_eq!(
        merge_waits(ItemId(9), &line),
        format!(
            "I-9 waits its turn to merge: {said}; it is made when they have ended, however \
             long that takes. Until its turn its commit may still be changed, and the merge \
             takes the commit it finds then"
        )
    );
}
