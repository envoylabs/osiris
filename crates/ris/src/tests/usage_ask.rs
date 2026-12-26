use std::collections::BTreeMap;

use ris_core::command::{Command, Tag};
use ris_core::ids::{CommitHash, ItemId};

use super::*;
use crate::usage_windows::Window;
use crate::written;

/// The start of a run of `seat`, as `ris seat start` records it.
fn start(seat: &str) -> Command {
    Command::RunStart {
        seat: written::seat(seat),
        actor: Actor::Person,
        runner: written::text("codex"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    }
}

/// I-<item> handed over by `seat`, as `ris done` records it.
fn hand_over(item: u32, seat: &str) -> Command {
    Command::HandOver {
        item: ItemId(item),
        by: written::seat(seat),
        commit: CommitHash("abc".to_owned()),
    }
}

/// I-<item> released by `by`.
fn release(item: u32, by: Actor) -> Command {
    Command::Release {
        item: ItemId(item),
        by,
    }
}

/// An open phase with I-1 and I-2, rook's run started, and rook holding
/// I-1.
fn running() -> [Command; 5] {
    [
        written::open("usage"),
        written::add("one", Tag::Open),
        written::add("two", Tag::Open),
        start("rook"),
        written::claim(1, "rook"),
    ]
}

/// The position of the latest event of `l` that `is` picks.
fn seq_of(l: &crate::project::Loaded, is: impl Fn(&Structure) -> bool) -> u64 {
    l.log
        .iter()
        .rev()
        .find(|e| is(&e.structure))
        .map(|e| e.seq)
        .expect("the log holds the event")
}

/// rook's mark in `l`, from its run's start.
fn rooks_mark(l: &crate::project::Loaded) -> u64 {
    let seat = written::seat("rook");
    mark(&l.log, &seat, l.state.running[&seat])
}

#[test]
fn with_nothing_put_down_the_mark_is_the_runs_start() {
    let l = written::loaded(running());
    assert_eq!(
        rooks_mark(&l),
        seq_of(&l, |s| matches!(s, Structure::RunStarted { .. }))
    );
}

#[test]
fn handing_an_item_over_moves_the_seats_mark_and_not_anothers() {
    let l = written::loaded(
        running()
            .into_iter()
            .chain([written::claim(2, "wren"), hand_over(2, "wren")]),
    );
    assert_eq!(
        rooks_mark(&l),
        seq_of(&l, |s| matches!(s, Structure::RunStarted { .. })),
        "wren's hand-over is not rook's"
    );
    let l = written::after(l, [hand_over(1, "rook")]);
    assert_eq!(
        rooks_mark(&l),
        seq_of(&l, |s| matches!(s, Structure::ItemHandedOver { .. }))
    );
}

#[test]
fn releasing_an_item_moves_the_mark_where_the_seat_released_it() {
    let by_person = written::loaded(running().into_iter().chain([release(1, Actor::Person)]));
    assert_eq!(
        rooks_mark(&by_person),
        seq_of(&by_person, |s| matches!(s, Structure::RunStarted { .. })),
        "the person's release is not the seat's"
    );
    let by_rook = written::loaded(
        running()
            .into_iter()
            .chain([release(1, written::agent("rook"))]),
    );
    assert_eq!(
        rooks_mark(&by_rook),
        seq_of(&by_rook, |s| matches!(s, Structure::ItemReady { .. }))
    );
}

#[test]
fn an_item_the_seat_held_set_aside_moves_its_mark() {
    let l = written::loaded(running().into_iter().chain([written::raise(
        written::agent("rook"),
        Some(1),
        ris_core::primitives::DecisionClass::Substantive,
        "which way?",
        &["a", "b"],
    )]));
    assert_eq!(
        rooks_mark(&l),
        seq_of(&l, |s| matches!(s, Structure::ItemBlocked { .. }))
    );
}

#[test]
fn what_the_seat_put_down_before_its_run_started_does_not_move_the_mark() {
    let l = written::loaded([
        written::open("usage"),
        written::add("one", Tag::Open),
        written::claim(1, "rook"),
        hand_over(1, "rook"),
        start("rook"),
    ]);
    assert_eq!(
        rooks_mark(&l),
        seq_of(&l, |s| matches!(s, Structure::RunStarted { .. }))
    );
}

/// The windows the stand-in asker gives: a primary at 95%, resetting
/// far in the future.
fn high() -> Vec<Window> {
    vec![Window {
        name: "primary".to_owned(),
        used: 0.95,
        resets_at: Some(u64::MAX / 2),
        length_mins: Some(300),
    }]
}

/// A stand-in asker that answers [`high`].
fn answers(_program: &str, _bound: Duration) -> Result<Vec<Window>, String> {
    Ok(high())
}

/// A stand-in asker that answers with an error.
fn refuses(_program: &str, _bound: Duration) -> Result<Vec<Window>, String> {
    Err("the tool answered with an error: not logged in".to_owned())
}

/// A stand-in asker that answers a primary at 10%.
fn low(_program: &str, _bound: Duration) -> Result<Vec<Window>, String> {
    Ok(vec![Window {
        used: 0.10,
        ..high().into_iter().next().expect("one window")
    }])
}

#[test]
fn an_answer_becomes_the_seats_report_with_a_note_of_when_it_was_asked() {
    let root = crate::scratch::dir("usage-ask-answered");
    ask_once(&root, "rook", answers, "codex", 7);
    assert_eq!(
        usage_windows::latest(&root, "rook").map(|r| r.windows),
        Some(high())
    );
    assert_eq!(
        note(&root, "rook"),
        Some(Asked {
            at: 7,
            unread: None
        })
    );
}

#[test]
fn an_error_leaves_no_report_and_notes_the_tools_words() {
    let root = crate::scratch::dir("usage-ask-refused");
    ask_once(&root, "rook", answers, "codex", 3);
    ask_once(&root, "rook", refuses, "codex", 9);
    assert_eq!(
        usage_windows::latest(&root, "rook"),
        None,
        "the report before is not the latest"
    );
    assert_eq!(
        note(&root, "rook"),
        Some(Asked {
            at: 9,
            unread: Some("the tool answered with an error: not logged in".to_owned())
        })
    );
    let thresholds = BTreeMap::from([(
        "primary".to_owned(),
        crate::hold_back::Percent::parse("90%").expect("a share"),
    )]);
    assert_eq!(
        crate::hold_back::held(
            &thresholds,
            usage_windows::latest(&root, "rook").as_ref(),
            0
        ),
        None,
        "nothing holds the seat back"
    );
}

#[test]
fn a_claim_waits_for_the_asking_since_its_mark_and_not_the_note_before() {
    let root = crate::scratch::dir("usage-ask-awaited");
    // The asking before the mark found the seat near its limit.
    ask_once(&root, "rook", answers, "codex", 3);
    let asking = {
        let root = root.clone();
        std::thread::spawn(move || ask_once(&root, "rook", low, "codex", 5))
    };
    let found = noted_since(&root, "rook", 5, Instant::now() + crate::until::DEADLINE)
        .expect("the directory can be followed");
    asking.join().expect("the asking ends");
    assert_eq!(found.map(|n| n.at), Some(5));
    let thresholds = BTreeMap::from([(
        "primary".to_owned(),
        crate::hold_back::Percent::parse("90%").expect("a share"),
    )]);
    assert_eq!(
        crate::hold_back::held(
            &thresholds,
            usage_windows::latest(&root, "rook").as_ref(),
            0
        ),
        None,
        "the claim is held to the answer since its mark"
    );
}

#[test]
fn a_wait_with_no_asking_since_the_mark_ends_at_its_deadline_with_none() {
    let root = crate::scratch::dir("usage-ask-unanswered");
    ask_once(&root, "rook", answers, "codex", 3);
    assert_eq!(
        noted_since(&root, "rook", 5, Instant::now()).expect("the directory can be followed"),
        None
    );
}
