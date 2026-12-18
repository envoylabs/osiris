use super::*;

fn entry(commit: &str, at_secs: u64, by_push: bool) -> Entry {
    Entry {
        commit: commit.to_owned(),
        at_secs,
        by_push,
    }
}

#[test]
fn a_reflog_is_read_newest_first_with_its_times_and_what_moved_it() {
    let text = "ccc\torigin/main@{1700000300}\tupdate by push\n\
                bbb\torigin/main@{1700000200}\tfetch: fast-forward\n\
                not a reflog line\n\
                aaa\trefs/remotes/origin/main@{1700000100}\tfetch origin: storing head\n";
    assert_eq!(
        reflog_entries(text),
        [
            entry("ccc", 1_700_000_300, true),
            entry("bbb", 1_700_000_200, false),
            entry("aaa", 1_700_000_100, false),
        ]
    );
}

#[test]
fn the_push_is_the_oldest_move_that_holds_the_commit() {
    let reflog = [
        entry("d", 400, false),
        entry("c", 300, true),
        entry("b", 200, false),
        entry("a", 100, false),
    ];
    // The commit arrived with c, by a push; d, later, still holds it.
    let holds = |at: &str| at == "c" || at == "d";
    assert_eq!(arrival(&reflog, holds), Some((300_000, PushSource::Pushed)));
    // Arrived with d, by a fetch.
    assert_eq!(
        arrival(&reflog, |at| at == "d"),
        Some((400_000, PushSource::Fetched))
    );
}

#[test]
fn a_commit_every_entry_holds_arrived_before_the_reflog_shows() {
    let reflog = [entry("b", 200, true), entry("a", 100, true)];
    assert_eq!(arrival(&reflog, |_| true), None);
    assert_eq!(arrival(&[], |_| true), None);
}

#[test]
fn the_walk_stops_at_the_first_entry_without_the_commit() {
    let reflog = [
        entry("c", 300, true),
        entry("b", 200, false),
        entry("a", 100, false),
    ];
    let mut asked = Vec::new();
    let found = arrival(&reflog, |at| {
        asked.push(at.to_owned());
        at == "c"
    });
    assert_eq!(found, Some((300_000, PushSource::Pushed)));
    assert_eq!(asked, ["c", "b"], "the older entries are not read");
}

#[test]
fn a_time_is_read_with_its_offset_and_refused_without_one() {
    assert_eq!(parse_time("1970-01-01T00:00:00Z"), Ok(0));
    assert_eq!(parse_time("2023-11-14T22:13:20Z"), Ok(1_700_000_000_000));
    assert_eq!(
        parse_time("2023-11-14T23:13:20.5+01:00"),
        Ok(1_700_000_000_500)
    );
    assert_eq!(parse_time("2000-03-01T00:00:00Z"), Ok(951_868_800_000));
    for wrong in [
        "2023-11-14T22:13:20",
        "2023-11-14",
        "yesterday",
        "1969-12-31T23:59:59Z",
    ] {
        assert!(parse_time(wrong).is_err(), "{wrong}");
    }
}
