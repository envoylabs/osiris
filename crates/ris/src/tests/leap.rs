use super::*;
use crate::written::{after, loaded_with, open, seat, text};
use ris_core::command::Command;
use ris_core::ids::{Actor, CommitHash};

fn place(path: &str, function: &str, start: u64, end: u64) -> Place {
    Place {
        path: path.to_owned(),
        function: function.to_owned(),
        start,
        end,
        changed: false,
    }
}

/// A place's code is its lines, first to last, each with its newline.
#[test]
fn a_places_code_is_its_lines_first_to_last() {
    let tree = [(
        "src/lib.rs".to_owned(),
        "fn a() {}\nfn b() {\n    1\n}\nfn c() {}".to_owned(),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        code(&tree, &place("src/lib.rs", "b", 2, 4)),
        "fn b() {\n    1\n}\n"
    );
    assert_eq!(code(&tree, &place("src/lib.rs", "c", 5, 5)), "fn c() {}\n");
    assert_eq!(code(&tree, &place("src/gone.rs", "d", 1, 1)), "");
}

/// Of the commits blame names, the one with the latest committer time;
/// a line of the file that looks like a commit is not one, and a line
/// not committed yet names none.
#[test]
fn the_latest_commit_blamed_is_the_last_to_change_a_line() {
    let older = "a".repeat(40);
    let newer = "b".repeat(40);
    let zeros = "0".repeat(40);
    let lookalike = "c".repeat(40);
    let blame = format!(
        "{older} 1 1 1\nauthor x\ncommitter-time 100\nfilename f.rs\n\t{lookalike} 1 1\n\
         {newer} 2 2 1\ncommitter-time 300\nfilename f.rs\n\tline two\n\
         {zeros} 3 3 1\ncommitter-time 900\nfilename f.rs\n\tline three\n\
         {older} 4 4 1\nfilename f.rs\n\tline four\n"
    );
    assert_eq!(latest_blamed(&blame), Some(newer.as_str()));
    assert_eq!(latest_blamed(""), None);
}

/// A spot check that drew a function is a reading of it, with what its
/// findings at that place added; a function no pick drew has none.
#[test]
fn a_spot_reading_is_a_pick_that_drew_the_function_with_its_findings() {
    let drawn = serde_json::to_string(&[
        place("src/lib.rs", "a", 1, 1),
        place("src/lib.rs", "b", 2, 4),
    ])
    .unwrap();
    let l = after(
        loaded_with(crate::config::SpotScope::Codebase, [open("the work")]),
        [
            Command::SpotPick {
                by: seat("wren"),
                phase: PhaseId(1),
                previous: None,
                tip: CommitHash("c1".to_owned()),
                places: text(&drawn),
                count: 2,
            },
            Command::SpotFinding {
                by: seat("wren"),
                phase: PhaseId(1),
                pick: 2,
                place: 2,
                about: None,
                goal: text("b says too little"),
                checks: Vec::new(),
            },
        ],
    );
    let b = spot_reads(&l, &place("src/lib.rs", "b", 2, 4));
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].pick, b[0].seat.0.as_str()), (2, "wren"));
    assert_eq!(
        b[0].found
            .iter()
            .map(|f| (f.item, f.goal.as_str()))
            .collect::<Vec<_>>(),
        [(ItemId(1), "b says too little")]
    );
    let a = spot_reads(&l, &place("src/lib.rs", "a", 1, 1));
    assert!(a[0].found.is_empty());
    assert!(spot_reads(&l, &place("src/main.rs", "a", 1, 1)).is_empty());
}

/// A spot check has finished reading only once a spot-check review is
/// recorded for its phase after its pick: with none, or with one only
/// before the pick, it has not, whatever it has found.
#[test]
fn a_spot_reading_is_finished_only_by_a_review_after_its_pick() {
    let drawn = serde_json::to_string(&[place("src/lib.rs", "a", 1, 1)]).unwrap();
    let pick = |previous: Option<u64>| Command::SpotPick {
        by: seat("wren"),
        phase: PhaseId(1),
        previous,
        tip: CommitHash("c1".to_owned()),
        places: text(&drawn),
        count: 1,
    };
    let review = Command::RecordReview {
        by: seat("wren"),
        kind: ris_core::primitives::ReviewKind::SpotCheck,
        tip: Some(CommitHash("c1".to_owned())),
        raised: Vec::new(),
    };
    let finished = |l: &Loaded| {
        spot_reads(l, &place("src/lib.rs", "a", 1, 1))
            .iter()
            .map(|r| (r.pick, r.finished))
            .collect::<Vec<_>>()
    };
    let picked = after(
        loaded_with(crate::config::SpotScope::Codebase, [open("the work")]),
        [pick(None)],
    );
    assert_eq!(finished(&picked), [(2, false)]);
    let reviewed = after(picked, [review]);
    assert_eq!(finished(&reviewed), [(2, true)]);
    let picked_again = after(reviewed, [pick(Some(2))]);
    assert_eq!(finished(&picked_again), [(2, true), (4, false)]);
}

/// What the person answered at a place of a leap is each answer there
/// in its order, the item of one that said what is wrong, and with them
/// what the spot checks that drew the place found; a place not answered
/// has neither, though a spot check drew it and found fault there.
#[test]
fn a_place_s_answers_are_the_person_s_in_order_and_only_then_the_spot_checks() {
    let places = [
        place("src/lib.rs", "a", 1, 1),
        place("src/lib.rs", "b", 2, 4),
    ];
    let drawn = serde_json::to_string(&places).unwrap();
    let nothing = |draw, place| Command::LeapNothingWrong {
        by: Actor::Person,
        phase: PhaseId(1),
        draw,
        place,
    };
    let l = after(
        loaded_with(crate::config::SpotScope::Codebase, [open("the work")]),
        [
            Command::SpotPick {
                by: seat("wren"),
                phase: PhaseId(1),
                previous: None,
                tip: CommitHash("c1".to_owned()),
                places: text(&drawn),
                count: 2,
            },
            Command::SpotFinding {
                by: seat("wren"),
                phase: PhaseId(1),
                pick: 2,
                place: 1,
                about: None,
                goal: text("a says too little"),
                checks: Vec::new(),
            },
            Command::LeapDraw {
                by: Actor::Person,
                phase: PhaseId(1),
                tip: CommitHash("c1".to_owned()),
                places: text(&drawn),
                count: 2,
            },
        ],
    );
    let draw = l.log.last().unwrap().seq;
    let leap = LeapDrawn {
        phase: PhaseId(1),
        draw,
        commit: "c1".to_owned(),
        places: places
            .iter()
            .zip(1..)
            .map(|(at, place)| LeapPlace {
                place,
                at: at.clone(),
                code: String::new(),
                last_changed: None,
                risk: None,
                dependents: 0,
                spot_picks: Vec::new(),
            })
            .collect(),
    };
    let none = answered(&l, &leap);
    assert!(none.iter().all(|a| a.said.is_empty() && a.spot.is_empty()));

    let l = after(
        l,
        [
            nothing(draw, 2),
            Command::LeapAnswer {
                by: Actor::Person,
                phase: PhaseId(1),
                draw,
                place: 2,
                about: None,
                goal: text("b reads badly"),
                checks: Vec::new(),
            },
        ],
    );
    let [a, b] = &answered(&l, &leap)[..] else {
        panic!("two places are answered for");
    };
    assert!(a.said.is_empty() && a.spot.is_empty(), "{a:?}");
    let [Said::NothingWrong, Said::Wrong(found)] = &b.said[..] else {
        panic!("nothing wrong, then what is: {:?}", b.said);
    };
    assert_eq!(found.goal, "b reads badly");
    assert_eq!(
        b.spot.iter().map(|r| r.pick).collect::<Vec<_>>(),
        [2],
        "{b:?}"
    );
    assert!(b.spot[0].found.is_empty());
}

/// A phase's leaps count their draws, the places drawn, the places
/// answered, each once however often, and the items the answers added;
/// another phase's are not counted.
#[test]
fn a_phases_leaps_count_draws_places_answers_and_items() {
    let nothing = |draw, place| Command::LeapNothingWrong {
        by: Actor::Person,
        phase: PhaseId(1),
        draw,
        place,
    };
    let leap = |count| Command::LeapDraw {
        by: Actor::Person,
        phase: PhaseId(1),
        tip: CommitHash("c1".to_owned()),
        places: text("[]"),
        count,
    };
    let l = after(
        loaded_with(crate::config::SpotScope::Codebase, [open("the work")]),
        [
            leap(2),
            leap(3),
            Command::LeapAnswer {
                by: Actor::Person,
                phase: PhaseId(1),
                draw: 2,
                place: 1,
                about: None,
                goal: text("wrong"),
                checks: Vec::new(),
            },
            // The same place again, and two places of the other leap.
            nothing(2, 1),
            nothing(3, 1),
            nothing(3, 2),
        ],
    );
    assert_eq!(
        totals(&l, PhaseId(1)),
        LeapTotals {
            draws: 2,
            places: 5,
            items: 1,
            answered: 3
        }
    );
    assert_eq!(
        totals(&l, PhaseId(2)),
        LeapTotals {
            draws: 0,
            places: 0,
            items: 0,
            answered: 0
        }
    );
}
