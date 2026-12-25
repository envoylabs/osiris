use super::*;

/// 2026-12-24 20:10 UTC, in milliseconds since the Unix epoch.
const EIGHT_TEN_PM: u64 = 1_798_143_000_000;

/// A report read at 18:54 that day, of a window that resets at 20:10
/// and one whose tool gave no reset.
fn report() -> Report {
    Report {
        read_at: 1_798_138_490_000,
        windows: vec![
            Window {
                name: "five_hour".to_owned(),
                used: 0.37,
                resets_at: Some(EIGHT_TEN_PM),
                length_mins: None,
            },
            Window {
                name: "seven_day_overage_included".to_owned(),
                used: 1.01,
                resets_at: None,
                length_mins: None,
            },
        ],
    }
}

#[test]
fn a_report_is_said_by_the_tools_names_with_when_it_was_read() {
    assert_eq!(
        said(&report()),
        "usage as its tool said at 2026-12-24 18:54 UTC: \
         five_hour 37% used, resets 2026-12-24 20:10 UTC; \
         seven_day_overage_included 101% used, no reset given"
    );
}

#[test]
fn a_window_whose_tool_gave_its_length_is_said_with_it() {
    let r = Report {
        read_at: 1_798_138_490_000,
        windows: vec![Window {
            name: "primary".to_owned(),
            used: 0.42,
            resets_at: Some(EIGHT_TEN_PM),
            length_mins: Some(300),
        }],
    };
    assert_eq!(
        said(&r),
        "usage as its tool said at 2026-12-24 18:54 UTC: \
         primary (300-minute window) 42% used, resets 2026-12-24 20:10 UTC"
    );
}

#[test]
fn a_share_on_a_half_percent_is_said_with_the_figure_its_hold_gives() {
    // 0.125 is exact in binary, so its percentage is exactly 12.5: a tie,
    // which the hold rounds up to 13 and which a formatter rounding a tie
    // to even would print as 12.
    let r = Report {
        read_at: 1_798_138_490_000,
        windows: vec![Window {
            name: "five_hour".to_owned(),
            used: 0.125,
            resets_at: Some(EIGHT_TEN_PM),
            length_mins: None,
        }],
    };
    let at_13 = std::iter::once((
        "five_hour".to_owned(),
        crate::hold_back::Percent::parse("13%").unwrap(),
    ))
    .collect();
    let hold = crate::hold_back::held(&at_13, Some(&r), r.read_at).expect("13% holds it back");
    assert_eq!(
        crate::hold_back::said(&hold),
        "held back near its usage limit: five_hour 13% used, at its threshold of 13%, \
         resets 2026-12-24 20:10 UTC"
    );
    assert_eq!(
        said(&r),
        "usage as its tool said at 2026-12-24 18:54 UTC: \
         five_hour 13% used, resets 2026-12-24 20:10 UTC"
    );
    assert_eq!(whole_percent(-0.2), 0, "a share below nothing is nothing");
}

#[test]
fn a_window_with_no_length_is_written_without_the_key() {
    let json = serde_json::to_value(&report().windows[0]).expect("a window is JSON");
    assert_eq!(json.get("length_mins"), None, "{json}");
    let back: Window = serde_json::from_value(json).expect("and reads back");
    assert_eq!(back, report().windows[0]);
}

#[test]
fn a_kept_report_is_the_seats_latest_and_replaces_the_one_before() {
    let root = crate::scratch::dir("usage-windows-kept");
    assert_eq!(latest(&root, "heron"), None, "nothing reported yet");
    let first = Report {
        read_at: 1,
        windows: Vec::new(),
    };
    keep(&root, "heron", &first);
    keep(&root, "heron", &report());
    assert_eq!(latest(&root, "heron"), Some(report()));
    assert_eq!(latest(&root, "wren"), None, "a report is its seat's own");
}

#[test]
fn a_forgotten_report_leaves_the_seat_with_none_and_the_others_theirs() {
    let root = crate::scratch::dir("usage-windows-forgotten");
    keep(&root, "heron", &report());
    keep(&root, "wren", &report());
    forget(&root, "heron");
    assert_eq!(latest(&root, "heron"), None);
    assert_eq!(latest(&root, "wren"), Some(report()));
    forget(&root, "heron");
    assert_eq!(latest(&root, "heron"), None, "forgetting none is no fault");
}
