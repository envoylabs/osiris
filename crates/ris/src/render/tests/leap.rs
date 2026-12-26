use super::*;
use crate::map::{Computed, Judged, Risk};
use crate::schema::FoundItem;
use crate::spot::Place;
use ris_core::ids::{AgentName, ItemId, PhaseId};
use ris_core::primitives::RiskLevel;

fn at(function: &str, start: u64, end: u64, changed: bool) -> Place {
    Place {
        path: "src/lib.rs".to_owned(),
        function: function.to_owned(),
        start,
        end,
        changed,
    }
}

/// A leap prints its head, the command that answers it, and each place
/// with who last changed it, its risk, whether a spot check drew it and
/// its lines, numbered.
#[test]
fn a_leap_prints_each_place_with_its_orientation_and_its_lines() {
    let leap = LeapDrawn {
        phase: PhaseId(2),
        draw: 40,
        commit: "c1".to_owned(),
        places: vec![
            LeapPlace {
                place: 1,
                at: at("read", 3, 4, true),
                code: "fn read() {\n}\n".to_owned(),
                last_changed: Some(LastChange {
                    commit: "c0".to_owned(),
                    item: Some(ItemId(7)),
                    goal: Some("read the store".to_owned()),
                    phase: Some(PhaseId(1)),
                }),
                risk: Some(Risk {
                    level: RiskLevel::High,
                    computed: Computed {
                        level: RiskLevel::Low,
                        signals: Vec::new(),
                    },
                    judged: Some(Judged {
                        level: RiskLevel::High,
                        why: "writes with no lock".to_owned(),
                        seat: "wren".to_owned(),
                    }),
                }),
                dependents: 3,
                spot_picks: vec![12, 30],
            },
            LeapPlace {
                place: 2,
                at: at("old", 9, 9, false),
                code: "fn old() {}\n".to_owned(),
                last_changed: Some(LastChange {
                    commit: "b9".to_owned(),
                    item: None,
                    goal: None,
                    phase: None,
                }),
                risk: None,
                dependents: 0,
                spot_picks: Vec::new(),
            },
        ],
    };
    assert_eq!(
        drawn(&leap),
        "leap 40 of P-2 at c1: 2 place(s)\n\
         \x20 say what is wrong at one: ris leap --answer \"what is wrong\" --draw 40 --place N [--about I-n]\n\
         \n\
         1. src/lib.rs:3-4 read (changed in the phase)\n\
         \x20  last changed by I-7 in P-1, at commit c0: read the store\n\
         \x20  risk: high (computed low; judged high by wren: writes with no lock); 3 file(s) depend on it\n\
         \x20  a spot check has drawn it (pick 12, 30); what it found is shown once you answer\n\
         \x20       3 | fn read() {\n\
         \x20       4 | }\n\
         \n\
         2. src/lib.rs:9-9 old (not changed in the phase)\n\
         \x20  last changed at commit b9, which is no item's\n\
         \x20  risk: none rated, the phase did not change the file; 0 file(s) depend on it\n\
         \x20  no spot check has drawn it\n\
         \x20       9 | fn old() {}"
    );
}

/// An answer says where its item went, then what each spot check that
/// drew the place found there, or that none drew it.
#[test]
fn an_answer_says_where_its_item_went_then_what_spot_checks_found() {
    let answer = |about: Option<ItemId>, spot: Vec<SpotReading>| LeapAnswered {
        goal: "wrong".to_owned(),
        draw: 40,
        place: 1,
        item: ItemId(9),
        about,
        phase: about.map(|_| PhaseId(2)),
        spot,
    };
    assert_eq!(
        answered(&answer(None, Vec::new())),
        "added I-9 to backlog\nno spot check has drawn this place"
    );
    let readings = vec![spot_reading(12, true, true), spot_reading(30, true, false)];
    assert_eq!(
        answered(&answer(Some(ItemId(7)), readings)),
        "added I-9 to P-2, about I-7\n\
         spot check 12 by wren found:\n  I-8 name it plainly\n\
         spot check 30 by wren found nothing here"
    );
}

/// A spot check that has not finished reading is never said to have
/// found nothing: it has found nothing yet, or what it has so far.
#[test]
fn an_unfinished_spot_check_has_found_nothing_yet() {
    let answer = LeapAnswered {
        goal: "wrong".to_owned(),
        draw: 40,
        place: 1,
        item: ItemId(9),
        about: None,
        phase: None,
        spot: vec![
            spot_reading(12, false, true),
            spot_reading(30, false, false),
        ],
    };
    assert_eq!(
        answered(&answer),
        "added I-9 to backlog\n\
         spot check 12 by wren has not finished reading, and has found so far:\n  \
         I-8 name it plainly\n\
         spot check 30 by wren has not finished reading, and has found nothing here yet"
    );
}

/// A reading by wren of pick `pick`, finished or not, that found I-8
/// or nothing.
fn spot_reading(pick: u64, finished: bool, found: bool) -> SpotReading {
    SpotReading {
        pick,
        seat: AgentName("wren".to_owned()),
        finished,
        found: found
            .then(|| FoundItem {
                item: ItemId(8),
                goal: "name it plainly".to_owned(),
            })
            .into_iter()
            .collect(),
    }
}
