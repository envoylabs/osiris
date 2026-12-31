use super::*;
use crate::clock::AT;
use crate::text::Policy;

fn text(pairs: &[(&str, &str)]) -> TextPart {
    pairs
        .iter()
        .map(|(k, v)| {
            (
                (*k).to_owned(),
                Text::new(k, *v, &Policy::default()).unwrap(),
            )
        })
        .collect()
}

fn salt(n: u8) -> Salt {
    Salt([n; 16])
}

/// `log` with the entry at `at` replaced by what `change` makes of it.
fn changed_at<E>(log: Vec<E>, at: usize, change: impl Fn(E) -> E) -> Vec<E> {
    log.into_iter()
        .enumerate()
        .map(|(i, e)| if i == at { change(e) } else { e })
        .collect()
}

/// 32 bytes, all zero but the first.
fn bytes_starting(first: u8) -> [u8; 32] {
    std::array::from_fn(|i| if i == 0 { first } else { 0 })
}

fn sample_log() -> Vec<Event> {
    let steps: Vec<(Structure, TextPart)> = vec![
        (
            Structure::PhaseOpened { phase: PhaseId(1) },
            text(&[("goal", "first slice")]),
        ),
        (
            Structure::ItemAdded {
                item: ItemId(1),
                phase: Some(PhaseId(1)),
                checks: vec![CheckId("cargo-test".into())],
                depends_on: vec![],
                reworks: None,
                by: None,
                findings: vec![],
                further: false,
            },
            text(&[("goal", "the event envelope")]),
        ),
        (
            Structure::ItemClaimed {
                item: ItemId(1),
                agent: AgentName("heron".into()),
            },
            TextPart::new(),
        ),
        (
            Structure::DecisionRaised {
                decision: DecisionId(1),
                class: DecisionClass::Mechanical,
                by: Actor::Agent(AgentName("heron".into())),
                about: Some(ItemId(1)),
                options: 2,
                recommended: 0,
            },
            text(&[
                ("question", "sha2 or blake3?"),
                ("option.0", "sha2"),
                ("option.1", "blake3"),
            ]),
        ),
    ];
    steps
        .into_iter()
        .enumerate()
        .fold(Vec::new(), |log: Vec<Event>, (i, (structure, t))| {
            let e = Event::new(
                i as u64 + 1,
                log.last().map_or(Hash::ZERO, |last| last.hash),
                AT + i as u64,
                structure,
                t,
                salt(i as u8),
            );
            log.into_iter().chain([e]).collect()
        })
}

/// A stop of a run that reached its service is written as it was before
/// `unreachable` existed, so such an event keeps its hash, and one
/// written then is read as not unreachable; only a run that could not
/// reach its service writes the key.
#[test]
fn a_run_s_stop_writes_unreachable_only_where_it_holds() {
    let stop = |unreachable| Structure::RunStopped {
        seat: AgentName("heron".into()),
        status: Some(1),
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable,
        usage_limit: None,
    };
    let before = serde_json::json!({"event": "run_stopped", "seat": "heron", "status": 1});
    assert_eq!(serde_json::to_value(stop(false)).unwrap(), before);
    assert_eq!(
        serde_json::from_value::<Structure>(before).unwrap(),
        stop(false)
    );
    let unreachable = serde_json::to_value(stop(true)).unwrap();
    assert_eq!(unreachable["unreachable"], true);
    assert_eq!(
        serde_json::from_value::<Structure>(unreachable).unwrap(),
        stop(true)
    );
}

/// A stop that does not say whether its run ended on a usage limit is
/// written as it was before `usage_limit` existed, so such an event keeps
/// its hash, and one written then is read as not saying; a stop that
/// says, either way, writes the key.
#[test]
fn a_run_s_stop_writes_usage_limit_only_where_it_is_known() {
    let stop = |usage_limit| Structure::RunStopped {
        seat: AgentName("heron".into()),
        status: Some(1),
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit,
    };
    let before = serde_json::json!({"event": "run_stopped", "seat": "heron", "status": 1});
    assert_eq!(serde_json::to_value(stop(None)).unwrap(), before);
    assert_eq!(
        serde_json::from_value::<Structure>(before).unwrap(),
        stop(None)
    );
    for known in [true, false] {
        let written = serde_json::to_value(stop(Some(known))).unwrap();
        assert_eq!(written["usage_limit"], known);
        assert_eq!(
            serde_json::from_value::<Structure>(written).unwrap(),
            stop(Some(known))
        );
    }
}

/// A setup fault about no item is written as one was before `about`
/// existed, so such an event keeps its hash, and one written then is
/// read as about none; a fault about an item writes the key.
#[test]
fn a_setup_fault_writes_about_only_where_it_is_about_an_item() {
    let fault = |about| Structure::SetupFault {
        seat: AgentName("heron".into()),
        about,
    };
    let before = serde_json::json!({"event": "setup_fault", "seat": "heron"});
    assert_eq!(serde_json::to_value(fault(None)).unwrap(), before);
    assert_eq!(
        serde_json::from_value::<Structure>(before).unwrap(),
        fault(None)
    );
    let written = serde_json::to_value(fault(Some(ItemId(7)))).unwrap();
    assert_eq!(written["about"], "I-7");
    assert_eq!(
        serde_json::from_value::<Structure>(written).unwrap(),
        fault(Some(ItemId(7)))
    );
}

/// A merge that records no count of its lines is written byte for byte
/// as one was before `lines_added` and `lines_removed` existed, so such
/// an event keeps its hash, and one written then is read as recording
/// none; a merge that counted its lines writes both keys, and reads them
/// back as the lines it changed.
#[test]
fn a_merge_writes_its_lines_only_where_it_counted_them() {
    let merged = |lines: Option<crate::primitives::MergedLines>| Structure::ItemMerged {
        item: ItemId(1),
        commit: CommitHash("abc".into()),
        lines_added: lines.map(|l| l.added),
        lines_removed: lines.map(|l| l.removed),
    };
    let before = r#"{"event":"item_merged","item":"I-1","commit":"abc"}"#;
    assert_eq!(serde_json::to_string(&merged(None)).unwrap(), before);
    let read: Structure = serde_json::from_str(before).unwrap();
    assert_eq!(read, merged(None));
    assert_eq!(read.merged_lines(), Some(None));

    let lines = crate::primitives::MergedLines {
        added: 12,
        removed: 3,
    };
    let written = serde_json::to_value(merged(Some(lines))).unwrap();
    assert_eq!(written["lines_added"], 12);
    assert_eq!(written["lines_removed"], 3);
    let read: Structure = serde_json::from_value(written).unwrap();
    assert_eq!(read.merged_lines(), Some(Some(lines)));
    assert_eq!(Structure::SupervisorStarted.merged_lines(), None);
}

/// A run ends at its stop's `ended_at` where the stop records one, and
/// otherwise at the stop's own time; an event that is no stop gives none.
#[test]
fn a_run_ends_at_its_stops_ended_at_or_else_at_the_stop() {
    let heron = AgentName("heron".into());
    let stop = |ended_at| {
        Event::new(
            1,
            Hash::ZERO,
            AT,
            Structure::RunStopped {
                seat: heron.clone(),
                status: Some(0),
                resets_at: None,
                ended_at,
                held_back_until: None,
                unreachable: false,
                usage_limit: None,
            },
            text(&[]),
            salt(1),
        )
    };
    assert_eq!(stop(None).run_ended(), Some((&heron, AT)));
    assert_eq!(stop(Some(AT - 5)).run_ended(), Some((&heron, AT - 5)));
    let not_a_stop = sample_log()
        .into_iter()
        .find(|e| !matches!(e.structure, Structure::RunStopped { .. }))
        .unwrap();
    assert_eq!(not_a_stop.run_ended(), None);
}

/// Whether a run ended on a usage limit is what its stop's `usage_limit`
/// says, with or without a time of reset; a stop that does not say is
/// read by its `resets_at`, as one written before the key existed, and
/// one with neither is not known; an event that is no stop gives none.
#[test]
fn a_run_ended_on_a_limit_as_its_stop_says_or_else_by_its_reset() {
    let heron = AgentName("heron".into());
    let stop = |usage_limit, resets_at| {
        Event::new(
            1,
            Hash::ZERO,
            AT,
            Structure::RunStopped {
                seat: heron.clone(),
                status: Some(1),
                resets_at,
                ended_at: None,
                held_back_until: None,
                unreachable: false,
                usage_limit,
            },
            text(&[]),
            salt(1),
        )
    };
    let cases = [
        (Some(true), None, Some(true)),
        (Some(true), Some(AT), Some(true)),
        (Some(false), None, Some(false)),
        (Some(false), Some(AT), Some(false)),
        (None, Some(AT), Some(true)),
        (None, None, None),
    ];
    for (usage_limit, resets_at, on_limit) in cases {
        assert_eq!(
            stop(usage_limit, resets_at).run_ended_on_limit(),
            Some((&heron, on_limit)),
            "usage_limit {usage_limit:?}, resets_at {resets_at:?}"
        );
    }
    let not_a_stop = sample_log()
        .into_iter()
        .find(|e| !matches!(e.structure, Structure::RunStopped { .. }))
        .unwrap();
    assert_eq!(not_a_stop.run_ended_on_limit(), None);
}

#[test]
fn a_fresh_log_verifies() {
    let log = sample_log();
    let v = verify(&log).unwrap();
    assert_eq!(v.len, 4);
    assert_eq!(v.head, log[3].hash);
    assert!(v.missing_text.is_empty());
    assert_eq!(verify(&[]).unwrap().head, Hash::ZERO);
}

#[test]
fn a_continuation_verifies_against_the_head_it_follows() {
    let log = sample_log();
    let first = verify(&log[..2]).unwrap();
    let rest = verify_after(first.len, first.head, &log[2..]).unwrap();
    assert_eq!((rest.len, rest.head), (4, log[3].hash));
    // Wrong head: the first new event does not link.
    assert_eq!(
        verify_after(first.len, log[0].hash, &log[2..]),
        Err(ChainError::Link { seq: 3 })
    );
    // Wrong length: the sequence does not continue.
    assert!(matches!(
        verify_after(1, first.head, &log[2..]),
        Err(ChainError::Sequence { .. })
    ));
}

#[test]
fn altering_a_structural_field_breaks_the_chain() {
    let log = changed_at(sample_log(), 2, |e| Event {
        structure: Structure::ItemClaimed {
            item: ItemId(1),
            agent: AgentName("wren".into()),
        },
        ..e
    });
    assert_eq!(verify(&log), Err(ChainError::Hash { seq: 3 }));
}

#[test]
fn altering_text_breaks_the_chain() {
    let log = changed_at(sample_log(), 1, |e| Event {
        text: Some(text(&[("goal", "something else")])),
        ..e
    });
    assert_eq!(verify(&log), Err(ChainError::TextHash { seq: 2 }));
}

#[test]
fn rewriting_history_breaks_every_later_link() {
    let log = changed_at(sample_log(), 0, |_| {
        Event::new(
            1,
            Hash::ZERO,
            AT,
            Structure::PhaseOpened { phase: PhaseId(2) },
            text(&[("goal", "rewritten")]),
            salt(9),
        )
    });
    assert_eq!(verify(&log), Err(ChainError::Link { seq: 2 }));
}

#[test]
fn a_gap_in_sequence_is_refused() {
    let whole = sample_log();
    let log = [&whole[..1], &whole[2..]].concat();
    assert_eq!(
        verify(&log),
        Err(ChainError::Sequence {
            at: 1,
            expected: 2,
            found: 3
        })
    );
}

#[test]
fn removed_text_leaves_the_chain_verifying_and_is_reported() {
    let log = changed_at(sample_log(), 3, Event::redacted);
    let v = verify(&log).unwrap();
    assert_eq!(v.missing_text, vec![4]);
    assert_eq!(v.head, log[3].hash);
    assert!(log[3].text_field("question").is_none());
    assert!(log[1].text_field("goal").is_some());
}

#[test]
fn half_redaction_is_refused() {
    let log = changed_at(sample_log(), 3, |e| Event { salt: None, ..e });
    assert_eq!(verify(&log), Err(ChainError::HalfRedacted { seq: 4 }));
}

#[test]
fn a_short_text_is_not_recoverable_from_its_hash_by_guessing() {
    // The text is one of a handful of obvious answers. Without the
    // salt, hashing each candidate under the obvious salts does not
    // find it.
    // Named `hidden`, not `secret`: a variable called `secret = ...`
    // reads as a credential assignment to the exit scan.
    let hidden = text(&[("rationale", "yes")]);
    let real_salt = Salt(*b"0123456789abcdef");
    let e = Event::new(
        1,
        Hash::ZERO,
        AT,
        Structure::DecisionTaken {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: 0,
        },
        hidden,
        real_salt,
    )
    .redacted();
    let guessed_salts = [Salt([0; 16]), Salt([0xff; 16]), Salt(*b"saltsaltsaltsalt")];
    for candidate in ["yes", "no", "ship it", "later"] {
        let t = text(&[("rationale", candidate)]);
        for s in &guessed_salts {
            assert_ne!(hash_text(s, &t), e.text_hash);
        }
    }
    // With the real salt, the hash is of course reproducible.
    assert_eq!(
        hash_text(&real_salt, &text(&[("rationale", "yes")])),
        e.text_hash
    );
}

#[test]
fn events_round_trip_through_json() {
    let log = sample_log();
    let json = serde_json::to_string(&log).unwrap();
    let back: Vec<Event> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, log);
    assert!(verify(&back).is_ok());
}

#[test]
fn the_hash_is_stable_across_builds() {
    // Pins the canonical form. If this changes, old logs no longer
    // verify, so it is a format version bump, not a refactor.
    let e = Event::new(
        1,
        Hash::ZERO,
        AT,
        Structure::PhaseOpened { phase: PhaseId(1) },
        text(&[("goal", "first slice")]),
        Salt([7; 16]),
    );
    assert_eq!(
        e.hash.to_hex(),
        "f88155e61ba2108a74b72c2da1d879c4d941ddb2e71dfd4e92a4c4aad8493f5b"
    );
}

#[test]
fn a_run_start_written_before_it_named_its_held_items_reads_as_holding_none() {
    let old = r#"{"event":"run_started","seat":"rook","by":{"kind":"person"}}"#;
    let read: Structure = serde_json::from_str(old).unwrap();
    assert_eq!(
        read,
        Structure::RunStarted {
            seat: AgentName("rook".into()),
            by: Some(Actor::Person),
            holding: vec![],
            process: None,
            at_reset: false,
        }
    );
    // Written back the same, so its hash is unchanged.
    assert_eq!(serde_json::to_string(&read).unwrap(), old);
    let holding = Structure::RunStarted {
        seat: AgentName("rook".into()),
        by: Some(Actor::Person),
        holding: vec![ItemId(7), ItemId(9)],
        process: None,
        at_reset: false,
    };
    assert_eq!(
        serde_json::to_string(&holding).unwrap(),
        r#"{"event":"run_started","seat":"rook","by":{"kind":"person"},"holding":["I-7","I-9"]}"#
    );
}

#[test]
fn a_run_start_written_before_it_named_its_process_reads_as_naming_none() {
    let old = r#"{"event":"run_started","seat":"rook","by":{"kind":"person"},"holding":["I-7"]}"#;
    let read: Structure = serde_json::from_str(old).unwrap();
    assert!(matches!(read, Structure::RunStarted { process: None, .. }));
    // Written back the same, so its hash is unchanged.
    assert_eq!(serde_json::to_string(&read).unwrap(), old);
    let named = Structure::RunStarted {
        seat: AgentName("rook".into()),
        by: Some(Actor::Person),
        holding: vec![],
        process: Some(Process { id: 41, group: 41 }),
        at_reset: false,
    };
    assert_eq!(
        serde_json::to_string(&named).unwrap(),
        r#"{"event":"run_started","seat":"rook","by":{"kind":"person"},"process":{"id":41,"group":41}}"#
    );
}

#[test]
fn a_run_start_written_before_it_said_it_was_at_a_reset_reads_as_not_at_one() {
    let old = r#"{"event":"run_started","seat":"rook","by":{"kind":"person"}}"#;
    let read: Structure = serde_json::from_str(old).unwrap();
    assert!(matches!(
        read,
        Structure::RunStarted {
            at_reset: false,
            ..
        }
    ));
    let at_reset = Structure::RunStarted {
        seat: AgentName("rook".into()),
        by: Some(Actor::Person),
        holding: vec![],
        process: None,
        at_reset: true,
    };
    assert_eq!(
        serde_json::to_string(&at_reset).unwrap(),
        r#"{"event":"run_started","seat":"rook","by":{"kind":"person"},"at_reset":true}"#
    );
}

#[test]
fn a_worker_that_began_is_stored_with_its_command_and_its_process() {
    let begun = Structure::WorkBegun {
        item: ItemId(7),
        kind: WorkKind::Merge,
        by: Actor::Agent(AgentName("heron".into())),
        process: Process { id: 41, group: 40 },
    };
    let stored = r#"{"event":"work_begun","item":"I-7","kind":"merge","by":{"kind":"agent","seat":"heron"},"process":{"id":41,"group":40}}"#;
    assert_eq!(serde_json::to_string(&begun).unwrap(), stored);
    assert_eq!(serde_json::from_str::<Structure>(stored).unwrap(), begun);
}

#[test]
fn the_stored_form_is_the_shown_form() {
    let s = |st: Structure| serde_json::to_string(&st).unwrap();
    assert_eq!(
        s(Structure::DecisionRaised {
            decision: DecisionId(5),
            class: DecisionClass::Substantive,
            by: Actor::Agent(AgentName("heron".into())),
            about: Some(ItemId(32)),
            options: 2,
            recommended: 0,
        }),
        r#"{"event":"decision_raised","decision":"D-5","class":"substantive","by":{"kind":"agent","seat":"heron"},"about":"I-32","options":2,"recommended":0}"#
    );
    assert_eq!(
        s(Structure::ItemBlocked {
            item: ItemId(1),
            on: vec![crate::primitives::Blocker::Decision(DecisionId(2))],
        }),
        r#"{"event":"item_blocked","item":"I-1","on":[{"kind":"decision","id":"D-2"}]}"#
    );
    let h = bytes_starting(0xab);
    let hex = Hash(h).to_hex();
    assert_eq!(
        s(Structure::CheckRan {
            item: ItemId(1),
            check: CheckId("test".into()),
            passed: true,
            evidence: EvidenceId(Hash(h)),
        }),
        format!(
            r#"{{"event":"check_ran","item":"I-1","check":"test","passed":true,"evidence":"E-{hex}"}}"#
        )
    );
    let e = Event::new(
        1,
        Hash::ZERO,
        0,
        Structure::PhaseOpened { phase: PhaseId(1) },
        text(&[("goal", "g")]),
        salt(1),
    );
    let v: serde_json::Value = serde_json::to_value(&e).unwrap();
    assert_eq!(v["prev"], Hash::ZERO.to_hex());
    assert_eq!(v["salt"], "01".repeat(16));
    let back: Event = serde_json::from_value(v).unwrap();
    assert_eq!(back, e, "the stored form reads back as the same event");
}

/// The old JSON form of each converted field, with old hashes,
/// built by hand: the old types no longer exist.
fn old_log() -> Vec<RawEvent> {
    let arr = |n: u8| format!("[{}]", vec![n.to_string(); 32].join(","));
    let structures = [
            r#"{"event":"PhaseOpened","phase":1}"#.to_owned(),
            r#"{"event":"ItemAdded","item":1,"phase":1,"checks":["test"],"depends_on":[]}"#.to_owned(),
            r#"{"event":"ItemAdded","item":2,"phase":1,"checks":[],"depends_on":[1]}"#.to_owned(),
            r#"{"event":"ItemClaimed","item":1,"agent":"heron"}"#.to_owned(),
            r#"{"event":"DecisionRaised","decision":1,"class":"Substantive","by":{"Agent":"heron"},"about":1,"options":2,"recommended":0}"#.to_owned(),
            r#"{"event":"ItemBlocked","item":1,"on":[{"Decision":1}]}"#.to_owned(),
            r#"{"event":"DecisionTaken","decision":1,"by":"Person","chosen":0}"#.to_owned(),
            r#"{"event":"ItemReady","item":1}"#.to_owned(),
            format!(r#"{{"event":"CheckRan","item":1,"check":"test","passed":true,"evidence":{}}}"#, arr(7)),
            format!(r#"{{"event":"ItemDone","item":1,"evidence":[{}]}}"#, arr(7)),
            r#"{"event":"ItemMerged","item":1,"commit":"abc"}"#.to_owned(),
            r#"{"event":"ItemAudited","item":1,"by":"wren"}"#.to_owned(),
            r#"{"event":"MessageSent","message":1,"from":{"Agent":"wren"},"to":"heron","kind":"InterfaceChanged","about":null}"#.to_owned(),
            "CLOSE".to_owned(),
        ];
    // Folded with the report of the last close before each event, which
    // the next close chains from.
    let start: (Vec<RawEvent>, Hash) = (Vec::new(), Hash::ZERO);
    let (log, _) = structures
        .iter()
        .enumerate()
        .fold(start, |(log, last_report), (i, st)| {
            let prev = log.last().map_or(Hash::ZERO, |e| e.hash);
            let seq = i as u64 + 1;
            let report = if st == "CLOSE" {
                crate::command::report_hash(&last_report, &prev)
            } else {
                last_report
            };
            let structure = if st == "CLOSE" {
                format!(
                    r#"{{"event":"PhaseClosed","phase":1,"report":[{}]}}"#,
                    report
                        .0
                        .iter()
                        .map(|b| b.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            } else {
                st.clone()
            };
            let t = text(&[("goal", "old text")]);
            let text_hash = hash_text(&salt(i as u8), &t);
            let at = AT + seq;
            let hash = old_hash(&prev, at, &structure, &text_hash);
            let e = RawEvent {
                seq,
                version: 2,
                prev,
                at,
                structure,
                text_hash,
                salt: Some(salt(i as u8)),
                text: Some(t),
                hash,
            };
            (log.into_iter().chain([e]).collect(), report)
        });
    log
}

/// The hash an old event has over its link, time, structure and text
/// hash.
fn old_hash(prev: &Hash, at: u64, structure: &str, text_hash: &Hash) -> Hash {
    digest(
        "ris-event-v2",
        &[
            &prev.0,
            &at.to_be_bytes(),
            structure.as_bytes(),
            &text_hash.0,
        ],
    )
}

#[test]
fn an_old_log_upgrades_field_by_field_and_its_reports_are_recomputed() {
    let old = old_log();
    let new = upgrade(&old).unwrap();
    let v = verify(&new).unwrap();
    assert_eq!(v.len, old.len() as u64);
    assert!(
        new.iter()
            .zip(&old)
            .all(|(n, o)| n.at == o.at && n.version == FORMAT_VERSION)
    );
    assert_ne!(new.last().unwrap().hash, old.last().unwrap().hash);
    // The upgraded log folds, and its meaning is unchanged.
    let state = crate::state::State::fold(&new).unwrap();
    assert_eq!(state.items.size(), 2);
    assert_eq!(state.items[&ItemId(2)].depends_on, vec![ItemId(1)]);
    assert_eq!(
        state.items[&ItemId(1)].audited_by,
        vec![AgentName("wren".into())]
    );
    assert_eq!(state.messages[0].kind, MessageKind::InterfaceChanged);
    assert_eq!(
        state.decisions[&DecisionId(1)].by,
        Actor::Agent(AgentName("heron".into()))
    );
    // The report is the one the new chain gives.
    let close = new.last().unwrap();
    let Structure::PhaseClosed { report, .. } = close.structure else {
        panic!()
    };
    assert_eq!(
        report,
        crate::command::report_hash(&Hash::ZERO, &close.prev)
    );
    assert_eq!(state.last_report, report);
}

#[test]
fn a_broken_old_log_is_refused_not_laundered() {
    let tampered = changed_at(old_log(), 3, |e| RawEvent {
        structure: r#"{"event":"ItemClaimed","item":1,"agent":"wren"}"#.into(),
        ..e
    });
    assert_eq!(upgrade(&tampered), Err(ChainError::Hash { seq: 4 }));

    // A report that does not match the old chain, rehashed so the
    // chain itself holds: the upgrade still refuses it.
    let last = old_log().len() - 1;
    let log = changed_at(old_log(), last, |e| {
        let structure = format!(
            r#"{{"event":"PhaseClosed","phase":1,"report":[{}]}}"#,
            vec!["9"; 32].join(",")
        );
        RawEvent {
            hash: old_hash(&e.prev, e.at, &structure, &e.text_hash),
            structure,
            ..e
        }
    });
    assert_eq!(
        upgrade(&log),
        Err(ChainError::Report {
            seq: last as u64 + 1
        })
    );

    let v1 = changed_at(old_log(), 0, |e| RawEvent { version: 7, ..e });
    assert_eq!(
        upgrade(&v1),
        Err(ChainError::Version { seq: 1, version: 7 })
    );
}
