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
         \x20 or that nothing is: ris leap --nothing-wrong --draw 40 --place N\n\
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

/// A leap of one place, no commit blamed for it, in a file the phase
/// did not change.
fn one_place() -> LeapDrawn {
    LeapDrawn {
        phase: PhaseId(2),
        draw: 40,
        commit: "c1".to_owned(),
        places: vec![LeapPlace {
            place: 1,
            at: at("old", 9, 9, false),
            code: "fn old() {}\n".to_owned(),
            last_changed: None,
            risk: None,
            dependents: 0,
            spot_picks: Vec::new(),
        }],
    }
}

/// A leap shown in the window prints its head, the command that answers
/// it and which window shows it, and none of its places.
#[test]
fn a_leap_shown_in_the_window_prints_its_head_and_how_the_window_went() {
    assert_eq!(
        in_window(&one_place(), &Shown::AlreadyOpen),
        "leap 40 of P-2 at c1: 1 place(s)\n\
         \x20 say what is wrong at one: ris leap --answer \"what is wrong\" --draw 40 --place N [--about I-n]\n\
         \x20 or that nothing is: ris leap --nothing-wrong --draw 40 --place N\n\
         the window on the work is already open: its Leap view shows this leap"
    );
    assert_eq!(
        in_window(&one_place(), &Shown::Opened),
        "leap 40 of P-2 at c1: 1 place(s)\n\
         \x20 say what is wrong at one: ris leap --answer \"what is wrong\" --draw 40 --place N [--about I-n]\n\
         \x20 or that nothing is: ris leap --nothing-wrong --draw 40 --place N\n\
         opened the window on the work on its Leap view, which shows this leap; \
         it stays until you close it"
    );
}

/// Where no window opened, the leap is printed whole under the first
/// line of why: its draw is recorded and no command prints it again, so
/// nothing advises drawing another.
#[test]
fn a_leap_whose_window_did_not_open_is_printed_under_why() {
    let leap = one_place();
    let text = in_window(
        &leap,
        &Shown::NotOpened("no display\nmore of why".to_owned()),
    );
    assert_eq!(
        text,
        format!(
            "the window on the work did not open: no display\n{}",
            drawn(&leap)
        )
    );
    assert!(text.contains("\n1. src/lib.rs:9-9 old (not changed in the phase)\n"));
    assert!(text.contains("       9 | fn old() {}"));
    assert!(!text.contains("ris leap --list"));
}

/// The Leap view's document carries the leap as it is, and for each
/// place the lines a printed leap has for it, each of them in what
/// `drawn` prints: the view writes no words of its own about a place.
/// The command that answers a place carries its number.
#[test]
fn the_view_s_document_carries_the_words_a_printed_leap_has() {
    let leap = one_place();
    let printed = drawn(&leap);
    let colours: BTreeMap<String, LineColours> = [(
        "src/lib.rs".to_owned(),
        LineColours {
            old: BTreeMap::new(),
            new: [(9, vec![(0, 2, crate::colour::TokenKind::Keyword)])]
                .into_iter()
                .collect(),
        },
    )]
    .into_iter()
    .collect();
    let doc = view(Some(PhaseId(2)), Some((leap, colours.clone())), &[], 7);
    assert_eq!(doc.line, "leap 40 of P-2 at c1: 1 place(s)");
    assert_eq!(doc.leap.as_ref().map(|l| l.draw), Some(40));
    assert_eq!(doc.colours, colours);
    assert_eq!((doc.built_at, doc.look_error), (7, None));
    let [shown] = &doc.shown[..] else {
        panic!("one place is shown: {:?}", doc.shown);
    };
    assert_eq!(
        shown.heading,
        "1. src/lib.rs:9-9 old (not changed in the phase)"
    );
    assert_eq!(
        shown.orientation,
        [
            "last changed: git names no commit",
            "risk: none rated, the phase did not change the file; 0 file(s) depend on it",
            "no spot check has drawn it",
        ]
    );
    for line in std::iter::once(&shown.heading).chain(&shown.orientation) {
        assert!(printed.contains(line.as_str()), "{line} is printed");
    }
    assert_eq!(
        shown.answer,
        "ris leap --answer \"what is wrong\" --draw 40 --place 1 [--about I-n]"
    );
    assert_eq!(
        shown.nothing_wrong,
        "ris leap --nothing-wrong --draw 40 --place 1"
    );
    assert_eq!(shown.answered, [""; 0]);
}

/// That nothing is wrong is said as recorded for its place, then what
/// each spot check that drew the place found there, or that none did.
#[test]
fn nothing_wrong_says_its_place_then_what_spot_checks_found() {
    let nothing = |spot| LeapNothingWrong {
        draw: 40,
        place: 2,
        spot,
    };
    assert_eq!(
        nothing_wrong(&nothing(Vec::new())),
        "recorded that nothing is wrong at place 2 of leap 40\n\
         no spot check has drawn this place"
    );
    assert_eq!(
        nothing_wrong(&nothing(vec![spot_reading(12, true, true)])),
        "recorded that nothing is wrong at place 2 of leap 40\n\
         spot check 12 by wren found:\n  I-8 name it plainly"
    );
}

/// A place of the view's document says what the person answered there,
/// each answer in its order, and after them what the spot checks found:
/// a place not answered says neither, whatever a spot check found.
#[test]
fn the_view_s_document_says_what_was_answered_at_a_place_and_only_then_the_spot_checks() {
    let said = |said: Vec<Said>| {
        let answers = [Answered {
            spot: if said.is_empty() {
                Vec::new()
            } else {
                vec![spot_reading(12, true, true)]
            },
            said,
        }];
        let doc = view(
            Some(PhaseId(2)),
            Some((one_place(), BTreeMap::new())),
            &answers,
            7,
        );
        doc.shown[0].answered.clone()
    };
    assert_eq!(said(Vec::new()), [""; 0]);
    assert_eq!(
        said(vec![
            Said::NothingWrong,
            Said::Wrong(FoundItem {
                item: ItemId(9),
                goal: "it reads badly".to_owned(),
            }),
        ]),
        [
            "you said nothing is wrong here",
            "you said what is wrong here: I-9 it reads badly",
            "spot check 12 by wren found:\n  I-8 name it plainly",
        ]
    );
}

/// With no leap to show, the document says so, and what draws one: in
/// the open phase, or that none is open.
#[test]
fn with_no_leap_the_view_s_document_says_so() {
    let none = view(Some(PhaseId(2)), None, &[], 7);
    assert_eq!(
        none.line,
        "no leap has been drawn in P-2: `ris leap` draws one and shows it here"
    );
    assert!(none.leap.is_none() && none.shown.is_empty() && none.colours.is_empty());
    assert_eq!(
        view(None, None, &[], 7).line,
        "no phase is open, and a leap is drawn in the open phase"
    );
}
