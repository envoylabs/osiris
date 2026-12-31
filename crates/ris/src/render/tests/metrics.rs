use super::*;
use ris_core::event::{Event, Salt, TextPart};
use ris_core::ids::{Actor, AgentName, CheckId, CommitHash, EvidenceId, Hash, ItemId};
use ris_core::primitives::{MergeReason, RunUsage, Share};
use ris_core::state::State;

/// I-<id>'s adding in P-<phase>, written as an event before the log
/// recorded who added an item.
pub(in crate::render) fn added(id: u32, phase: u32, reworks: Option<ItemId>) -> Structure {
    adding(id, phase, reworks, None)
}

/// I-<id>'s adding in P-<phase>, recorded as by `by` where it is some.
fn adding(id: u32, phase: u32, reworks: Option<ItemId>, by: Option<Actor>) -> Structure {
    Structure::ItemAdded {
        item: ItemId(id),
        phase: Some(PhaseId(phase)),
        reworks,
        checks: vec![],
        depends_on: vec![],
        by,
        findings: vec![],
        further: false,
    }
}

/// A log of `events`, each at its sequence number times 100 ms.
pub(in crate::render) fn loaded(events: Vec<Structure>) -> Loaded {
    loaded_with_text(events.into_iter().map(|s| (s, TextPart::new())).collect())
}

/// A log of `events`, each with its text part, at its sequence number
/// times 100 ms.
pub(in crate::render) fn loaded_with_text(events: Vec<(Structure, TextPart)>) -> Loaded {
    let log = events
        .into_iter()
        .fold(Vec::new(), |log: Vec<Event>, (structure, text)| {
            let seq = log.len() as u64 + 1;
            let prev = log.last().map_or(Hash::ZERO, |event| event.hash);
            let event = Event::new(seq, prev, seq * 100, structure, text, Salt([0; 16]));
            log.into_iter().chain([event]).collect()
        });
    let state = State::fold(&log).unwrap();
    Loaded::new(log, state, crate::config::SpotScope::Off)
}

/// A log of two phases: P-1, closed, in which I-1 was claimed by finch,
/// failed a check, was done, had a merge refused and merged, and I-2
/// was added to rework it; and P-2, open, in which I-3 was added to
/// rework I-1 and I-2 failed a check and had a merge refused. Each event
/// is at its sequence number times 100 ms.
pub(in crate::render) fn two_phases() -> Loaded {
    let p = PhaseId(1);
    let i = ItemId(1);
    loaded(vec![
        Structure::PhaseOpened { phase: p },
        added(1, 1, None),
        Structure::ItemClaimed {
            item: i,
            agent: AgentName("finch".into()),
        },
        Structure::CheckRan {
            item: i,
            check: CheckId("build".into()),
            passed: false,
            evidence: EvidenceId(Hash::ZERO),
        },
        Structure::ItemDone {
            item: i,
            evidence: vec![],
        },
        Structure::MergeRefused {
            item: i,
            reason: MergeReason::CommitForm,
        },
        Structure::ItemMerged {
            item: i,
            commit: CommitHash("abc".into()),
            lines_added: None,
            lines_removed: None,
        },
        added(2, 1, Some(i)),
        Structure::PhaseClosed {
            phase: p,
            report: Hash::ZERO,
        },
        Structure::PhaseOpened { phase: PhaseId(2) },
        added(3, 2, Some(i)),
        Structure::CheckRan {
            item: ItemId(2),
            check: CheckId("test".into()),
            passed: false,
            evidence: EvidenceId(Hash::ZERO),
        },
        Structure::MergeRefused {
            item: ItemId(2),
            reason: MergeReason::Conflict,
        },
    ])
}

/// A phase's added items are counted by who added them, the person
/// first, then each seat by name, then those that do not record it, with
/// the items that rework merged work counted apart; an item added to
/// the backlog while the phase was open is not counted.
#[test]
fn a_phase_counts_its_added_items_by_who_added_them() {
    let p = PhaseId(1);
    let heron = || Some(Actor::Agent(AgentName("heron".into())));
    let finch = || Some(Actor::Agent(AgentName("finch".into())));
    let l = loaded(vec![
        Structure::PhaseOpened { phase: p },
        adding(1, 1, None, finch()),
        adding(2, 1, None, heron()),
        adding(3, 1, Some(ItemId(1)), heron()),
        adding(4, 1, Some(ItemId(1)), Some(Actor::Person)),
        added(5, 1, None),
        Structure::ItemAdded {
            item: ItemId(6),
            phase: None,
            checks: vec![],
            depends_on: vec![],
            reworks: None,
            by: heron(),
            findings: vec![],
            further: false,
        },
    ]);
    let out = phase(&l, p);
    assert_eq!(
        out.json["added_by"],
        serde_json::json!([
            {"by": {"kind": "person"}, "items": 0, "reworks": 1},
            {"by": {"kind": "agent", "seat": "finch"}, "items": 1, "reworks": 0},
            {"by": {"kind": "agent", "seat": "heron"}, "items": 1, "reworks": 1},
            {"by": null, "items": 1, "reworks": 0},
        ])
    );
    // The fields follow the lines the text opens with, the first of them
    // this one.
    let opening = out.json["opening"].as_array().unwrap().len();
    let fields = out.text.lines().skip(opening).join("\n");
    assert!(
        fields.starts_with("added by\n  by\n    kind: person\n  items: 0\n  reworks: 1\n"),
        "{}",
        out.text
    );
    assert!(
        out.text
            .contains("\n  by: not recorded\n  items: 1\n  reworks: 0\n"),
        "{}",
        out.text
    );
}

#[test]
fn item_outcomes_sum_to_the_phase_and_show_reads_the_same_measurements() {
    let p = PhaseId(1);
    let i = ItemId(1);
    let l = two_phases();
    let row = item(&l, &l.state.items[&i]).json;
    assert_eq!(row["to_done_ms"], 300);
    assert_eq!(row["to_merge_ms"], 500);
    assert_eq!(row["to_phase_close_ms"], 700);
    assert_eq!(row["rework"]["within_phase"][0], "I-2");
    assert_eq!(row["rework"]["after_phase"][0], "I-3");
    assert_eq!(row["refused_merges"]["commit_form"], 1);
    let phase = phase(&l, p).json;
    assert_eq!(phase["totals"]["failed_checks"], 2);
    assert_eq!(phase["totals"]["refused_merges"], 2);
    assert_eq!(phase["totals"]["rework_after_phase"], 1);
    let detail = super::super::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .unwrap()
        .json;
    assert_eq!(row.get("tokens").unwrap(), &detail["tokens"]);
    let but_tokens: serde_json::Map<String, serde_json::Value> = row
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| *key != "tokens")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    assert_eq!(detail["metrics"], serde_json::Value::Object(but_tokens));
}

#[test]
fn the_time_to_the_push_runs_from_the_close_and_from_each_item_s_adding() {
    let p = PhaseId(1);
    let unpushed = loaded(vec![
        Structure::PhaseOpened { phase: p },
        added(1, 1, None),
        Structure::PhaseClosed {
            phase: p,
            report: Hash::ZERO,
        },
    ]);
    let none = phase(&unpushed, p).json;
    assert_eq!(
        none["close_to_push_ms"]["unknown"],
        "no push recorded for phase"
    );
    assert_eq!(none["push_source"], serde_json::Value::Null);
    let row = item(&unpushed, &unpushed.state.items[&ItemId(1)]).json;
    assert_eq!(
        row["to_push_ms"]["unknown"],
        "no push recorded for item's phase"
    );
    // Added at 200 ms, closed at 400, pushed at 1000.
    let pushed = loaded(vec![
        Structure::PhaseOpened { phase: p },
        added(1, 1, None),
        added(2, 1, None),
        Structure::PhaseClosed {
            phase: p,
            report: Hash::ZERO,
        },
        Structure::PhasePushed {
            phase: p,
            pushed_at: 1000,
            source: ris_core::primitives::PushSource::Fetched,
        },
    ]);
    let m = phase(&pushed, p).json;
    assert_eq!(m["close_to_push_ms"], 600);
    assert_eq!(m["push_source"], "fetched");
    assert_eq!(m["totals"]["to_push_ms"], 800 + 700);
    let row = item(&pushed, &pushed.state.items[&ItemId(1)]).json;
    assert_eq!(row["to_push_ms"], 800);
}

#[test]
fn a_push_before_the_close_was_recorded_is_named_and_not_a_clock_fault() {
    let p = PhaseId(1);
    // Added at 200 ms, closed at 300; the push arrived at 250, before the
    // close was recorded.
    let l = loaded(vec![
        Structure::PhaseOpened { phase: p },
        added(1, 1, None),
        Structure::PhaseClosed {
            phase: p,
            report: Hash::ZERO,
        },
        Structure::PhasePushed {
            phase: p,
            pushed_at: 250,
            source: ris_core::primitives::PushSource::Fetched,
        },
    ]);
    let m = phase(&l, p);
    assert_eq!(
        m.json["close_to_push_ms"]["unknown"],
        "pushed before the phase's close was recorded"
    );
    assert!(
        m.text
            .contains("not known (pushed before the phase's close was recorded)"),
        "{}",
        m.text
    );
}

/// The events that take item `id` from claimed by finch to merged.
fn finished(id: u32) -> Vec<Structure> {
    let item = ItemId(id);
    vec![
        Structure::ItemClaimed {
            item,
            agent: AgentName("finch".into()),
        },
        Structure::ItemDone {
            item,
            evidence: vec![],
        },
        Structure::ItemMerged {
            item,
            commit: CommitHash("abc".into()),
            lines_added: None,
            lines_removed: None,
        },
    ]
}

#[test]
fn a_retired_item_is_left_out_of_a_closed_phase_s_times_and_counted() {
    let p = PhaseId(1);
    // I-1 added at 200 ms, done at 500 and merged at 600; I-2 retired.
    let l = loaded(
        [
            vec![
                Structure::PhaseOpened { phase: p },
                added(1, 1, None),
                added(2, 1, None),
            ],
            finished(1),
            vec![
                Structure::ItemsRetired {
                    items: vec![ItemId(2)],
                    kind: None,
                },
                Structure::PhaseClosed {
                    phase: p,
                    report: Hash::ZERO,
                },
            ],
        ]
        .concat(),
    );
    let m = phase(&l, p);
    let totals = &m.json["totals"];
    assert_eq!(totals["to_done_ms"], 300);
    assert_eq!(totals["to_merge_ms"], 400);
    for covers in [&totals["to_done_covers"], &totals["to_merge_covers"]] {
        assert_eq!(covers["items"], 1);
        assert_eq!(covers["left_out"], serde_json::json!({"retired": 1}));
    }
    // The retired item's own lines stay as they are.
    let row = item(&l, &l.state.items[&ItemId(2)]).json;
    assert_eq!(row["to_merge_ms"]["unknown"], "item has not merged");
    let lines: Vec<&str> = m.text.lines().collect();
    // A record's keys print in name order, so its cover before its sum.
    let at = lines
        .iter()
        .position(|s| *s == "  to done covers")
        .unwrap_or_else(|| panic!("{}", m.text));
    assert_eq!(
        lines[at..at + 5],
        [
            "  to done covers",
            "    items: 1",
            "    left out",
            "      retired: 1",
            "  to done ms: 300"
        ],
        "{}",
        m.text
    );
}

#[test]
fn an_open_phase_s_times_sum_the_items_that_reached_them() {
    let p = PhaseId(1);
    // I-1 added at 200 ms, done at 600 and merged at 700; I-2 claimed
    // and not done.
    let l = loaded(
        [
            vec![
                Structure::PhaseOpened { phase: p },
                added(1, 1, None),
                added(2, 1, None),
            ],
            finished(1)[..1].to_vec(),
            vec![Structure::ItemClaimed {
                item: ItemId(2),
                agent: AgentName("wren".into()),
            }],
            finished(1)[1..].to_vec(),
        ]
        .concat(),
    );
    let totals = &phase(&l, p).json["totals"];
    assert_eq!(totals["to_done_ms"], 400);
    assert_eq!(totals["to_merge_ms"], 500);
    assert_eq!(totals["to_done_covers"]["items"], 1);
    assert_eq!(
        totals["to_done_covers"]["left_out"],
        serde_json::json!({"not_finished": 1})
    );
    assert_eq!(totals["to_merge_covers"]["items"], 1);
    assert_eq!(
        totals["to_merge_covers"]["left_out"],
        serde_json::json!({"not_merged": 1})
    );
}

#[test]
fn a_phase_with_no_merged_item_says_its_time_to_merge_is_not_known() {
    let p = PhaseId(1);
    let l = loaded(vec![Structure::PhaseOpened { phase: p }, added(1, 1, None)]);
    let m = phase(&l, p);
    let totals = &m.json["totals"];
    assert_eq!(
        totals["to_merge_ms"]["unknown"],
        "no item of the phase has merged"
    );
    assert_eq!(
        totals["to_done_ms"]["unknown"],
        "no item of the phase has finished"
    );
    assert_eq!(totals["to_merge_covers"]["items"], 0);
    assert!(
        m.text
            .contains("to merge ms: not known (no item of the phase has merged)"),
        "{}",
        m.text
    );
}

#[test]
fn an_item_is_left_out_by_what_its_state_and_the_log_record() {
    let none = Measure::unknown("any words");
    let retired = ItemState::Retired { at: 1 };
    let superseded = ItemState::Superseded { by: ItemId(2) };
    let not = LeftOut::NotMerged;
    assert_eq!(standing(&retired, false, &Measure::Known(5), not), Ok(5));
    assert_eq!(standing(&retired, false, &none, not), Err(LeftOut::Retired));
    assert_eq!(
        standing(&superseded, false, &none, not),
        Err(LeftOut::Superseded)
    );
    assert_eq!(standing(&ItemState::Ready, false, &none, not), Err(not));
    assert_eq!(
        standing(&ItemState::Ready, true, &none, not),
        Err(LeftOut::NoTime)
    );
}

#[test]
fn partial_run_names_its_missing_output_in_both_formats() {
    let i = ItemId(1);
    let seat = AgentName("finch".into());
    let tokens = ModelTokens {
        input: 21,
        ..Default::default()
    };
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        Structure::RunStarted {
            seat: seat.clone(),
            by: None,
            holding: vec![],
            process: None,
            at_reset: false,
        },
        Structure::ItemClaimed {
            item: i,
            agent: seat.clone(),
        },
        Structure::RunUsed {
            seat,
            run: 3,
            left_out: vec![],
            usage: RunUsage {
                partial: true,
                models: vec![tokens.clone()],
                shares: vec![Share {
                    to: ShareTo::Item(i),
                    models: vec![tokens],
                }],
                ..Default::default()
            },
        },
    ]);
    let row = item(&l, &l.state.items[&i]);
    assert!(
        row.text
            .contains("not known (run has no closing output count)")
    );
    assert_eq!(
        row.json["output_tokens"]["unknown"],
        "run has no closing output count"
    );
    assert_eq!(row.json["runs"][0], 3);
    let phase = phase(&l, PhaseId(1));
    assert_eq!(phase.json["run_count"], 1);
    for totals in [
        &phase.json["by_seat"]["finch"],
        &phase.json["by_model"][0]["tokens"],
    ] {
        assert_eq!(
            totals["output"]["unknown"],
            "run has no closing output count"
        );
    }
    assert!(phase.text.contains("no closing report"));
}

#[test]
fn phase_counts_whole_runs_once_when_their_output_is_shared() {
    let seat = AgentName("finch".into());
    let opening = vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        added(2, 1, None),
    ];
    // A run is cited by the place in the log of the event that starts
    // it: each run here is two events, after those of the opening.
    let before = opening.len();
    let runs = [(2, 50, 8), (5, 10, 13)].into_iter().enumerate().flat_map(
        |(n, (turns, prompt, output))| {
            let run = (before + 2 * n) as u64 + 1;
            let tokens = ModelTokens {
                output: Some(output),
                ..Default::default()
            };
            [
                Structure::RunStarted {
                    seat: seat.clone(),
                    by: None,
                    holding: vec![],
                    process: None,
                    at_reset: false,
                },
                Structure::RunUsed {
                    seat: seat.clone(),
                    run,
                    left_out: vec![],
                    usage: RunUsage {
                        turns: Some(turns),
                        largest_prompt: Some(prompt),
                        models: vec![tokens.clone()],
                        shares: vec![Share {
                            to: ShareTo::Shared(vec![ItemId(1), ItemId(2)]),
                            models: vec![tokens],
                        }],
                        ..Default::default()
                    },
                },
            ]
        },
    );
    let log = loaded(opening.into_iter().chain(runs).collect());
    let phase = phase(&log, PhaseId(1)).json;
    assert_eq!(phase["turns"]["median"], 3.5);
    assert_eq!(phase["largest_prompt"]["largest"], 50);
    assert_eq!(phase["by_seat"]["finch"]["output"], 21);
    assert_eq!(phase["by_model"][0]["tokens"]["output"], 21);
    assert_eq!(
        phase["totals"]["output_tokens"]["unknown"],
        "output shared with other work"
    );
}

#[test]
fn phase_reports_the_reviews_skipped_and_the_items_raised() {
    use ris_core::primitives::ReviewKind;
    let phase = PhaseId(1);
    let log = loaded(vec![
        Structure::PhaseOpened { phase },
        added(1, 1, None),
        Structure::KindReviewed {
            phase,
            kind: ReviewKind::Code,
            seat: AgentName("wren".into()),
            tip: None,
            raised: vec![ItemId(1)],
        },
        Structure::ReviewSkipped {
            phase,
            kind: ReviewKind::Security,
        },
    ]);
    let row = super::phase(&log, phase).json;
    assert_eq!(row["reviews"][0]["done"], true);
    assert_eq!(row["reviews"][2]["skipped"], true);
    assert_eq!(row["review_items"][0]["item"], "I-1");
    assert_eq!(row["review_items"][0]["kinds"][0], "code");
    // The spot check is not one of the three, and neither done nor
    // skipped here.
    assert_eq!(row["reviews"].as_array().unwrap().len(), 3);
    assert_eq!(row["spot_check_review"]["kind"], "spot_check");
    assert_eq!(row["spot_check_review"]["done"], false);
    assert_eq!(row["spot_check_review"]["skipped"], false);
}

#[test]
fn phase_reports_the_spot_check_done_or_skipped() {
    use ris_core::primitives::ReviewKind;
    let phase = PhaseId(1);
    let kind = ReviewKind::SpotCheck;
    let done = loaded(vec![
        Structure::PhaseOpened { phase },
        Structure::KindReviewed {
            phase,
            kind,
            seat: AgentName("wren".into()),
            tip: None,
            raised: Vec::new(),
        },
    ]);
    let row = super::phase(&done, phase).json;
    assert_eq!(row["spot_check_review"]["done"], true);
    assert_eq!(row["spot_check_review"]["seat"], "wren");
    assert_eq!(row["spot_check_review"]["skipped"], false);

    let skipped = loaded(vec![
        Structure::PhaseOpened { phase },
        Structure::ReviewSkipped { phase, kind },
    ]);
    let shown = super::phase(&skipped, phase);
    assert_eq!(shown.json["spot_check_review"]["done"], false);
    assert_eq!(shown.json["spot_check_review"]["skipped"], true);
    assert!(shown.text.contains("spot check review"), "{}", shown.text);
}

/// The start of `name`'s run, holding back until `held_back_until` where
/// it is given, as `ris seat start` records it.
fn start(name: &str, held_back_until: Option<u64>) -> ris_core::command::Command {
    ris_core::command::Command::RunStart {
        seat: crate::written::seat(name),
        actor: Actor::Person,
        runner: crate::written::text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until,
    }
}

/// The stop of `name`'s run, as [`start`] gives its start.
fn stop(name: &str, held_back_until: Option<u64>) -> ris_core::command::Command {
    ris_core::command::Command::RunStop {
        seat: crate::written::seat(name),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until,
        unreachable: false,
        usage_limit: None,
    }
}

/// A phase in which rook holds back once, through a run it is started
/// for in the meantime, counts the hold once with its length, from the
/// stop that began it to the start that ended it; kite, which never
/// held back, is absent; a hold that has not ended has no length.
#[test]
fn a_hold_is_counted_once_by_seat_with_its_length() {
    use crate::written::{loaded, open};
    // Each command's events are sealed at one more than the number of
    // events before them: the phase's opening is the first event.
    let until = Some(1_000);
    let l = loaded([
        open("one"),
        // At 2.
        start("rook", None),
        // At 3, a stop and the hold's beginning.
        stop("rook", until),
        // At 5 and 6: started to finish its item, and stopped, held.
        start("rook", until),
        stop("rook", until),
        // At 7, a seat that never holds back.
        start("kite", None),
        // At 8: started again with nothing holding it; the hold ends.
        start("rook", None),
    ]);
    let m = phase(&l, PhaseId(1));
    let held_back = &m.json["usage_limits"]["held_back"];
    assert_eq!(held_back["rook"]["times"], 1);
    assert_eq!(held_back["rook"]["held_ms"], 8 - 3);
    assert_eq!(held_back.as_object().unwrap().len(), 1);
    assert!(
        limits_text(&m.text)
            .contains("\n  held back\n    rook\n      held ms: 5\n      times: 1\n"),
        "{}",
        m.text
    );
    // Stopped, held again, and not started since: the second hold is
    // counted and has no length yet, so the total is not known.
    let still = crate::written::after(l, [stop("rook", until)]);
    let m = phase(&still, PhaseId(1));
    let held_back = &m.json["usage_limits"]["held_back"];
    assert_eq!(held_back["rook"]["times"], 2);
    assert_eq!(
        held_back["rook"]["held_ms"]["unknown"],
        "a hold of the seat has not ended"
    );
}

/// The Metrics view's document holds every phase, the newest first, each
/// with what `ris metrics P-n --json` and `ris metrics I-n --json` give,
/// and opens on the newest phase, the open one here.
#[test]
fn the_view_holds_every_phase_as_ris_metrics_gives_it() {
    let l = two_phases();
    let doc = serde_json::to_value(view(&l, 7)).unwrap();
    assert_eq!(doc["opens_on"], "P-2");
    assert_eq!(doc["built_at"], 7);
    assert_eq!(doc["look_error"], Value::Null);
    let ids: Vec<&Value> = doc["phases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["phase"]["id"])
        .collect();
    assert_eq!(ids, ["P-2", "P-1"]);
    assert_eq!(doc["phases"][0]["phase"]["state"], "open");
    assert_eq!(doc["phases"][1]["phase"]["state"], "closed");
    for (n, phase) in [(0, PhaseId(2)), (1, PhaseId(1))] {
        assert_eq!(doc["phases"][n]["metrics"], super::phase(&l, phase).json);
    }
    // A row for each of the phase's items, in id order, as `ris metrics
    // I-n --json` gives it.
    let rows = doc["phases"][1]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, id) in rows.iter().zip([ItemId(1), ItemId(2)]) {
        assert_eq!(*row, item(&l, &l.state.items[&id]).json);
    }
    // A measure not known says why, in the document as in the command.
    assert_eq!(
        doc["phases"][0]["items"][0]["to_merge_ms"]["unknown"],
        "item has not merged"
    );
}

/// With every phase closed the view opens on the last closed; with none
/// opened it has no phase and says so.
#[test]
fn the_view_opens_on_the_last_closed_phase_and_says_when_there_is_none() {
    let closed = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        Structure::PhaseClosed {
            phase: PhaseId(1),
            report: Hash::ZERO,
        },
    ]);
    assert_eq!(view(&closed, 0).opens_on, Some(PhaseId(1)));

    let none = view(&loaded(vec![]), 0);
    assert_eq!(none.opens_on, None);
    assert!(none.phases.is_empty());
    assert_eq!(
        none.line,
        "no phase has opened, so there is nothing to measure yet"
    );
}

fn run_started(seat: &str, holding: &[u32], at_reset: bool) -> Structure {
    Structure::RunStarted {
        seat: AgentName(seat.into()),
        by: Some(Actor::Person),
        holding: holding.iter().map(|n| ItemId(*n)).collect(),
        process: None,
        at_reset,
    }
}

fn run_stopped(seat: &str, resets_at: Option<u64>, held_back_until: Option<u64>) -> Structure {
    Structure::RunStopped {
        seat: AgentName(seat.into()),
        status: Some(1),
        resets_at,
        ended_at: None,
        held_back_until,
        unreachable: false,
        usage_limit: None,
    }
}

pub(in crate::render) fn claimed(item: u32, seat: &str) -> Structure {
    Structure::ItemClaimed {
        item: ItemId(item),
        agent: AgentName(seat.into()),
    }
}

/// A phase in which rook and heron stop on their usage limits, each
/// holding an item: rook's limit resets, and the supervisor starts it
/// again holding I-1; heron's is too far off, and ris passes I-2 on to
/// kite. Beside them, wren holds back near its limit and is started
/// again once the hold ends, and heron is started again by the person,
/// neither of which is a restart at a limit's reset. Each event is at
/// its sequence number times 100 ms.
fn limits_phase() -> Loaded {
    let checkpoint = |item: u32, seat: &str| Structure::CheckpointMade {
        item: ItemId(item),
        seat: AgentName(seat.into()),
        commit: CommitHash("c0ffee".into()),
        left_unmerged: false,
        keeps: None,
    };
    loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        added(2, 1, None),
        run_started("rook", &[], false),
        claimed(1, "rook"),
        run_started("heron", &[], false),
        claimed(2, "heron"),
        // 8, 9: rook stops on its limit, I-1 kept in a checkpoint.
        checkpoint(1, "rook"),
        run_stopped("rook", Some(1_500), None),
        // 10 to 13: heron stops, and I-2 is passed on.
        checkpoint(2, "heron"),
        Structure::ItemPassedOn {
            item: ItemId(2),
            seat: AgentName("heron".into()),
            resets_at: None,
        },
        Structure::ItemReady {
            item: ItemId(2),
            by: Some(Actor::Person),
        },
        run_stopped("heron", None, None),
        run_started("kite", &[], false),
        claimed(2, "kite"),
        // 16: rook started again at its reset, 700 ms after its stop.
        run_started("rook", &[1], true),
        run_started("wren", &[], false),
        run_stopped("wren", None, Some(2_000)),
        run_started("wren", &[], true),
        run_started("heron", &[], false),
    ])
}

/// A stop that records that its run ended on a usage limit and no time
/// of reset, as one whose tool gave no single instant does, is a stop on
/// a limit for the restarts as it is for the cost lines: the start at a
/// reset after it is a restart. A stop that records that its run did not
/// end on one is not, whatever follows it.
#[test]
fn a_start_at_a_reset_after_a_stop_on_a_limit_with_no_time_is_a_restart() {
    let stopped = |seat: &str, usage_limit| Structure::RunStopped {
        seat: AgentName(seat.into()),
        status: Some(1),
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: Some(usage_limit),
    };
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        run_started("rook", &[], false),
        stopped("rook", true),
        run_started("rook", &[], true),
        run_started("heron", &[], false),
        stopped("heron", false),
        run_started("heron", &[], true),
    ]);
    let m = phase_metrics(&l, PhaseId(1));
    assert_eq!(m.usage_limits.restarts, 1);
    assert_eq!(
        m.cost.ended_on_limit,
        BTreeMap::from([(AgentName("rook".into()), 1)])
    );
}

#[test]
fn a_phase_counts_its_restarts_at_a_reset_its_checkpoints_and_its_items_passed_on() {
    let limits = phase_metrics(&limits_phase(), PhaseId(1)).usage_limits;
    assert_eq!(
        limits,
        UsageLimits {
            restarts: 1,
            checkpoints: 2,
            checkpoints_refused: 0,
            passed_on: 1,
            held: vec![
                HeldAtLimit {
                    item: ItemId(1),
                    seat: AgentName("rook".into()),
                    held_ms: Measure::Known(700),
                    until: HeldUntil::Restarted,
                },
                HeldAtLimit {
                    item: ItemId(2),
                    seat: AgentName("heron".into()),
                    held_ms: Measure::Known(0),
                    until: HeldUntil::PassedOn,
                },
            ],
            held_back: BTreeMap::new(),
        }
    );
    // The cost lines count the same stop, rook's, as ended on a limit:
    // the restarts and they read a stop by one function.
    assert_eq!(
        phase_metrics(&limits_phase(), PhaseId(1))
            .cost
            .ended_on_limit,
        BTreeMap::from([(AgentName("rook".into()), 1)])
    );
    // The JSON and the text say the same.
    let out = phase(&limits_phase(), PhaseId(1));
    assert_eq!(
        out.json["usage_limits"]["held"][0],
        serde_json::json!({
            "item": "I-1", "seat": "rook", "held_ms": 700, "until": "restarted"
        })
    );
    assert_eq!(
        limits_text(&out.text),
        "usage limits\n  checkpoints: 2\n  checkpoints refused: 0\n  held\n    \
         held ms: 700\n    item: I-1\n    seat: rook\n    until: restarted\n    \
         held ms: 0\n    item: I-2\n    seat: heron\n    until: passed_on\n  \
         held back: {}\n  passed on: 1\n  restarts: 1"
    );
}

/// The lines of a phase's measurements, as `text` gives them, from
/// `usage limits` to the next field at the top level.
fn limits_text(text: &str) -> String {
    text.lines()
        .skip_while(|l| *l != "usage limits")
        .enumerate()
        .take_while(|(n, l)| *n == 0 || l.starts_with(' '))
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_seat_still_stopped_on_its_limit_holds_its_item_for_a_time_not_known_yet() {
    let l = loaded(vec![
        Structure::PhaseOpened { phase: PhaseId(1) },
        added(1, 1, None),
        run_started("rook", &[], false),
        claimed(1, "rook"),
        Structure::CheckpointRefused {
            item: ItemId(1),
            seat: AgentName("rook".into()),
        },
        run_stopped("rook", None, None),
    ]);
    let limits = phase_metrics(&l, PhaseId(1)).usage_limits;
    assert_eq!((limits.checkpoints, limits.checkpoints_refused), (0, 1));
    assert_eq!(
        limits.held,
        [HeldAtLimit {
            item: ItemId(1),
            seat: AgentName("rook".into()),
            held_ms: Measure::unknown("the seat still holds it stopped"),
            until: HeldUntil::StillHeld,
        }]
    );
}

/// A phase in which no seat stopped on a usage limit or held back near
/// one says none, in the JSON and in the text.
#[test]
fn a_phase_with_no_stop_or_hold_at_a_limit_says_none() {
    let none = UsageLimits {
        restarts: 0,
        checkpoints: 0,
        checkpoints_refused: 0,
        passed_on: 0,
        held: vec![],
        held_back: BTreeMap::new(),
    };
    let l = two_phases();
    assert_eq!(phase_metrics(&l, PhaseId(1)).usage_limits, none);
    assert_eq!(
        limits_text(&phase(&l, PhaseId(1)).text),
        "usage limits\n  checkpoints: 0\n  checkpoints refused: 0\n  held: []\n  \
         held back: {}\n  passed on: 0\n  restarts: 0"
    );
}

/// The text gives a ratio to a hundredth and the JSON every digit: in
/// P-1 three items merged and two of them were reworked, two reworks for
/// each three merged.
#[test]
fn the_text_gives_a_ratio_to_a_hundredth_and_the_json_every_digit() {
    use crate::written::{add, claim, done, merge, open, reworking};
    use ris_core::command::Tag;
    let l = crate::written::loaded(
        [open("first")]
            .into_iter()
            .chain((1..=3).map(|n| add(&format!("item {n}"), Tag::Open)))
            .chain((1..=3).flat_map(|n| [claim(n, "heron"), done(n, "heron"), merge(n)]))
            .chain([reworking("a fix of one", 1), reworking("a fix of two", 2)]),
    );
    let shown = phase(&l, PhaseId(1));
    assert!(
        shown
            .text
            .lines()
            .any(|line| line == "  reworks per merged: 0.67"),
        "{}",
        shown.text
    );
    assert_eq!(
        shown.json["growth"]["reworks_per_merged"],
        serde_json::json!(2. / 3.)
    );
}

/// A share worked out to a thousandth is given to a thousandth in the
/// text, beside a ratio the text rounds to a hundredth: the phase of
/// the test above, with its cache reads 0.973 of its tokens, a seat
/// with 0.004 of its spend and a turn running 400 ms of its 1100 ms
/// window.
#[test]
fn the_text_gives_a_share_to_a_thousandth_as_it_is_worked_out() {
    use crate::written::{add, claim, done, merge, open, reworking};
    use ris_core::command::Tag;
    let l = crate::written::loaded(
        [open("first")]
            .into_iter()
            .chain((1..=3).map(|n| add(&format!("item {n}"), Tag::Open)))
            .chain((1..=3).flat_map(|n| [claim(n, "heron"), done(n, "heron"), merge(n)]))
            .chain([reworking("a fix of one", 1), reworking("a fix of two", 2)]),
    );
    let data = phase_metrics(&l, PhaseId(1));
    let text = phase_text(&PhaseMetrics {
        cost: Cost {
            cache_read_share: Measure::Known(0.973),
            spend_by_seat: [(AgentName("rook".into()), 0.004)].into(),
            ..data.cost.clone()
        },
        where_time_went: WhereTimeWent {
            line: Measure::Known(LineUse {
                window_ms: 1_100,
                busy_ms: 400,
                busy_share: 400. / 1_100.,
            }),
            ..data.where_time_went.clone()
        },
        ..data
    });
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"  cache read share: 0.973"), "{text}");
    assert!(lines.contains(&"    rook: 0.004"), "{text}");
    assert!(lines.contains(&"  reworks per merged: 0.67"), "{text}");
    assert!(lines.contains(&"    busy share: 0.36"), "{text}");
}
