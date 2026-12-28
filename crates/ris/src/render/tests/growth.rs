//! A phase's growth against its merges and the rework its items brought
//! after them, and what the Metrics view's document carries of it for
//! every phase, from logs the tests write.

use ris_core::command::{Command, Tag};
use ris_core::ids::PhaseId;
use serde_json::json;

use super::growth;
use crate::project::Loaded;
use crate::render::report::tally;
use crate::schema::metrics::Growth;
use crate::written::{add, after, claim, depending, done, loaded, merge, open, reworking};

fn merged(item: u32) -> [Command; 3] {
    [claim(item, "heron"), done(item, "heron"), merge(item)]
}

/// P-1 opened with I-1 and I-2. I-1 merged and was reworked twice, by
/// I-3 and I-5; I-3 merged and was reworked by I-4; I-6 was added
/// depending on I-2, and I-7 with no link.
fn reworked_twice() -> Loaded {
    loaded(
        [
            add("one", Tag::Phase(PhaseId(1))),
            add("two", Tag::Phase(PhaseId(1))),
            open("first"),
        ]
        .into_iter()
        .chain(merged(1))
        .chain([reworking("a fix of one", 1)])
        .chain(merged(3))
        .chain([
            reworking("a fix of the fix", 3),
            reworking("another fix of one", 1),
            depending("after two", Tag::Open, &[2]),
            add("with no link", Tag::Open),
        ]),
    )
}

fn of(l: &Loaded, phase: u32) -> Growth {
    growth(l, PhaseId(phase), tally(l, PhaseId(phase)))
}

/// The merges for each item the phase opened with, the reworks its
/// items brought for each that merged, the longest chain of them, and
/// the adds that carry no link.
#[test]
fn a_phase_s_growth_counts_its_merges_and_its_reworks_from_the_links() {
    let g = of(&reworked_twice(), 1);
    assert_eq!(
        serde_json::to_value(&g).unwrap(),
        json!({
            "tally": {"opened_with": 2, "planned": 5, "added_to_phase": 5, "merged": 2,
                      "in_the_work": 5, "carried_over": 5},
            "merged_per_opened_with": 1.0,
            "reworks": 3,
            "reworks_per_merged": 1.5,
            "longest_rework_chain": 3,
            "added_unlinked": 1
        })
    );
}

/// A phase that opened with nothing has no merges for each item it
/// opened with, and one with nothing merged no reworks for each merged;
/// with nothing reworked there is no chain.
#[test]
fn a_rate_over_nothing_is_not_known_and_says_why() {
    let l = loaded([open("first"), add("one", Tag::Open)]);
    assert_eq!(
        serde_json::to_value(of(&l, 1)).unwrap(),
        json!({
            "tally": {"opened_with": 0, "planned": 1, "added_to_phase": 1, "merged": 0,
                      "in_the_work": 1, "carried_over": 1},
            "merged_per_opened_with": {"unknown": "the phase opened with no items"},
            "reworks": 0,
            "reworks_per_merged": {"unknown": "no item of the phase has merged"},
            "longest_rework_chain": 0,
            "added_unlinked": 1
        })
    );
}

/// [`reworked_twice`] with P-1 closed and P-2 open, which has had one
/// item added for the backlog and none of its own.
pub(in crate::render) fn closed_and_open() -> Loaded {
    after(
        reworked_twice(),
        [
            Command::PhaseClose,
            open("second"),
            add("for the backlog", Tag::None),
        ],
    )
}

/// The Metrics view's document gives every phase, the open one first,
/// each with the growth `ris metrics` gives for it.
#[test]
fn the_metrics_view_gives_every_phase_the_newest_first_with_its_growth() {
    let l = closed_and_open();
    let doc = serde_json::to_value(crate::render::metrics::view(&l, 0)).unwrap();
    let phases = doc["phases"].as_array().unwrap();
    let heads: Vec<(&str, &str)> = phases
        .iter()
        .map(|p| {
            (
                p["phase"]["id"].as_str().unwrap(),
                p["phase"]["state"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(heads, [("P-2", "open"), ("P-1", "closed")]);
    for (row, phase) in [(0, 2), (1, 1)] {
        assert_eq!(
            phases[row]["metrics"]["growth"],
            serde_json::to_value(of(&l, phase)).unwrap()
        );
    }
    // The closed phase keeps the counts its close found, and the open
    // one counts the add for the backlog as planned and not as its own.
    assert_eq!(phases[1]["metrics"]["growth"]["tally"]["in_the_work"], 5);
    assert_eq!(phases[1]["metrics"]["growth"]["reworks"], 3);
    assert_eq!(
        phases[0]["metrics"]["growth"]["tally"],
        json!({"opened_with": 0, "planned": 1, "added_to_phase": 0, "merged": 0,
               "in_the_work": 0, "carried_over": 6})
    );
}
