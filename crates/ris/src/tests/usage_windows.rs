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
            },
            Window {
                name: "seven_day_overage_included".to_owned(),
                used: 1.01,
                resets_at: None,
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
