//! `ris audit`, an auditor's queue, on logs the test writes: the reviews
//! of the phase due once every item has merged, each with the skill to
//! read and the command that records it, and the spot check owed from
//! when it is due until its review is recorded, with whether its pick is
//! drawn.

use ris_core::command::{Command, Tag};
use ris_core::ids::{CommitHash, ItemId, PhaseId};
use ris_core::primitives::ReviewKind;
use serde_json::{Value, json};

use super::{Scope, audit_queue};
use crate::config::SpotScope;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{add, after, agent, claim, done, loaded_with, open, seat, text};

const P1: PhaseId = PhaseId(1);

/// wren's queue, with the spot check due as the shell passes it to an
/// auditor: what the loaded log says is due.
fn queue(l: &Loaded) -> (String, Value) {
    let out = audit_queue(
        l,
        &agent("wren"),
        Scope::Open(Some(P1)),
        l.spot_check_due,
        Styling::PLAIN,
    );
    (out.text, out.json)
}

fn review(kind: ReviewKind) -> Command {
    Command::RecordReview {
        by: seat("wren"),
        kind,
        tip: Some(CommitHash("c1".to_owned())),
        raised: Vec::new(),
    }
}

/// P-1 with its one item merged, in a project whose spot check is on.
fn merged() -> Loaded {
    loaded_with(
        SpotScope::Codebase,
        [
            open("review it"),
            add("first", Tag::Open),
            claim(1, "heron"),
            done(1, "heron"),
            Command::Merge {
                item: ItemId(1),
                commit: CommitHash("c1".to_owned()),
                lines: None,
            },
        ],
    )
}

#[test]
fn the_kinds_not_done_are_due_with_their_skill_and_command_and_the_done_kind_is_not() {
    let l = after(merged(), [review(ReviewKind::Code)]);
    let (text, json) = queue(&l);
    assert_eq!(json["reviews_due"], json!(["simplify", "security"]));
    assert!(
        text.contains(
            "simplify pass of the phase's whole change set: `ris skill osiris-simplify` \
             says how, `ris audit --review simplify` records it"
        ),
        "{text}"
    );
    assert!(!text.contains("--review code"), "{text}");
}

#[test]
fn the_spot_check_is_owed_until_its_review_is_recorded_with_whether_it_is_drawn() {
    let l = merged();
    let (said, json) = queue(&l);
    assert_eq!(json["spot_check_due"], "P-1");
    assert_eq!(json["spot_check_drawn"], false);
    assert!(
        said.contains("spot check due for P-1: ris audit --spot-check"),
        "{said}"
    );

    // Drawn, but still owed.
    let l = after(
        l,
        [Command::SpotPick {
            by: seat("wren"),
            phase: P1,
            previous: None,
            tip: CommitHash("c1".to_owned()),
            places: text("1. src/lib.rs: base"),
            count: 1,
        }],
    );
    let (said, json) = queue(&l);
    assert_eq!(json["spot_check_due"], "P-1");
    assert_eq!(json["spot_check_drawn"], true);
    assert!(
        said.contains("after reading the pick, run ris audit --review spot-check"),
        "{said}"
    );

    // Recorded, so owed no more.
    let (_, json) = queue(&after(l, [review(ReviewKind::SpotCheck)]));
    assert_eq!(json.get("spot_check_due"), None, "{json}");
    assert_eq!(json.get("spot_check_drawn"), None, "{json}");
}
