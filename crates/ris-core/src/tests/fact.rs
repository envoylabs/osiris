use super::*;

/// A repository whose one file, `src/a.rs`, has three lines, and a
/// store whose one piece of evidence begins `abcdef01`.
fn read(how: &str) -> Option<Check> {
    check::<()>(
        how,
        |path| Ok((path == "src/a.rs").then_some(3)),
        |start| {
            Ok(match "abcdef0123".starts_with(start) {
                true => Stored::One,
                false => Stored::None,
            })
        },
    )
    .unwrap()
}

/// A lookup that fails is the check's error, not a thing found missing.
#[test]
fn a_lookup_that_fails_is_the_checks_error() {
    let failing = |how: &str| {
        check(
            how,
            |_| Err("git failed"),
            |_| Err("the store cannot be read"),
        )
    };
    assert_eq!(failing("src/a.rs:1"), Err("git failed"));
    assert_eq!(failing("E-abcdef01"), Err("the store cannot be read"));
    assert_eq!(
        failing("I-7"),
        Ok(Some(Check::Item(ItemId(7)))),
        "a check that looks nothing up does not fail"
    );
    assert_eq!(failing("read the code"), Ok(None));
}

#[test]
fn a_check_is_read_from_each_of_its_forms() {
    assert_eq!(
        read("src/a.rs:2"),
        Some(Check::Place {
            path: "src/a.rs".into(),
            line: 2,
            lines: Some(3)
        })
    );
    assert_eq!(
        read("src/b.rs:2"),
        Some(Check::Place {
            path: "src/b.rs".into(),
            line: 2,
            lines: None
        }),
        "a path the repository does not hold is read, and found missing later"
    );
    assert_eq!(read("event 12"), Some(Check::Event(12)));
    assert_eq!(read("I-7"), Some(Check::Item(ItemId(7))));
    assert_eq!(read(" D-4 "), Some(Check::Decision(DecisionId(4))));
    assert_eq!(read("M-12"), Some(Check::Message(MessageId(12))));
    assert_eq!(
        read("E-ABCDEF01"),
        Some(Check::Evidence {
            start: "abcdef01".into(),
            stored: Stored::One
        })
    );
    assert_eq!(read("ran cargo test -p ris | tail"), Some(Check::Ran));
}

#[test]
fn a_check_in_none_of_the_forms_is_not_read() {
    for how in [
        "",
        "read the code",
        "i7",
        "I7",
        "E-abc",
        "event twelve",
        "ran ",
        "src/a.rs",
        "src/a.rs:0",
        "src/a.rs:x",
        "/abs/a.rs:1",
        "../a.rs:1",
        "my file.rs:1",
    ] {
        assert_eq!(read(how), None, "{how:?}");
    }
}

/// What a place, an event and a piece of evidence cite is found missing
/// where it is not there; the ids are looked up in the log, as the
/// tests of `ris decision explain` in `tests/command.rs` show.
#[test]
fn what_a_check_cites_is_found_or_missing() {
    let state = State {
        len: 3,
        ..State::default()
    };
    let missing = |how: &str| super::missing(&state, &read(how).unwrap());
    assert_eq!(missing("src/a.rs:3"), None);
    assert_eq!(
        missing("src/a.rs:4"),
        Some(Missing::PastEnd {
            path: "src/a.rs".into(),
            line: 4,
            lines: 3
        })
    );
    assert_eq!(
        missing("src/b.rs:1"),
        Some(Missing::NoFile {
            path: "src/b.rs".into()
        })
    );
    assert_eq!(missing("event 3"), None);
    assert_eq!(
        missing("event 4"),
        Some(Missing::NoEvent { event: 4, last: 3 })
    );
    assert_eq!(
        missing("event 0"),
        Some(Missing::NoEvent { event: 0, last: 3 })
    );
    assert_eq!(missing("E-abcdef01"), None);
    assert_eq!(
        missing("E-00000000"),
        Some(Missing::NoEvidence {
            start: "00000000".into()
        })
    );
    let evidence = |stored: Stored| {
        super::missing(
            &state,
            &Check::Evidence {
                start: "abcdef01".into(),
                stored,
            },
        )
    };
    assert_eq!(
        evidence(Stored::Many(2)),
        Some(Missing::ManyEvidence {
            start: "abcdef01".into(),
            matches: 2
        })
    );
    assert_eq!(
        evidence(Stored::Changed),
        Some(Missing::ChangedEvidence {
            start: "abcdef01".into()
        }),
        "evidence changed since it was stored bears nothing out"
    );
    assert_eq!(missing("ran ls"), None);
    assert_eq!(super::missing(&state, &Check::Unchecked), None);
}
