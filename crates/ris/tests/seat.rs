//! `ris seat add`: a seat the person adds works at once, as the next
//! `ris` run reads the file. What `ris seat add`, `set`, `allow` and
//! `name-runners` write, refuse and record is their functions', tested
//! beside them (`crates/ris/src/cmd/tests/seat.rs`).

use crate::common;
use common::ok;

#[test]
fn a_seat_the_person_adds_works_at_once() {
    let dir = common::scratch("seat");
    ok(&dir, "person", &["init"]);
    ok(
        &dir,
        "person",
        &["seat", "add", "plover", "--role", "builder"],
    );
    common::built::reconfigure(&dir, |written| {
        written.replace(
            "denylist = []",
            "confirm_empty_denylist = true\ndenylist = []",
        )
    });
    ok(&dir, "person", &["phase", "open", "seats"]);
    ok(&dir, "person", &["item", "add", "a task"]);
    assert!(ok(&dir, "plover", &["claim", "I-1"]).contains("I-1"));
}
