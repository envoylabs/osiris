use super::*;

/// A push as recorded is measured from the phase's close: a time before
/// the close was recorded is not known, and one recorded by hand names
/// no branch. What `ris phase open` says of each is one line.
#[test]
fn a_push_is_measured_from_the_close_and_said_with_how_it_was_learned() {
    use crate::written::{loaded, open};
    let l = loaded([open("the work"), Command::PhaseClose]);
    let p1 = PhaseId(1);
    let closed = closed_at(&l, p1).expect("the close is in the log");

    let later = recorded(
        &l,
        p1,
        Some("refs/remotes/origin/main".to_owned()),
        closed + 120_000,
        PushSource::Pushed,
    );
    assert_eq!(later.after_close_ms, Some(120_000));
    assert_eq!(later.branch.as_deref(), Some("refs/remotes/origin/main"));
    let said = crate::render::push::recorded(&later);
    assert!(
        said.starts_with("recorded P-1's push to origin/main, ")
            && said.ends_with(" after its close: pushed from this checkout"),
        "{said}"
    );

    // Merged on the remote and fetched before the close.
    let before = recorded(&l, p1, None, closed - 1, PushSource::Fetched);
    assert_eq!(before.after_close_ms, None);
    assert!(
        crate::render::push::recorded(&before)
            .ends_with("before its close was recorded: seen by a fetch")
    );

    let by_hand = recorded(&l, p1, None, closed + 1, PushSource::ByHand);
    assert_eq!(by_hand.branch, None);
    assert!(crate::render::push::recorded(&by_hand).ends_with(": recorded by hand"));
}

/// The ref `[push]` reads is the one it names, where it names a remote
/// and a branch, with no git asked.
#[test]
fn a_remote_and_branch_named_in_the_configuration_are_read_without_an_upstream() {
    let config = Config::parse(
        "denylist = [\"example client\"]\n[push]\nrecord = \"reflog\"\nremote = \"origin\"\nbranch = \"main\"\n",
    )
    .expect("the configuration parses");
    assert_eq!(
        tracking_ref(Path::new("no-repository-here"), &config).as_deref(),
        Some("refs/remotes/origin/main")
    );
}

/// With `[push]` off, as a project starts, nothing is read or recorded.
#[test]
fn with_the_key_off_nothing_is_read_or_recorded() {
    let dir = std::env::temp_dir().join(format!("ris-push-off-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so `look`, which may record, takes its
    // project so.
    let mut p = Project::init(&dir, false).unwrap();
    assert_eq!(p.config.push.record, PushRecord::Off);
    let look = look(&mut p).unwrap();
    assert!(look.recorded.is_empty());
    assert_eq!(look.not_read, None);
    let _ = std::fs::remove_dir_all(&dir);
}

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
