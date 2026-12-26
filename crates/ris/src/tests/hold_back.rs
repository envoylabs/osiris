use ris_core::command::{Command, Tag};
use ris_core::ids::{CommitHash, ItemId};
use ris_core::primitives::MergeReason;

use super::*;
use crate::usage_windows::Window;
use crate::written;

/// 2026-12-24 20:10 UTC, in milliseconds since the Unix epoch.
const EIGHT_TEN_PM: u64 = 1_798_143_000_000;
/// 2026-12-28 09:00 UTC, in milliseconds since the Unix epoch.
const MONDAY_NINE_AM: u64 = 1_798_448_400_000;
/// 2026-12-24 18:54 UTC, before both resets.
const BEFORE: u64 = 1_798_138_490_000;

fn window(name: &str, used: f64, resets_at: Option<u64>) -> Window {
    Window {
        name: name.to_owned(),
        used,
        resets_at,
        length_mins: None,
    }
}

/// A report read at `BEFORE` of a five-hour window at `five_hour` used,
/// resetting at 20:10, and a seven-day one at `seven_day`, resetting the
/// Monday after.
fn report(five_hour: f64, seven_day: f64) -> Report {
    Report {
        read_at: BEFORE,
        windows: vec![
            window("five_hour", five_hour, Some(EIGHT_TEN_PM)),
            window("seven_day", seven_day, Some(MONDAY_NINE_AM)),
        ],
    }
}

fn percent(text: &str) -> Percent {
    Percent::parse(text).unwrap()
}

fn thresholds(set: &[(&str, &str)]) -> BTreeMap<String, Percent> {
    set.iter()
        .map(|(window, share)| ((*window).to_owned(), percent(share)))
        .collect()
}

#[test]
fn a_percentage_is_a_whole_number_to_100_with_its_sign() {
    assert_eq!(percent("90%").get(), 90);
    assert_eq!(percent("0%").get(), 0);
    assert_eq!(percent("100%").get(), 100);
    assert_eq!(percent("90%").to_string(), "90%");
    for not in ["90", "101%", "-5%", "9.5%", "%", "ninety%", " 90%"] {
        assert_eq!(
            Percent::parse(not),
            Err(format!(
                "`{not}` is not a percentage: write a whole number from 0 to 100 \
                 followed by %, as \"90%\""
            )),
            "{not}"
        );
    }
}

#[test]
fn a_threshold_argument_names_a_window_and_a_share() {
    assert_eq!(
        threshold_arg("five_hour=90%"),
        Ok(("five_hour".to_owned(), percent("90%")))
    );
    assert_eq!(
        threshold_arg("five_hour"),
        Err("`five_hour` names no share: write <window>=<N%>, as five_hour=90%".to_owned())
    );
    assert_eq!(
        threshold_arg("=90%"),
        Err("`=90%` names no window: write <window>=<N%>, as five_hour=90%".to_owned())
    );
    assert!(threshold_arg("five_hour=90").is_err());
}

#[test]
fn below_its_threshold_a_seat_does_not_hold_back() {
    let set = thresholds(&[("five_hour", "90%")]);
    assert_eq!(held(&set, Some(&report(0.89, 0.1)), BEFORE), None);
}

#[test]
fn at_its_threshold_a_seat_holds_back_until_the_window_resets() {
    let set = thresholds(&[("five_hour", "90%")]);
    let at = Held {
        windows: vec![Holding {
            window: "five_hour".to_owned(),
            used: 90,
            threshold: percent("90%"),
            resets_at: EIGHT_TEN_PM,
        }],
        until: EIGHT_TEN_PM,
    };
    assert_eq!(held(&set, Some(&report(0.9, 0.1)), BEFORE), Some(at));
    // A share is a fraction whose percentage is not exact in floating
    // point (0.29 * 100 is 28.999...), and is rounded before it is held
    // to the threshold.
    let set = thresholds(&[("five_hour", "29%")]);
    assert!(held(&set, Some(&report(0.29, 0.1)), BEFORE).is_some());
}

#[test]
fn a_share_holds_nothing_back_once_its_window_has_reset() {
    let set = thresholds(&[("five_hour", "90%")]);
    assert_eq!(held(&set, Some(&report(0.95, 0.1)), EIGHT_TEN_PM), None);
    assert_eq!(held(&set, Some(&report(0.95, 0.1)), EIGHT_TEN_PM + 1), None);
}

#[test]
fn a_seat_with_no_threshold_never_holds_back() {
    let none = BTreeMap::new();
    assert_eq!(held(&none, Some(&report(1.0, 1.0)), BEFORE), None);
}

#[test]
fn a_threshold_whose_window_is_not_reported_holds_nothing_back() {
    let set = thresholds(&[("seven_day_opus", "10%")]);
    assert_eq!(held(&set, Some(&report(1.0, 1.0)), BEFORE), None);
    assert_eq!(held(&set, None, BEFORE), None, "no report at all");
    assert_eq!(unmatched(&set, Some(&report(1.0, 1.0))), ["seven_day_opus"]);
    assert_eq!(unmatched(&set, None), ["seven_day_opus"]);
    let both = thresholds(&[("five_hour", "90%"), ("seven_day_opus", "10%")]);
    assert_eq!(
        unmatched(&both, Some(&report(0.1, 0.1))),
        ["seven_day_opus"]
    );
}

#[test]
fn a_window_with_no_reset_holds_nothing_back() {
    let set = thresholds(&[("five_hour", "90%")]);
    let unreset = Report {
        read_at: BEFORE,
        windows: vec![window("five_hour", 0.95, None)],
    };
    assert_eq!(held(&set, Some(&unreset), BEFORE), None);
}

#[test]
fn several_windows_hold_a_seat_until_the_last_of_their_resets() {
    let set = thresholds(&[("five_hour", "90%"), ("seven_day", "40%")]);
    let h = held(&set, Some(&report(0.95, 0.41)), BEFORE).unwrap();
    assert_eq!(
        h.windows
            .iter()
            .map(|w| w.window.as_str())
            .collect::<Vec<_>>(),
        ["five_hour", "seven_day"]
    );
    assert_eq!(h.until, MONDAY_NINE_AM);
    // Once the five-hour window resets the seven-day one still holds it.
    let later = held(&set, Some(&report(0.95, 0.41)), EIGHT_TEN_PM).unwrap();
    assert_eq!(later.until, MONDAY_NINE_AM);
    assert_eq!(later.windows.len(), 1);
    assert_eq!(
        said(&h),
        "held back near its usage limit: five_hour 95% used, at its threshold of 90%, \
         resets 2026-12-24 20:10 UTC; seven_day 41% used, at its threshold of 40%, \
         resets 2026-12-28 09:00 UTC"
    );
}

#[test]
fn thresholds_are_said_with_those_that_have_nothing_to_compare_with() {
    assert_eq!(thresholds_said(&BTreeMap::new(), None), None);
    let both = thresholds(&[("five_hour", "90%"), ("seven_day_opus", "10%")]);
    assert_eq!(
        thresholds_said(&both, Some(&report(0.1, 0.1))).as_deref(),
        Some(
            "holds back at five_hour at 90%, seven_day_opus at 10%; not in its tool's \
             report, so nothing to be compared with: seven_day_opus"
        )
    );
    let one = thresholds(&[("five_hour", "90%")]);
    assert_eq!(
        thresholds_said(&one, Some(&report(0.1, 0.1))).as_deref(),
        Some("holds back at five_hour at 90%")
    );
}

/// I-1 handed over by rook at a commit, as `ris done` records it.
fn handed_over() -> Command {
    Command::HandOver {
        item: ItemId(1),
        by: written::seat("rook"),
        commit: CommitHash("abc".to_owned()),
    }
}

/// A seat that holds back is started for an item that waits for it, and
/// for no other: one it has claimed, one it finished whose merge was
/// refused, and one it handed over whose merge left the line of merges,
/// which only its next hand-over asks for again; but not one handed over
/// with no failure recorded since, which waits for its checks and its
/// merge and needs nothing of the seat. A seat with nothing in hand is
/// started for nothing.
#[test]
fn a_held_seat_is_started_for_an_item_that_waits_for_it_and_not_for_one_handed_over() {
    let rook = written::seat("rook");
    let claimed = written::loaded([
        written::open("limits"),
        written::add("the runner", Tag::Open),
        written::claim(1, "rook"),
    ]);
    assert!(finishes(&claimed, &rook));
    assert!(!finishes(&claimed, &written::seat("kite")));
    let waiting = written::after(claimed, [handed_over(), written::done(1, "rook")]);
    assert!(!finishes(&waiting, &rook));
    let refused = written::after(
        waiting,
        [Command::MergeRefused {
            item: ItemId(1),
            reason: MergeReason::Check,
        }],
    );
    assert!(finishes(&refused, &rook));
    let again = written::after(refused, [handed_over()]);
    assert!(!finishes(&again, &rook));
    let left = written::after(again, [Command::MergeLeft { item: ItemId(1) }]);
    assert!(finishes(&left, &rook));
    let asked_again = written::after(left, [handed_over()]);
    assert!(!finishes(&asked_again, &rook));
}
