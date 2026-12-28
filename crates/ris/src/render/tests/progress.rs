use super::*;

#[test]
fn a_goal_starts_with_its_first_sentence() {
    assert_eq!(
        goal_start("One document holds the progress. A function builds it."),
        "One document holds the progress."
    );
    // A full stop inside a name or a number does not end the sentence.
    assert_eq!(
        goal_start("Read crates/ris/src/runner.rs and v1.2 first.\nThen the rest."),
        "Read crates/ris/src/runner.rs and v1.2 first."
    );
    // A goal of one sentence, or with no full stop, is all start.
    assert_eq!(goal_start("Add a lease."), "Add a lease.");
    assert_eq!(
        goal_start("PINNED: a hook that runs the fast checks"),
        "PINNED: a hook that runs the fast checks"
    );
}

/// The schema states the limits in words, for a reader with no access
/// to the code: they are the limits the document is built with.
#[test]
fn the_schema_states_the_limits_the_document_has() {
    let doc = crate::schema::document();
    // A description keeps the line breaks of the comment it came from.
    let said = |ty: &str, key: &str| {
        doc["$defs"][ty]["properties"][key]["description"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let events = said("Progress", "events");
    assert!(
        events.contains(&format!("at most {PROGRESS_EVENTS}.")),
        "{events}"
    );
    let goal = said("ProgressItem", "goal_start");
    assert!(
        goal.contains(&format!("cut at {GOAL_START} characters")),
        "{goal}"
    );
    let stale = said("Progress", "stale_after_seconds");
    assert!(
        stale.ends_with(&format!(
            "In seconds; {}.",
            crate::progress::STALE_AFTER.as_secs()
        )),
        "{stale}"
    );
}

#[test]
fn a_long_start_is_cut_at_the_limit() {
    let long = format!("{} end. Next.", "word ".repeat(40));
    let start = goal_start(&long);
    assert_eq!(start.chars().count(), GOAL_START);
    assert!(start.ends_with('…'), "{start}");
    assert!(long.starts_with(start.trim_end_matches('…')));
    // Exactly at the limit is not cut.
    let exact = "x".repeat(GOAL_START);
    assert_eq!(goal_start(&exact), exact);
}

/// Of a log with more events than the document carries, it holds the
/// newest [`PROGRESS_EVENTS`], the newest first: here the log's last
/// claim, with only its release after it.
#[test]
fn the_document_carries_only_the_latest_events() {
    use crate::written::{add, loaded, open, seat};
    use ris_core::command::{Command, Tag};

    let turn = |_| {
        [
            Command::Claim {
                item: ItemId(1),
                agent: seat("heron"),
            },
            Command::Release {
                item: ItemId(1),
                by: Actor::Agent(seat("heron")),
            },
        ]
    };
    let l = loaded(
        [
            open("many claims"),
            add("claimed again and again", Tag::Open),
        ]
        .into_iter()
        .chain((0..PROGRESS_EVENTS + 2).flat_map(turn)),
    );
    let supervisor = crate::written::never_run(&l, &[]).supervisor;
    let doc = progress(&l, &[], Vec::new(), false, &[], &supervisor, 0);
    assert_eq!(doc.events.len(), PROGRESS_EVENTS);
    // The supervisor's mark is what `ris status` works out of it.
    assert_eq!(doc.supervisor, crate::status::supervisor_mark(&supervisor));
    let newest = serde_json::to_value(&doc.events[0]).unwrap();
    assert_eq!(newest["seq"].as_u64(), Some(l.log.len() as u64 - 1));
}
