use std::collections::BTreeMap;

use super::*;
use crate::fault::Fault;
use crate::written::running_test;

/// A paused seat that is not running says it is paused on its line,
/// beside what it holds, or beside idle where it holds nothing.
#[test]
fn a_paused_seat_not_running_says_paused_beside_what_it_holds() {
    let heron = Seat {
        seat: "heron".into(),
        role: Role::Lead,
        worktree: None,
        branch: Some("heron".into()),
        rebase: None,
        claim: Some("I-1".into()),
        claim_state: Some("claimed"),
        ahead: Some(0),
        behind: Some(0),
        uncommitted: Some(0),
        paused: true,
        stop_at: Some(StopAt::Claim),
        finishing: false,
        running: false,
        activity: None,
        faults: Vec::new(),
        waits: Vec::new(),
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: None,
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let text = seat_lines(&heron, "../heron");
    let first = text.lines().next().unwrap_or_default();
    assert!(
        first.starts_with("heron") && first.contains("  holds I-1") && first.ends_with("  paused"),
        "{text}"
    );
    let wren = Seat {
        seat: "wren".into(),
        role: Role::Auditor,
        claim: None,
        claim_state: None,
        ..heron
    };
    let text = seat_lines(&wren, "../wren");
    let first = text.lines().next().unwrap_or_default();
    assert!(
        first.starts_with("wren") && first.contains("  idle") && first.ends_with("  paused"),
        "{text}"
    );
}

/// A running seat that is also paused says so on its own line, not
/// at the end of the activity line beneath it.
#[test]
fn a_paused_running_seat_says_paused_on_its_own_line() {
    let s = Seat {
        seat: "heron".into(),
        role: Role::Builder,
        worktree: None,
        branch: Some("heron".into()),
        rebase: None,
        claim: Some("I-3".into()),
        claim_state: Some("claimed"),
        ahead: Some(0),
        behind: Some(0),
        uncommitted: Some(0),
        paused: true,
        stop_at: Some(StopAt::Claim),
        finishing: false,
        running: true,
        activity: Some(Activity {
            last: Some("→ Bash ris done I-3".into()),
            quiet_seconds: 5,
            stuck: false,
        }),
        faults: vec!["cannot write the build cache".into()],
        waits: Vec::new(),
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: Some("opus".into()),
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let text = seat_lines(&s, "../heron");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert_eq!(
        lines[3].trim_start(),
        "on claude with the person's setup, reasoning medium, model opus"
    );
    assert_eq!(
        lines[2].trim_start(),
        "setup fault: cannot write the build cache"
    );
    assert!(
        lines[0].starts_with("heron")
            && lines[0].ends_with("running  paused: finishing, stops at its next claim"),
        "{text}"
    );
    assert!(
        lines[1].trim_start().starts_with("last 5s ago: ") && !lines[1].contains("paused"),
        "{text}"
    );
}

/// A worktree whose head is detached, as git leaves it while a rebase
/// is unfinished, is listed with no branch rather than dropped.
#[test]
fn a_detached_worktree_is_listed_with_no_branch() {
    let list = "worktree /r/repo\nHEAD 1111\nbranch refs/heads/main\n\n\
                worktree /r/repo-rook\nHEAD 2222\ndetached\n\n\
                worktree /r/repo-wren\nHEAD 3333\nbranch refs/heads/wren\n";
    assert_eq!(
        worktrees_listed(list),
        vec![
            Worktree {
                path: "/r/repo".into(),
                branch: Some("main".into()),
            },
            Worktree {
                path: "/r/repo-rook".into(),
                branch: None,
            },
            Worktree {
                path: "/r/repo-wren".into(),
                branch: Some("wren".into()),
            },
        ]
    );
}

/// A stop's reason is written in JSON as its word, the words the JSON
/// contract (`docs/json.md`) and the progress page read.
#[test]
fn a_stop_s_reason_is_written_in_json_as_its_word() {
    for (reason, word) in [
        (StopReason::UsageLimit, "usage_limit"),
        (StopReason::SetupFault, "setup_fault"),
        (StopReason::FaultOver, "fault_over"),
        (StopReason::Paused, "paused"),
        (StopReason::WorkReady, "work_ready"),
        (StopReason::NothingLeft, "nothing_left"),
        (StopReason::Holding, "holding"),
        (StopReason::NoResult, "no_result"),
        (StopReason::Error, "error"),
        (StopReason::Waiting, "waiting"),
    ] {
        let st = Stopped::new(reason, None, Vec::new(), Vec::new(), None);
        let json = serde_json::to_value(&st).unwrap();
        assert_eq!(json["reason"], word);
        // The words every view shows are the JSON's, stated once.
        assert_eq!(json["words"], st.words.as_str());
    }
}

/// A stop's words are its own for each reason: no two reasons are said
/// alike, so a run cut off, a run that failed and a run that finished
/// with an item in hand read apart.
#[test]
fn each_stop_reason_has_words_of_its_own() {
    use itertools::Itertools;
    let reasons = [
        StopReason::UsageLimit,
        StopReason::SetupFault,
        StopReason::Paused,
        StopReason::WorkReady,
        StopReason::NothingLeft,
        StopReason::Holding,
        StopReason::NoResult,
        StopReason::Error,
        StopReason::Waiting,
        StopReason::FaultOver,
    ];
    let words: Vec<String> = reasons
        .iter()
        .map(|r| Stopped::new(*r, None, Vec::new(), Vec::new(), None).words)
        .collect();
    assert_eq!(words.iter().unique().count(), reasons.len(), "{words:?}");
    assert_eq!(
        words[6..8],
        [
            "cut off before its agent tool reported a result",
            "its agent tool reported an error"
        ]
    );
}

/// From run files the test writes: a run cut off with no result, a run
/// that ended on an error and a run that finished holding an item each
/// give their own reason and words, and the last line of the run
/// beside it, leaving out the record that ended it; a closing message
/// is the seat's own words, from its start.
#[test]
fn a_stop_read_from_its_run_file_has_its_reason_and_last_line() {
    let dir = crate::scratch::dir("stop-of");
    let claude = crate::adapter::named(Some("claude")).expect("the claude adapter");
    let codex = crate::adapter::named(Some("codex")).expect("the codex adapter");
    let said = |text: &str| {
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}})
            .to_string()
    };
    let tool = serde_json::json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "name": "Bash", "input": {"command": "cargo test"}}
    ]}})
    .to_string();
    let result = |is_error: bool| {
        serde_json::json!({"type": "result", "subtype": "x", "is_error": is_error, "result": "r"})
            .to_string()
    };
    let cut_off = [said("Starting I-7."), tool.clone()].join("\n");
    let failed = [tool.clone(), result(true)].join("\n");
    let closing = said("I-7 waits on I-5, which has not merged.\nIts changes are put aside.");
    let finished = [tool, closing, result(false)].join("\n");
    let codex_finished = [
        serde_json::json!({"type": "item.completed", "item": {"type": "agent_message", "text": "Done with I-7."}}).to_string(),
        serde_json::json!({"type": "turn.completed"}).to_string(),
    ]
    .join("\n");
    for (reads, output, holds, reason, last, own_words) in [
        (
            claude,
            cut_off,
            false,
            StopReason::NoResult,
            "→ Bash cargo test",
            false,
        ),
        (
            claude,
            failed,
            false,
            StopReason::Error,
            "→ Bash cargo test",
            false,
        ),
        (
            claude,
            finished,
            true,
            StopReason::Holding,
            "I-7 waits on I-5, which has not merged.",
            true,
        ),
        (
            codex,
            codex_finished,
            true,
            StopReason::Holding,
            "Done with I-7.",
            true,
        ),
    ] {
        std::fs::write(dir.join("rook-1.jsonl"), format!("{output}\n")).unwrap();
        let st = stop_of(&dir, "rook", reads, Fault::Clear, false, holds, Vec::new()).unwrap();
        assert_eq!(st.reason, reason, "{output}");
        assert_eq!(
            st.words,
            Stopped::new(reason, None, Vec::new(), Vec::new(), None).words
        );
        assert_eq!(
            st.last,
            Some(crate::runner::LastLine {
                text: last.into(),
                own_words,
            }),
            "{output}"
        );
    }
    // A run that said and did nothing has no last line.
    std::fs::write(dir.join("rook-1.jsonl"), "").unwrap();
    let st = stop_of(&dir, "rook", claude, Fault::Clear, false, false, Vec::new()).unwrap();
    assert_eq!((st.reason, st.last), (StopReason::NoResult, None));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A usage limit's stop is said as the tool's words at the time its run
/// stopped, where the log records it: with the tool's reset words, and
/// without them. Where no time is known its words are as before.
#[test]
fn a_usage_limit_is_said_as_its_tool_s_words_at_the_time_it_said_them() {
    // 2026-12-16 19:36 UTC.
    let at = 1_797_449_760_000;
    let limit = |resets: Option<&str>| {
        Stopped::new(
            StopReason::UsageLimit,
            resets.map(str::to_owned),
            Vec::new(),
            Vec::new(),
            None,
        )
    };
    let dated = limit(Some("3:20am (UTC)")).said_at(Some(at));
    assert_eq!(
        dated.words,
        "usage limit, as its tool said at 2026-12-16 19:36 UTC: resets 3:20am (UTC)"
    );
    assert_eq!(dated.said_at, Some(at));
    assert_eq!(serde_json::to_value(&dated).unwrap()["said_at"], at);
    assert_eq!(
        stop_said(&dated, Role::Builder),
        "stopped: usage limit, as its tool said at 2026-12-16 19:36 UTC: resets 3:20am (UTC)"
    );
    assert_eq!(
        limit(None).said_at(Some(at)).words,
        "usage limit, as its tool said at 2026-12-16 19:36 UTC"
    );
    let undated = limit(Some("3:20am (UTC)")).said_at(None);
    assert_eq!(undated.words, "usage limit, resets 3:20am (UTC)");
    assert_eq!(undated.said_at, None);
}

/// Only a usage limit carries the time its tool said it: a stop for any
/// other reason is not the tool's words, and is kept as it is.
#[test]
fn a_stop_for_another_reason_carries_no_time() {
    for reason in [
        StopReason::SetupFault,
        StopReason::Paused,
        StopReason::NothingLeft,
        StopReason::Holding,
        StopReason::NoResult,
        StopReason::Unreachable,
        StopReason::Error,
        StopReason::Waiting,
    ] {
        let st = Stopped::new(reason, None, Vec::new(), Vec::new(), None);
        assert_eq!(st.clone().said_at(Some(1_797_449_760_000)), st);
    }
}

/// The time a seat's run stopped is its latest `run_stopped`, and only
/// while no run of it has started since: a stop before the latest start
/// is another run's.
#[test]
fn a_run_s_stop_time_is_its_latest_stop_after_its_latest_start() {
    use crate::written::{after, loaded, open, seat, text};
    use ris_core::command::Command;
    use ris_core::ids::Actor;
    let start = |name: &str| Command::RunStart {
        seat: seat(name),
        actor: Actor::Person,
        runner: text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    };
    let stop = |name: &str| Command::RunStop {
        seat: seat(name),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    };
    let never = loaded([open("limits")]);
    assert_eq!(stopped_at(&never, &seat("rook")), None);
    let stopped_once = after(never, [start("rook"), stop("rook")]);
    let recorded = crate::supervise::latest_stop(&stopped_once.log, &seat("rook"))
        .and_then(|n| stopped_once.event(n))
        .map(|e| e.at);
    assert!(recorded.is_some());
    assert_eq!(stopped_at(&stopped_once, &seat("rook")), recorded);
    assert_eq!(stopped_at(&stopped_once, &seat("heron")), None);
    let running_again = after(stopped_once, [start("rook")]);
    assert_eq!(stopped_at(&running_again, &seat("rook")), None);
}

/// A stop recorded after its run's process was gone, well after the run
/// ended, is dated at the run's end (`ended_at`), not at its recording.
#[test]
fn a_stop_recorded_late_is_dated_at_its_run_s_end() {
    use crate::written::{after, loaded, open, seat, text};
    use ris_core::command::Command;
    use ris_core::ids::Actor;
    let start = Command::RunStart {
        seat: seat("rook"),
        actor: Actor::Person,
        runner: text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    };
    // A log written here dates each event by its place in the log (the
    // stop is the third), so the run's end is given a time before the
    // stop's own; which of the two is read is what the test checks.
    let ended = 1;
    let late = Command::RunStop {
        seat: seat("rook"),
        actor: Actor::Person,
        status: None,
        usage: None,
        resets_at: None,
        ended_at: Some(ended),
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    };
    let l = after(loaded([open("limits")]), [start, late]);
    let recorded = crate::supervise::latest_stop(&l.log, &seat("rook"))
        .and_then(|n| l.event(n))
        .map(|e| e.at)
        .unwrap();
    assert!(recorded > ended + 1, "the stop is recorded well after");
    assert_eq!(stopped_at(&l, &seat("rook")), Some(ended));
}

#[test]
fn a_stop_s_reason_is_the_first_that_holds() {
    use crate::runner::RunEnd;
    let limit = || RunEnd::UsageLimit {
        resets: Some("3:20am (UTC)".into()),
        resets_at: Some(1_794_540_000_000),
    };
    let work = || vec!["I-3".to_owned(), "I-5".to_owned()];
    let reason = |end, fault, paused, holds| stopped(end, fault, paused, holds, work()).reason;
    let idle = |end, fault, paused, holds| stopped(end, fault, paused, holds, Vec::new()).reason;
    let (clear, stands, over) = (Fault::Clear, Fault::Stands, Fault::Over);
    // The limit is the run's own ending, whatever else holds.
    assert_eq!(reason(limit(), stands, true, true), StopReason::UsageLimit);
    assert_eq!(
        reason(RunEnd::Finished, stands, true, false),
        StopReason::SetupFault
    );
    assert_eq!(reason(RunEnd::Error, clear, true, true), StopReason::Paused);
    // A fault that is over comes after a pause, and is given only to a
    // run that finished normally: a run that failed keeps its failure.
    assert_eq!(
        reason(RunEnd::Finished, over, true, false),
        StopReason::Paused
    );
    assert_eq!(
        reason(RunEnd::Finished, over, false, true),
        StopReason::FaultOver
    );
    assert_eq!(
        reason(RunEnd::NoResult, over, false, true),
        StopReason::NoResult
    );
    assert_eq!(reason(limit(), over, false, false), StopReason::UsageLimit);
    // Finished holding nothing: with work it could claim, and with none.
    assert_eq!(
        reason(RunEnd::Finished, clear, false, false),
        StopReason::WorkReady
    );
    assert_eq!(
        idle(RunEnd::Finished, clear, false, false),
        StopReason::NothingLeft
    );
    // Finished with an item in hand: holding, whatever is ready.
    assert_eq!(
        reason(RunEnd::Finished, clear, false, true),
        StopReason::Holding
    );
    assert_eq!(
        idle(RunEnd::Finished, clear, false, true),
        StopReason::Holding
    );
    assert!(
        stopped(RunEnd::Finished, clear, false, true, work())
            .ready
            .is_empty()
    );
    // Cut off, and failed: each its own reason, held item or not.
    assert_eq!(
        reason(RunEnd::NoResult, clear, false, true),
        StopReason::NoResult
    );
    assert_eq!(
        reason(RunEnd::NoResult, clear, false, false),
        StopReason::NoResult
    );
    assert_eq!(reason(RunEnd::Error, clear, false, true), StopReason::Error);
    assert_eq!(
        reason(RunEnd::Error, clear, false, false),
        StopReason::Error
    );
    // A service not reached is told apart from an error, held item or
    // not; a setup fault or a pause still comes first.
    assert_eq!(
        reason(RunEnd::Unreachable, clear, false, true),
        StopReason::Unreachable
    );
    assert_eq!(
        reason(RunEnd::Unreachable, clear, false, false),
        StopReason::Unreachable
    );
    assert_eq!(
        reason(RunEnd::Unreachable, clear, true, false),
        StopReason::Paused
    );
    // Only the limit carries a reset time.
    assert_eq!(
        stopped(limit(), clear, false, false, work())
            .resets
            .as_deref(),
        Some("3:20am (UTC)")
    );
    assert_eq!(
        stopped(RunEnd::Finished, stands, false, false, work()).resets,
        None
    );
    // Only a stop with work ready gives the work.
    assert_eq!(
        stopped(RunEnd::Finished, clear, false, false, work()).ready,
        work()
    );
    for end in [limit(), RunEnd::Error, RunEnd::NoResult] {
        assert!(stopped(end, clear, false, false, work()).ready.is_empty());
    }
    assert!(
        stopped(RunEnd::Finished, clear, true, false, work())
            .ready
            .is_empty()
    );
}

#[test]
fn a_stopped_seat_says_why_beside_it() {
    let s = Seat {
        seat: "rook".into(),
        role: Role::Builder,
        worktree: None,
        branch: Some("rook".into()),
        rebase: None,
        claim: None,
        claim_state: None,
        ahead: Some(0),
        behind: Some(0),
        uncommitted: Some(0),
        paused: false,
        stop_at: None,
        finishing: false,
        running: false,
        activity: None,
        faults: Vec::new(),
        waits: Vec::new(),
        stopped: Some(Stopped::new(
            StopReason::UsageLimit,
            Some("3:20am (UTC)".into()),
            Vec::new(),
            Vec::new(),
            None,
        )),
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: Some("ris up rook".into()),
        runner: "claude".into(),
        model: None,
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let text = seat_lines(&s, "../rook");
    assert_eq!(text.lines().count(), 3, "{text}");
    // A seat on a tool that holds it otherwise says by what, a line
    // each beneath the one giving the tool.
    let held = Seat {
        runner: "codex".into(),
        runs_name_model: false,
        held_by: vec!["held by its sandbox".into(), "a beta feature".into()],
        ..s.clone()
    };
    let said = seat_lines(&held, "../rook");
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.len(), 5, "{said}");
    assert!(lines[2].trim_start().starts_with("on codex with"), "{said}");
    assert_eq!(lines[3].trim_start(), "on codex: held by its sandbox");
    assert_eq!(lines[4].trim_start(), "on codex: a beta feature");
    assert!(
        text.lines()
            .next()
            .unwrap()
            .ends_with("idle  stopped: usage limit, resets 3:20am (UTC)"),
        "{text}"
    );
    // Beneath the first line, for every stop, what starts the seat
    // again: nothing by itself, and the command with what comes first.
    for (reason, words, next) in [
        (
            StopReason::UsageLimit,
            "usage limit",
            "`ris up rook` once the limit resets",
        ),
        (
            StopReason::NothingLeft,
            "nothing left to claim",
            "`ris up rook` once there is more for it",
        ),
        (StopReason::Paused, "paused by the person", "`ris up rook`"),
        (
            StopReason::SetupFault,
            "setup fault",
            "`ris status` says what is missing: allow it in [runner], then `ris up rook`",
        ),
        (
            StopReason::Holding,
            "finished with an item in hand",
            "`ris up rook` starts it again to finish what it holds",
        ),
        (
            StopReason::NoResult,
            "cut off before its agent tool reported a result",
            "`ris logs rook` shows where it was cut off, `ris up rook` starts it again",
        ),
        (
            StopReason::Unreachable,
            "its agent tool could not reach its service",
            "`ris up rook` once its agent tool's service can be reached",
        ),
        (
            StopReason::Error,
            "its agent tool reported an error",
            "`ris logs rook` shows the error, `ris up rook` starts it again",
        ),
    ] {
        let s = Seat {
            stopped: Some(Stopped::new(reason, None, Vec::new(), Vec::new(), None)),
            ..s.clone()
        };
        let text = seat_lines(&s, "../rook");
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].ends_with(&format!("stopped: {words}")), "{text}");
        assert_eq!(
            lines[1].trim_start(),
            format!("next: nothing starts it again by itself: {next}"),
            "{text}"
        );
    }
    // A waiting seat starts again by itself, and its line says so.
    let s = Seat {
        stopped: Some(Stopped::new(
            StopReason::Waiting,
            None,
            Vec::new(),
            Vec::new(),
            None,
        )),
        ..s.clone()
    };
    let text = seat_lines(&s, "../rook");
    assert_eq!(
        text.lines().nth(1).unwrap().trim_start(),
        "next: it starts again by itself, or `ris up rook` starts it now",
        "{text}"
    );

    // Stopped with work ready: the work given, and beneath it what to do.
    let s = Seat {
        stopped: Some(Stopped::new(
            StopReason::WorkReady,
            None,
            vec!["I-3".into(), "I-5".into()],
            Vec::new(),
            None,
        )),
        ..s
    };
    let text = seat_lines(&s, "../rook");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert!(
        lines[0].ends_with("idle  stopped: work ready for it: I-3, I-5"),
        "{text}"
    );
    assert_eq!(
        lines[1].trim_start(),
        "next: nothing starts it again by itself: \
         `ris logs rook` shows why it stopped, `ris up rook` starts it again"
    );
    // An attended seat is the person's to run: no command is given.
    let s = Seat { next: None, ..s };
    let text = seat_lines(&s, "../rook");
    assert!(!text.contains("next:"), "{text}");

    // The last line of its run, beneath the first: what it said, marked
    // as its own words, or what it did.
    for (own_words, line) in [
        (
            true,
            "last it said: \"I-7 waits on I-5, which has not merged\"",
        ),
        (false, "last before it stopped: → Bash cargo test"),
    ] {
        let last = crate::runner::LastLine {
            text: if own_words {
                "I-7 waits on I-5, which has not merged".into()
            } else {
                "→ Bash cargo test".into()
            },
            own_words,
        };
        let s = Seat {
            stopped: Some(Stopped::new(
                StopReason::Holding,
                None,
                Vec::new(),
                Vec::new(),
                Some(last),
            )),
            ..s.clone()
        };
        let text = seat_lines(&s, "../rook");
        assert_eq!(text.lines().nth(1).unwrap().trim_start(), line, "{text}");
    }

    let s = Seat { stopped: None, ..s };
    assert!(!seat_lines(&s, "../rook").contains("stopped"));

    // An item handed over says where it stands, a line each beneath the
    // first: its checks, its merge in the line, or merging. The line
    // prints the work's `said`, which is worked out from the stage, the
    // line of merges and the lock, as `work_of` fills it.
    let work = |stage,
                merge_lock: Option<crate::schema::SeatMergeLock>,
                merge_line: Option<crate::schema::SeatMergeLine>| {
        crate::schema::SeatWork {
            item: ris_core::ids::ItemId(9),
            command: "done".into(),
            waited: false,
            said: stage_said(stage, merge_line.as_ref(), merge_lock.as_ref()),
            merge_lock,
            stage,
            merge_line,
            check: None,
        }
    };
    // The seat's second line when `work` is the one item it handed over.
    let second = |work: crate::schema::SeatWork| {
        let s = Seat {
            work: vec![work],
            ..s.clone()
        };
        seat_lines(&s, "../rook")
            .lines()
            .nth(1)
            .unwrap()
            .trim_start()
            .to_owned()
    };
    let lock = || {
        Some(crate::schema::SeatMergeLock {
            holds: false,
            holder: "I-4".into(),
            holder_seat: "heron".into(),
        })
    };
    use crate::schema::WorkStage;
    assert_eq!(
        second(work(WorkStage::Checks, None, None)),
        "I-9 handed over: its checks run"
    );
    assert_eq!(
        second(work(WorkStage::MergeLine, None, None)),
        "I-9 handed over: its merge is in the line"
    );
    // A merge says whose merge it waits for.
    assert_eq!(
        second(work(WorkStage::MergeLine, lock(), None)),
        "I-9 handed over: its merge is in the line; it waits for the merge lock, which I-4 \
         (heron) holds"
    );
    assert_eq!(
        second(work(WorkStage::Merging, lock(), None)),
        "I-9 handed over: it is merging, and holds the merge lock"
    );
    // A merge that waits its turn says what is being merged, for how
    // long, and how many merges are ahead, in place of the lock, which
    // is then the one ahead's.
    let line = crate::schema::SeatMergeLine {
        ahead: 2,
        merging: ris_core::ids::ItemId(4),
        merging_seat: "heron".into(),
        merging_seconds: 12 * 60,
    };
    assert_eq!(
        second(work(WorkStage::MergeLine, lock(), Some(line))),
        "I-9 handed over: its merge is in the line; it waits its turn to merge: I-4 (heron) \
         is being merged, for 12m, and 2 merges are ahead of it"
    );
    // The line prints the words the work carries and works out none of
    // its own.
    let carried = crate::schema::SeatWork {
        said: "the words it carries".into(),
        ..work(WorkStage::Checks, None, None)
    };
    assert_eq!(second(carried), "I-9 handed over: the words it carries");
}

/// A merge is told what it waits for in the line of merges: the item
/// being merged, its seat, for how long, and how many are ahead. The
/// merge whose turn it is, one not in the line and the work of `ris
/// done` are told nothing of it.
#[test]
fn a_merge_is_told_what_it_waits_for_in_the_line() {
    use ris_core::event::Structure;
    use ris_core::ids::{AgentName, ItemId};
    let at = |item: u32, kind: crate::work::Kind, seat: &str| crate::work::Running {
        item: ItemId(item),
        kind,
        seat: seat.into(),
        waited: true,
        dir: std::path::PathBuf::new(),
    };
    let work = [
        at(1, crate::work::Kind::Done, "rook"),
        at(2, crate::work::Kind::Merge, "heron"),
        at(3, crate::work::Kind::Merge, "rook"),
        at(5, crate::work::Kind::Merge, "wren"),
    ];
    let asked = |item: u32, seat: &str| Structure::MergeAsked {
        item: ItemId(item),
        seat: AgentName(seat.to_owned()),
    };
    let records = [(1000, asked(2, "heron")), (2000, asked(3, "rook"))];
    let line = crate::merge_line::line_of(records.iter().map(|(at, s)| (*at, s)));
    let state = ris_core::state::State::default();
    let waits = |seat: &str| {
        work_of(&work, None, &line, &no_clock(), 61_000, &state, seat)
            .into_iter()
            .map(|w| (w.item.0, w.merge_line))
            .collect::<Vec<_>>()
    };
    assert_eq!(waits("heron"), [(2, None)]);
    assert_eq!(
        waits("rook"),
        [
            (1, None),
            (
                3,
                Some(crate::schema::SeatMergeLine {
                    ahead: 1,
                    merging: ItemId(2),
                    merging_seat: "heron".into(),
                    merging_seconds: 60,
                })
            )
        ]
    );
    assert_eq!(waits("wren"), [(5, None)]);
    // Each piece of work carries where it stands in the words `ris
    // status` says after `handed over: `, for the Progress view.
    let said: Vec<(u32, String)> = work_of(&work, None, &line, &no_clock(), 61_000, &state, "rook")
        .into_iter()
        .map(|w| (w.item.0, w.said))
        .collect();
    assert_eq!(
        said,
        [
            (1, "its checks run".to_owned()),
            (
                3,
                "its merge is in the line; it waits its turn to merge: I-2 (heron) is being \
                 merged, for 1m, and 1 merge is ahead of it"
                    .to_owned()
            ),
        ]
    );
}

/// What brings a seat back is said in the summary's words: for a seat
/// that waits, that it starts again by itself and that the command
/// starts it now; for one that stopped otherwise, what [`next_said`]
/// says; the command alone for one that has not run; and nothing where
/// there is no command.
#[test]
fn what_brings_a_seat_back_is_said_in_the_summary_s_words() {
    let of = |reason| Stopped::new(reason, None, Vec::new(), Vec::new(), None);
    assert_eq!(
        back_said("rook", Some(&of(StopReason::Waiting)), Some("ris up rook")).as_deref(),
        Some("it starts again by itself, or `ris up rook` starts it now")
    );
    assert_eq!(
        back_said("rook", Some(&of(StopReason::Paused)), Some("ris up rook")).as_deref(),
        Some("nothing starts it again by itself: `ris up rook`")
    );
    assert_eq!(
        back_said("rook", None, Some("ris up rook")).as_deref(),
        Some("`ris up rook`")
    );
    assert_eq!(
        back_said("rook", Some(&of(StopReason::Waiting)), None),
        None
    );
}

/// The work of `ris done` runs its item's checks until the item is done,
/// and then its merge, which waits for the merge lock or holds it.
#[test]
fn work_stands_at_its_checks_then_in_the_merge_line_then_merging() {
    use crate::schema::WorkStage;
    use crate::work::Kind;
    assert_eq!(work_stage(Kind::Done, false, false), WorkStage::Checks);
    assert_eq!(work_stage(Kind::Done, false, true), WorkStage::Checks);
    assert_eq!(work_stage(Kind::Done, true, false), WorkStage::MergeLine);
    assert_eq!(work_stage(Kind::Done, true, true), WorkStage::Merging);
    assert_eq!(work_stage(Kind::Merge, true, false), WorkStage::MergeLine);
    assert_eq!(work_stage(Kind::Merge, true, true), WorkStage::Merging);
}

/// Of the work running apart from its command, a seat is given its own.
#[test]
fn a_seat_is_given_its_own_work_only() {
    let at = |item: u32, kind: crate::work::Kind, seat: &str| crate::work::Running {
        item: ris_core::ids::ItemId(item),
        kind,
        seat: seat.into(),
        waited: true,
        dir: std::path::PathBuf::new(),
    };
    let work = [
        at(1, crate::work::Kind::Done, "rook"),
        at(2, crate::work::Kind::Merge, "heron"),
        at(3, crate::work::Kind::Merge, "rook"),
    ];
    let line = crate::merge_line::Line::default();
    let state = ris_core::state::State::default();
    let commands: Vec<(u32, String)> = work_of(&work, None, &line, &no_clock(), 0, &state, "rook")
        .into_iter()
        .map(|w| (w.item.0, w.command))
        .collect();
    assert_eq!(commands, [(1, "done".into()), (3, "merge".into())]);
    assert!(work_of(&work, None, &line, &no_clock(), 0, &state, "kestrel").is_empty());
}

/// Each merge is told whether it holds the merge lock, or which merge
/// it waits for; the work of `ris done` and work with no holder recorded
/// are told nothing of it.
#[test]
fn a_merge_is_told_where_it_stands_with_the_merge_lock() {
    let at = |item: u32, kind: crate::work::Kind, seat: &str| crate::work::Running {
        item: ris_core::ids::ItemId(item),
        kind,
        seat: seat.into(),
        waited: true,
        dir: std::path::PathBuf::new(),
    };
    let work = [
        at(1, crate::work::Kind::Done, "rook"),
        at(2, crate::work::Kind::Merge, "heron"),
        at(3, crate::work::Kind::Merge, "rook"),
    ];
    let holder = crate::merge_lock::Holder {
        of: "I-2".into(),
        seat: "heron".into(),
    };
    let state = ris_core::state::State::default();
    let stands = |seat: &str, h: Option<&crate::merge_lock::Holder>| {
        work_of(
            &work,
            h,
            &crate::merge_line::Line::default(),
            &no_clock(),
            0,
            &state,
            seat,
        )
        .into_iter()
        .map(|w| {
            (
                w.item.0,
                w.merge_lock.map(|m| (m.holds, m.holder, m.holder_seat)),
            )
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(
        stands("heron", Some(&holder)),
        [(2, Some((true, "I-2".to_owned(), "heron".to_owned())))]
    );
    assert_eq!(
        stands("rook", Some(&holder)),
        [
            (1, None),
            (3, Some((false, "I-2".to_owned(), "heron".to_owned())))
        ]
    );
    assert_eq!(stands("rook", None), [(1, None), (3, None)]);
}

/// Every seat says which agent tool runs it, whether with the person's
/// own setup for it, at which reasoning level, and on which model: the
/// one its binding asks for, or the tool's default, which `ris logs`
/// gives for a tool whose output says it and which is recorded nowhere
/// for one whose output does not. On each adapter, with a model and
/// without, with a level and without, and with the setup and without.
#[test]
fn every_seat_says_its_runner_and_its_model() {
    let seat = |runner: &str, model: Option<&str>| {
        let adapter = crate::adapter::named(Some(runner)).unwrap();
        let binding = crate::config::AgentConfig {
            role: Role::Builder,
            runner: Some(runner.to_owned()),
            model: None,
            reasoning: (runner == "codex").then(|| "xhigh".to_owned()),
            person_setup: (runner == "codex").then_some(false),
            allow_read: Vec::new(),
            allow_write: Vec::new(),
            start: true,
            hold_back: BTreeMap::new(),
        };
        Seat {
            seat: "rook".into(),
            role: Role::Builder,
            worktree: None,
            branch: Some("rook".into()),
            rebase: None,
            claim: None,
            claim_state: None,
            ahead: Some(0),
            behind: Some(0),
            uncommitted: Some(0),
            paused: false,
            stop_at: None,
            finishing: false,
            running: false,
            activity: None,
            faults: Vec::new(),
            waits: Vec::new(),
            stopped: None,
            last_run: None,
            usage: None,
            usage_unread: None,
            hold_back: BTreeMap::new(),
            hold_back_unmatched: Vec::new(),
            next: None,
            runner: runner.into(),
            model: model.map(str::to_owned),
            runs_name_model: adapter.names_model(),
            reasoning: binding.reasoning_level().to_owned(),
            person_setup: crate::config::RunnerConfig::default().loads_person_setup(&binding),
            held_by: Vec::new(),
            work: Vec::new(),
            checkpoints: Vec::new(),
            checkpoints_refused: Vec::new(),
        }
    };
    let said = |s: Seat| {
        seat_lines(&s, "../rook")
            .lines()
            .nth(1)
            .unwrap()
            .trim()
            .to_owned()
    };
    assert_eq!(
        said(seat("claude", Some("claude-opus-5-5"))),
        "on claude with the person's setup, reasoning medium, model claude-opus-5-5"
    );
    assert_eq!(
        said(seat("codex", Some("gpt-5.5"))),
        "on codex without the person's setup, reasoning xhigh, model gpt-5.5"
    );
    assert_eq!(
        said(seat("claude", None)),
        "on claude with the person's setup, reasoning medium, model: the tool's default; \
         `ris logs rook` gives the one a run used"
    );
    assert_eq!(
        said(seat("codex", None)),
        "on codex without the person's setup, reasoning xhigh, model: the tool's default, \
         which its runs do not record; give one in the seat's binding to know it"
    );
    // A seat whose tool reported its usage says it beneath; one whose
    // tool reported none says nothing of it.
    let report = crate::usage_windows::Report {
        read_at: 1_798_138_490_000,
        windows: vec![crate::usage_windows::Window {
            name: "five_hour".into(),
            used: 0.37,
            resets_at: Some(1_798_143_000_000),
            length_mins: None,
        }],
    };
    let reported = Seat {
        usage: Some(report.clone()),
        ..seat("claude", Some("claude-opus-5-5"))
    };
    let lines: Vec<String> = seat_lines(&reported, "../rook")
        .lines()
        .map(|l| l.trim().to_owned())
        .collect();
    assert_eq!(
        lines[1..],
        [
            "on claude with the person's setup, reasoning medium, model claude-opus-5-5".to_owned(),
            crate::usage_windows::said(&report),
        ]
    );
    let json = serde_json::to_value(&reported).unwrap();
    assert_eq!(
        json["usage"],
        serde_json::json!({"read_at": 1_798_138_490_000_u64, "windows": [
            {"name": "five_hour", "used": 0.37, "resets_at": 1_798_143_000_000_u64}]})
    );
    let quiet = seat("claude", None);
    assert!(!seat_lines(&quiet, "../rook").contains("usage"));
    // A seat whose tool was asked and gave no report says what it
    // answered, where the report would be.
    let unread = Seat {
        usage_unread: Some("the tool answered with an error: not logged in".into()),
        ..seat("codex", Some("some-model"))
    };
    let lines: Vec<String> = seat_lines(&unread, "../rook")
        .lines()
        .map(|l| l.trim().to_owned())
        .collect();
    assert_eq!(
        lines.last().map(String::as_str),
        Some(
            "usage could not be read from its tool: the tool answered with an error: not logged in"
        )
    );
    assert_eq!(
        serde_json::to_value(&unread).unwrap()["usage_unread"],
        "the tool answered with an error: not logged in"
    );
    assert_eq!(
        serde_json::to_value(&quiet).unwrap()["usage"],
        serde_json::Value::Null
    );
    // A seat with thresholds says them beneath its usage, with any whose
    // window its report does not give.
    let thresholds: BTreeMap<String, crate::hold_back::Percent> =
        [("five_hour", "90%"), ("seven_day_opus", "10%")]
            .into_iter()
            .map(|(w, s)| (w.to_owned(), crate::hold_back::Percent::parse(s).unwrap()))
            .collect();
    let holds = Seat {
        hold_back: thresholds,
        hold_back_unmatched: vec!["seven_day_opus".into()],
        ..reported
    };
    let lines: Vec<String> = seat_lines(&holds, "../rook")
        .lines()
        .map(|l| l.trim().to_owned())
        .collect();
    assert_eq!(
        lines.last().map(String::as_str),
        Some(
            "holds back at five_hour at 90%, seven_day_opus at 10%; not in its tool's \
             report, so nothing to be compared with: seven_day_opus"
        )
    );
    let json = serde_json::to_value(&holds).unwrap();
    assert_eq!(
        json["hold_back"],
        serde_json::json!({"five_hour": "90%", "seven_day_opus": "10%"})
    );
    assert_eq!(
        json["hold_back_unmatched"],
        serde_json::json!(["seven_day_opus"])
    );
}

/// A seat's line in the summary: running and on what, or why it
/// stopped with the command that brings it back and what comes before
/// that command. A running seat and an attended one give no command.
#[test]
fn a_summary_line_says_what_brings_a_stopped_seat_back() {
    use crate::schema::SummarySeat;
    let seat = |stopped: Option<StopReason>| SummarySeat {
        seat: "rook".into(),
        role: Role::Builder,
        running: false,
        claim: None,
        claim_state: None,
        activity: None,
        stopped: stopped.map(|reason| {
            let ready = if reason == StopReason::WorkReady {
                vec!["I-3".into()]
            } else {
                Vec::new()
            };
            Stopped::new(reason, None, ready, Vec::new(), None)
        }),
        attended: false,
        next: Some("ris up rook".into()),
        // The line is worked out from `stopped` and `next`.
        stop_said: None,
        next_said: None,
        merge_line: None,
        work: Vec::new(),
        in_hand: Vec::new(),
        waits: Vec::new(),
        faults: Vec::new(),
        run: None,
    };
    for (reason, line) in [
        (
            StopReason::UsageLimit,
            "stopped: usage limit, idle; nothing starts it again by itself: \
             `ris up rook` once the limit resets",
        ),
        (
            StopReason::SetupFault,
            "stopped: setup fault, idle; nothing starts it again by itself: \
             `ris status` says what is missing: allow it in [runner], then `ris up rook`",
        ),
        (
            StopReason::Paused,
            "stopped: paused by the person, idle; nothing starts it again by itself: \
             `ris up rook`",
        ),
        (
            StopReason::WorkReady,
            "stopped: work ready for it: I-3, idle; nothing starts it again by itself: \
             `ris logs rook` shows why it stopped, `ris up rook` starts it again",
        ),
        (
            StopReason::NothingLeft,
            "stopped: nothing left to claim, idle; nothing starts it again by itself: \
             `ris up rook` once there is more for it",
        ),
        (
            StopReason::Holding,
            "stopped: finished with an item in hand, idle; nothing starts it again by \
             itself: `ris up rook` starts it again to finish what it holds",
        ),
        (
            StopReason::NoResult,
            "stopped: cut off before its agent tool reported a result, idle; nothing starts \
             it again by itself: `ris logs rook` shows where it was cut off, `ris up rook` \
             starts it again",
        ),
        (
            StopReason::Error,
            "stopped: its agent tool reported an error, idle; nothing starts it again by \
             itself: `ris logs rook` shows the error, `ris up rook` starts it again",
        ),
        (
            StopReason::Waiting,
            "waiting for an item to claim, a decision to follow up or one sent back to write \
             again, idle; it starts again by itself, or `ris up rook` starts it now",
        ),
    ] {
        assert_eq!(
            summary_line(&seat(Some(reason))),
            format!("{:<10} {line}", "rook")
        );
    }

    // Running: what it holds, no command; a quiet one is marked.
    let s = SummarySeat {
        running: true,
        next: None,
        claim: Some("I-7".into()),
        ..seat(None)
    };
    assert_eq!(summary_line(&s), "rook       running, on I-7");
    // Its merge waits its turn: what it waits for, in the words of
    // `ris status`.
    let waiting = crate::schema::SummarySeat {
        claim_state: Some("done"),
        merge_line: Some(crate::schema::SeatMergeLine {
            ahead: 2,
            merging: ris_core::ids::ItemId(4),
            merging_seat: "kite".into(),
            merging_seconds: 240,
        }),
        ..s.clone()
    };
    assert_eq!(
        summary_line(&waiting),
        "rook       running, on I-7 (done, not merged); it waits its turn to merge: \
         I-4 (kite) is being merged, for 4m, and 2 merges are ahead of it"
    );
    let s = SummarySeat {
        activity: Some(Activity {
            last: None,
            quiet_seconds: 900,
            stuck: true,
        }),
        ..s
    };
    assert_eq!(
        summary_line(&s),
        "rook       running, on I-7; possibly stuck: quiet 15m, `ris logs rook` shows its output"
    );

    // Stopped with a done item not merged: on it, with its state, and
    // that nothing starts it again by itself, and the command that does
    // to finish it.
    let s = SummarySeat {
        claim: Some("I-7".into()),
        claim_state: Some("done"),
        ..seat(Some(StopReason::Holding))
    };
    assert_eq!(
        summary_line(&s),
        "rook       stopped: finished with an item in hand, on I-7 (done, not merged); \
         nothing starts it again by itself: `ris up rook` starts it again to finish what it holds"
    );

    // Attended and not running: the person's to run, so no command.
    let s = SummarySeat {
        attended: true,
        next: None,
        ..seat(None)
    };
    assert_eq!(summary_line(&s), "rook       attended, idle");

    // Stopped on its limit, which the supervisor starts it again from
    // once the limit resets: when, in UTC.
    let limit = Stopped::new(
        StopReason::UsageLimit,
        Some("Dec 12th, 2026 9:00 AM UTC".into()),
        Vec::new(),
        Vec::new(),
        None,
    );
    let s = SummarySeat {
        stopped: Some(Stopped {
            restarts_at: Some(1_797_066_000_000),
            ..limit
        }),
        ..seat(None)
    };
    assert_eq!(
        summary_line(&s),
        "rook       stopped: usage limit, resets Dec 12th, 2026 9:00 AM UTC, idle; it starts \
         again by itself once its limit resets, at 2026-12-12 09:00 UTC, or `ris up rook` \
         starts it now"
    );

    // Stopped because its tool could not reach its service, which the
    // supervisor starts it again from to try once more: when, in UTC.
    let unreachable = Stopped::new(StopReason::Unreachable, None, Vec::new(), Vec::new(), None);
    let s = SummarySeat {
        stopped: Some(Stopped {
            restarts_at: Some(1_797_066_000_000),
            ..unreachable
        }),
        ..seat(None)
    };
    assert_eq!(
        summary_line(&s),
        "rook       stopped: its agent tool could not reach its service, idle; it starts again \
         by itself at 2026-12-12 09:00 UTC, to try its service again, or `ris up rook` starts \
         it now"
    );
}

/// A seat that holds back near its usage limit is shown so, with the
/// window, the share, the threshold and the reset, in place of any stop
/// but one the person has to see to first; and what starts it again.
#[test]
fn a_seat_that_holds_back_is_shown_held_back_with_the_window_and_its_reset() {
    let held = crate::hold_back::Held {
        windows: vec![crate::hold_back::Holding {
            window: "five_hour".into(),
            used: 92,
            threshold: crate::hold_back::Percent::parse("90%").unwrap(),
            resets_at: 1_797_066_000_000,
        }],
        until: 1_797_066_000_000,
    };
    let of = |reason| Stopped::new(reason, None, Vec::new(), Vec::new(), None);
    for stands in [
        StopReason::UsageLimit,
        StopReason::SetupFault,
        StopReason::Paused,
    ] {
        assert_eq!(of(stands).held_back(held.clone()).reason, stands);
    }
    for reason in [
        StopReason::Waiting,
        StopReason::WorkReady,
        StopReason::NothingLeft,
        StopReason::Holding,
    ] {
        let shown = of(reason).held_back(held.clone());
        assert_eq!(shown.reason, StopReason::HeldBack, "{reason:?}");
        assert_eq!(shown.held_back.as_ref(), Some(&held));
        assert_eq!(
            shown.words,
            "held back near its usage limit: five_hour 92% used, at its threshold of 90%, \
             resets 2026-12-12 09:00 UTC"
        );
    }
    let seat = |restarts_at| crate::schema::SummarySeat {
        seat: "rook".into(),
        role: Role::Builder,
        running: false,
        claim: None,
        claim_state: None,
        activity: None,
        stopped: Some(Stopped {
            restarts_at,
            ..of(StopReason::NothingLeft).held_back(held.clone())
        }),
        attended: false,
        next: Some("ris up rook".into()),
        stop_said: None,
        next_said: None,
        merge_line: None,
        work: Vec::new(),
        in_hand: Vec::new(),
        waits: Vec::new(),
        faults: Vec::new(),
        run: None,
    };
    assert_eq!(
        summary_line(&seat(Some(1_797_066_000_000))),
        "rook       stopped: held back near its usage limit: five_hour 92% used, at its \
         threshold of 90%, resets 2026-12-12 09:00 UTC, idle; it starts again by itself once \
         the window resets, at 2026-12-12 09:00 UTC; its threshold is changed with `ris seat \
         set rook --hold-back` or `--clear-hold-back`"
    );
    assert_eq!(
        summary_line(&seat(None)),
        "rook       stopped: held back near its usage limit: five_hour 92% used, at its \
         threshold of 90%, resets 2026-12-12 09:00 UTC, idle; nothing starts it again by \
         itself: it takes nothing new until the window resets; its threshold is changed with \
         `ris seat set rook --hold-back` or `--clear-hold-back`, then `ris up rook`"
    );
    let json = serde_json::to_value(of(StopReason::NothingLeft).held_back(held)).unwrap();
    assert_eq!(json["reason"], "held_back");
    assert_eq!(json["held_back"]["until"], 1_797_066_000_000_u64);
    assert_eq!(json["held_back"]["windows"][0]["threshold"], "90%");
}

/// A seat that holds back with nothing in hand is started by the
/// supervisor once its hold ends where the person brought it up, though
/// its last stop is from a phase before the open one and so records
/// nothing that starts it; a start its stop records waits for the hold
/// as well, except where the person brought the seat up, which the
/// supervisor reads first; and a seat neither brought up nor with such a
/// stop is not started by the hold's end.
#[test]
fn a_held_seat_restarts_when_its_hold_ends_where_the_supervisor_would_start_it() {
    use crate::written::{after, loaded, open, seat, text};
    use ris_core::command::Command;
    use ris_core::ids::Actor;
    let rook = crate::supervise::Seat {
        name: seat("rook"),
        role: crate::config::Role::Builder,
    };
    let start = || Command::RunStart {
        seat: seat("rook"),
        actor: Actor::Person,
        runner: text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    };
    let stop = |resets_at: Option<u64>| Command::RunStop {
        seat: seat("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    };
    let up = || Command::Up {
        seats: vec![seat("rook")],
        finish: false,
        actor: Actor::Person,
    };
    let stop_at = |l: &crate::project::Loaded| {
        crate::supervise::latest_stop(&l.log, &seat("rook"))
            .and_then(|n| l.event(n))
            .map(|e| e.at)
            .unwrap()
    };

    // Stopped with nothing in hand in one phase, and a new phase opened.
    let earlier = after(
        loaded([open("first")]),
        [start(), stop(None), Command::PhaseClose, open("second")],
    );
    let until = stop_at(&earlier) + 60_000;
    assert_eq!(held_restart(&earlier, &rook, true, until), None);
    // The person runs `ris up` for it: the supervisor starts it once the
    // hold ends, whether or not it waits for work.
    let brought_up = after(earlier, [up()]);
    assert_eq!(held_restart(&brought_up, &rook, true, until), Some(until));
    assert_eq!(held_restart(&brought_up, &rook, false, until), Some(until));

    // A stop in the open phase on its usage limit, which resets at
    // `resets`: the seat starts at the later of that and the hold's end.
    let limited = after(loaded([open("limits")]), [start(), stop(None)]);
    let resets = stop_at(&limited) + 60_000;
    let limited = after(limited, [start(), stop(Some(resets))]);
    assert_eq!(
        held_restart(&limited, &rook, true, resets + 1_000),
        Some(resets + 1_000)
    );
    assert_eq!(
        held_restart(&limited, &rook, true, resets - 1_000),
        Some(resets)
    );
    // Brought up by the person after that stop: the look after the hold
    // ends reads the log, where being brought up comes before the
    // recorded reset, so the seat starts at the hold's end even where
    // that is before the reset.
    let limited_up = after(limited, [up()]);
    assert_eq!(
        held_restart(&limited_up, &rook, true, resets - 1_000),
        Some(resets - 1_000)
    );
}

/// A time as `ris status` writes it: in UTC, to the minute.
#[test]
fn a_time_is_written_in_utc_to_the_minute() {
    assert_eq!(clock(1_797_066_000_000), "2026-12-12 09:00 UTC");
    assert_eq!(clock(1_797_066_059_999), "2026-12-12 09:00 UTC");
    assert_eq!(clock(0), "1970-01-01 00:00 UTC");
}

/// Follow-ups waiting are taken up by a running seat at its next item;
/// with none running, by the seats `ris up` starts. A running auditor
/// takes none up: its queue is `ris audit`.
#[test]
fn the_follow_up_line_says_who_takes_them_up() {
    use crate::schema::SummarySeat;
    assert_eq!(follow_ups_line(0, true), "");
    assert_eq!(
        follow_ups_line(2, true),
        "2 taken decision(s) wait for a follow-up (`ris decision follow-ups`): \
         a running seat takes them up at its next item\n"
    );
    assert_eq!(
        follow_ups_line(1, false),
        "1 taken decision(s) wait for a follow-up (`ris decision follow-ups`): \
         no seat is running to take them up: `ris up` starts the seats\n"
    );
    let seat = |role: Role, running: bool| SummarySeat {
        seat: "rook".into(),
        role,
        running,
        claim: None,
        claim_state: None,
        activity: None,
        stopped: None,
        stop_said: None,
        attended: false,
        next: None,
        next_said: None,
        merge_line: None,
        work: Vec::new(),
        in_hand: Vec::new(),
        waits: Vec::new(),
        faults: Vec::new(),
        run: None,
    };
    let running = crate::render::follower_running;
    assert!(running(&[seat(Role::Builder, true)]));
    assert!(running(&[seat(Role::Lead, true)]));
    assert!(running(&[seat(Role::Advisor, true)]));
    assert!(!running(&[seat(Role::Auditor, true)]));
    assert!(!running(&[seat(Role::Builder, false)]));
    assert!(!running(&[]));
}

/// A clock with no check in hand and no runs.
fn no_clock() -> crate::check_clock::Clock {
    crate::check_clock::Clock::default()
}

/// Handed-over work of I-9 at its checks, running `check`.
fn checking(check: Option<crate::schema::RunningCheck>) -> crate::schema::SeatWork {
    crate::written::at_checks(9, check)
}

/// A check is said with its command, how long it has run, its usual
/// time and the runs that is from, and the seats running it too; with
/// no passing run, that there is none to go by.
#[test]
fn a_running_check_is_said_with_its_time_and_its_usual_time() {
    assert_eq!(
        check_said(&running_test(false)),
        "check test of ris done running for 25m, usually 6m (the median of 4 passing runs); \
         kite also runs test now, and they slow each other"
    );
    let alone = crate::schema::RunningCheck {
        stage: ris_core::primitives::CheckStage::Merge,
        usual_seconds: None,
        usual_runs: 0,
        alongside: Vec::new(),
        ..running_test(false)
    };
    assert_eq!(
        check_said(&alone),
        "check test of its merge running for 25m, no passing run in this phase to go by"
    );
}

/// While a seat's handed-over work runs it is marked possibly stuck from
/// the check and not from its quiet; with no such work, from its quiet
/// as before.
#[test]
fn possibly_stuck_is_said_from_the_check_while_work_runs() {
    let quiet = Activity {
        last: None,
        quiet_seconds: 3600,
        stuck: true,
    };
    assert_eq!(
        stuck_said(Some(&quiet), &[]).as_deref(),
        Some("possibly stuck: quiet 1h")
    );
    assert_eq!(stuck_said(Some(&quiet), &[checking(None)]), None);
    assert_eq!(
        stuck_said(Some(&quiet), &[checking(Some(running_test(false)))]),
        None
    );
    assert_eq!(
        stuck_said(None, &[checking(Some(running_test(true)))]).as_deref(),
        Some("possibly stuck: check test has run 25m, usually 6m")
    );
}

/// A seat's status gives the check its handed-over work runs beneath
/// the line that says where the work stands, and marks it from the
/// check.
#[test]
fn a_seat_with_work_running_names_the_check_beneath_it() {
    let s = Seat {
        seat: "rook".into(),
        role: Role::Builder,
        worktree: None,
        branch: Some("rook".into()),
        rebase: None,
        claim: Some("I-9".into()),
        claim_state: Some("claimed"),
        ahead: Some(1),
        behind: Some(0),
        uncommitted: Some(0),
        paused: false,
        stop_at: None,
        finishing: false,
        running: true,
        activity: Some(Activity {
            last: Some("→ Bash ris done I-9".into()),
            quiet_seconds: 25 * 60,
            stuck: true,
        }),
        faults: Vec::new(),
        waits: Vec::new(),
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: Some("opus".into()),
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: vec![checking(Some(running_test(true)))],
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let text = seat_lines(&s, "../rook");
    let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
    assert!(
        lines[0].ends_with("running  possibly stuck: check test has run 25m, usually 6m"),
        "{text}"
    );
    assert_eq!(lines[2], "I-9 handed over: its checks run");
    assert_eq!(lines[3], check_said(&running_test(true)));
    let summary = crate::schema::SummarySeat {
        seat: "rook".into(),
        role: Role::Builder,
        running: true,
        claim: Some("I-9".into()),
        claim_state: Some("claimed"),
        activity: s.activity.clone(),
        stopped: None,
        stop_said: None,
        attended: false,
        next: None,
        next_said: None,
        merge_line: None,
        work: vec![checking(Some(running_test(false)))],
        in_hand: vec![ris_core::ids::ItemId(9)],
        waits: Vec::new(),
        faults: Vec::new(),
        run: None,
    };
    assert_eq!(summary_line(&summary), "rook       running, on I-9");
}

/// With nothing opened, a seat's line in `ris summary` and in `ris
/// status` says what its item in hand waits on and that thing's state,
/// in the same words.
#[test]
fn a_seat_s_line_names_what_its_item_waits_on_and_its_state() {
    use ris_core::ids::ItemId;
    let wait = crate::schema::SeatWait {
        item: ItemId(9),
        on: "I-4".into(),
        state: "done, not merged".into(),
        said: crate::held::said(ItemId(9), "I-4", "done, not merged"),
    };
    assert_eq!(wait.said, "I-9 waits on I-4 (done, not merged)");
    let summary = crate::schema::SummarySeat {
        seat: "rook".into(),
        role: Role::Builder,
        running: true,
        claim: Some("I-9".into()),
        claim_state: Some("claimed"),
        activity: None,
        stopped: None,
        stop_said: None,
        attended: false,
        next: None,
        next_said: None,
        merge_line: None,
        work: Vec::new(),
        in_hand: vec![ItemId(9)],
        waits: vec![wait.clone()],
        faults: Vec::new(),
        run: None,
    };
    assert_eq!(
        summary_line(&summary),
        "rook       running, on I-9; I-9 waits on I-4 (done, not merged)"
    );
    let s = Seat {
        seat: "rook".into(),
        role: Role::Builder,
        worktree: None,
        branch: Some("rook".into()),
        rebase: None,
        claim: Some("I-9".into()),
        claim_state: Some("claimed"),
        ahead: Some(0),
        behind: Some(0),
        uncommitted: Some(0),
        paused: false,
        stop_at: None,
        finishing: false,
        running: true,
        activity: None,
        faults: Vec::new(),
        waits: vec![wait],
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: None,
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let text = seat_lines(&s, "w");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    assert!(
        lines.contains(&"I-9 waits on I-4 (done, not merged)"),
        "{lines:?}"
    );
}

/// A seat's line in `ris status` says where it works, or the command
/// that gives it a worktree, its commits ahead of and behind the phase
/// branch, and what it holds: an item done and not merged is said so.
/// What git is read to say of each seat is the process test's
/// (`tests/status.rs`).
#[test]
fn a_seat_s_status_line_says_where_it_works_and_what_it_holds() {
    let seat = |claim_state: &'static str, ahead: u32| Seat {
        seat: "rook".into(),
        role: Role::Builder,
        worktree: None,
        branch: Some("rook".into()),
        rebase: None,
        claim: Some("I-1".into()),
        claim_state: Some(claim_state),
        ahead: Some(ahead),
        behind: Some(0),
        uncommitted: Some(1),
        paused: false,
        stop_at: None,
        finishing: false,
        running: false,
        activity: None,
        faults: Vec::new(),
        waits: Vec::new(),
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: None,
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let first = |s: &Seat| {
        seat_lines(s, "../proj-rook")
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    let claimed = first(&seat("claimed", 1));
    assert!(
        claimed.contains("+1 -0") && claimed.contains("holds I-1") && !claimed.contains("done"),
        "{claimed}"
    );
    let done = first(&seat("done", 0));
    assert!(done.contains("holds I-1 (done, not merged)"), "{done}");

    assert_eq!(place(None, "kite"), "no worktree (ris worktree kite)");
    assert_eq!(place(Some("../proj-rook".into()), "rook"), "../proj-rook");

    // A checkpoint of what it holds, and an attempt that made none, are
    // each a line of their own beneath it.
    let kept = Seat {
        checkpoints: vec![crate::schema::Checkpoint {
            item: ris_core::ids::ItemId(1),
            branch: "checkpoint/I-1".into(),
            seat: AgentName("rook".into()),
            commit: ris_core::ids::CommitHash("0123456789abcdef".into()),
            left_unmerged: false,
            keeps: None,
        }],
        checkpoints_refused: vec![crate::schema::CheckpointRefused {
            item: ris_core::ids::ItemId(2),
            why: "its commit fails the scan a commit must pass: notes.md:3: a denylisted term"
                .into(),
        }],
        ..seat("claimed", 1)
    };
    let pad = " ".repeat(10);
    let text = seat_lines(&kept, "../proj-rook");
    assert!(
        text.contains(&format!(
            "\n{pad} checkpoint of I-1: branch checkpoint/I-1 (0123456789ab) holds the work rook \
             left unfinished when its run ended on a usage limit: what it had committed, and the \
             changed and new files of its worktree\n\
             {pad} no checkpoint of I-2 was made: its commit fails the scan a commit must pass: \
             notes.md:3: a denylisted term\n"
        )),
        "{text}"
    );
}

/// A seat's line says how far a running seat under a pause goes, that a
/// stopped one paused at its commit has its merge wait for `ris up`,
/// and that one brought up to finish takes nothing new.
#[test]
fn a_seat_s_pause_is_said_with_how_far_it_goes() {
    use ris_core::primitives::StopAt;
    assert_eq!(
        pause_said(Some(StopAt::Claim), false, true),
        "  paused: finishing, stops at its next claim"
    );
    assert_eq!(
        pause_said(Some(StopAt::Commit), false, true),
        "  paused: finishing, stops at its commit"
    );
    assert_eq!(
        pause_said(Some(StopAt::Now), false, true),
        "  paused: being ended now"
    );
    assert_eq!(
        pause_said(Some(StopAt::Commit), false, false),
        "  paused at its commit: its merge waits for ris up"
    );
    for at in [StopAt::Claim, StopAt::Now] {
        assert_eq!(pause_said(Some(at), true, false), "  paused");
    }
    for running in [true, false] {
        assert_eq!(
            pause_said(None, true, running),
            "  finishing: takes nothing new, then is paused"
        );
        assert_eq!(pause_said(None, false, running), "");
    }
}

/// What a seat's worktree has checked out, as its status line says it:
/// its branch; with no branch, the rebase unfinished there, or else a
/// detached head; and nothing for a seat with no worktree.
#[test]
fn a_seat_s_checkout_is_its_branch_its_unfinished_rebase_or_a_detached_head() {
    let seat = |worktree: Option<&str>, branch: Option<&str>, rebase: Option<Rebase>| Seat {
        seat: "rook".into(),
        role: Role::Builder,
        worktree: worktree.map(|w| Place {
            path: PathBuf::from(w),
            shown: w.to_owned(),
        }),
        branch: branch.map(str::to_owned),
        rebase,
        claim: None,
        claim_state: None,
        ahead: None,
        behind: None,
        uncommitted: None,
        paused: false,
        stop_at: None,
        finishing: false,
        running: false,
        activity: None,
        faults: Vec::new(),
        waits: Vec::new(),
        stopped: None,
        last_run: None,
        usage: None,
        usage_unread: None,
        hold_back: BTreeMap::new(),
        hold_back_unmatched: Vec::new(),
        next: None,
        runner: "claude".into(),
        model: None,
        runs_name_model: true,
        reasoning: "medium".into(),
        person_setup: true,
        held_by: Vec::new(),
        work: Vec::new(),
        checkpoints: Vec::new(),
        checkpoints_refused: Vec::new(),
    };
    let rebase = || {
        Some(Rebase {
            branch: "rook".into(),
            onto: "phase/P-1".into(),
        })
    };
    let wt = Some("/r/repo-rook");
    assert_eq!(checkout_said(&seat(wt, Some("rook"), rebase())), "  [rook]");
    assert_eq!(
        checkout_said(&seat(wt, None, rebase())),
        "  [rebase of rook onto phase/P-1 unfinished]"
    );
    assert_eq!(checkout_said(&seat(wt, None, None)), "  [detached head]");
    assert_eq!(checkout_said(&seat(None, None, None)), "");
}

/// A seat not running is given the command that starts it; a running
/// seat, and an attended one, which `ris up` does not start, none.
#[test]
fn only_a_stopped_seat_ris_up_starts_is_given_the_command_that_starts_it() {
    assert_eq!(next_of("rook", false, true).as_deref(), Some("ris up rook"));
    assert_eq!(next_of("rook", true, true), None);
    assert_eq!(next_of("rook", false, false), None);
}

/// The supervisor's line: running; not running while a seat is due,
/// which nothing then starts, with the command that brings it back; or
/// not running with nothing due.
#[test]
fn the_supervisor_s_line_says_whether_a_seat_due_is_left_unstarted() {
    let line = |alive, due| {
        supervisor_line(&Supervisor {
            alive,
            due,
            queued: Vec::new(),
            last_end: None,
            latest_run: None,
        })
    };
    assert_eq!(line(true, true), "supervisor: running; it starts the seats");
    assert_eq!(
        line(true, false),
        "supervisor: running; it starts the seats"
    );
    assert_eq!(
        line(false, true),
        "supervisor: not running, so no seat will be started or started again\n  \
         next: `ris up` brings it back"
    );
    assert_eq!(
        line(false, false),
        "supervisor: not running; `ris up` starts it"
    );
}

/// With no supervisor, each seat that has something in its queue is
/// given with what waits, due or not; with one, the line is as ever.
#[test]
fn the_supervisor_s_line_names_what_waits_in_a_seat_s_queue() {
    let queued = vec![
        Queued {
            seat: "wren".to_owned(),
            queue: vec!["code".to_owned(), "security".to_owned()],
        },
        Queued {
            seat: "rook".to_owned(),
            queue: vec!["I-3".to_owned()],
        },
    ];
    let line = |alive, due| {
        supervisor_line(&Supervisor {
            alive,
            due,
            queued: queued.clone(),
            last_end: None,
            latest_run: None,
        })
    };
    let unstarted = "supervisor: not running, so no seat will be started or started again\n  \
                     wren has in its queue: code, security\n  \
                     rook has in its queue: I-3\n  \
                     next: `ris up` brings it back, and it starts them";
    assert_eq!(line(false, true), unstarted);
    assert_eq!(line(false, false), unstarted);
    assert_eq!(line(true, true), "supervisor: running; it starts the seats");
}

/// The supervisor's state is one of three. Alive, it is up, whatever
/// else is so. Down, it is at fault where a seat is due or has something
/// in its queue, where the latest to hold the lock ended with no record,
/// and where its end is recorded as an error; and otherwise down with
/// nothing for it to do: after ending with nothing left, after a
/// recorded hand-over, and where none was ever started.
#[test]
fn the_supervisor_s_state_is_up_down_or_fault() {
    use ris_core::primitives::ErrorKind;
    let down = |due, queued: &[&str], run: Option<Option<SupervisorEnd>>| Supervisor {
        alive: false,
        due,
        queued: queued
            .iter()
            .map(|seat| Queued {
                seat: (*seat).to_owned(),
                queue: vec!["I-3".to_owned()],
            })
            .collect(),
        last_end: run.flatten(),
        latest_run: run.map(|end| SupervisorRun {
            started: 4,
            end,
            said: Vec::new(),
        }),
    };
    let nothing_left = Some(Some(SupervisorEnd::NothingLeft));
    let state = |s: Supervisor| supervisor_state(&s);

    assert_eq!(
        state(Supervisor {
            alive: true,
            ..down(true, &["rook"], None)
        }),
        SupervisorState::Up
    );

    assert_eq!(state(down(false, &[], nothing_left)), SupervisorState::Down);
    assert_eq!(
        state(down(false, &[], Some(Some(SupervisorEnd::HandedOver)))),
        SupervisorState::Down
    );
    assert_eq!(
        state(down(false, &[], Some(Some(SupervisorEnd::AnotherAlive)))),
        SupervisorState::Down
    );
    assert_eq!(state(down(false, &[], None)), SupervisorState::Down);

    // Work waits for it, however it ended.
    assert_eq!(state(down(true, &[], nothing_left)), SupervisorState::Fault);
    assert_eq!(
        state(down(false, &["rook"], nothing_left)),
        SupervisorState::Fault
    );
    assert_eq!(
        state(down(true, &[], Some(Some(SupervisorEnd::HandedOver)))),
        SupervisorState::Fault
    );
    // It ended in a failure, with nothing waiting.
    assert_eq!(state(down(false, &[], Some(None))), SupervisorState::Fault);
    assert_eq!(
        state(down(
            false,
            &[],
            Some(Some(SupervisorEnd::Error(ErrorKind::Store)))
        )),
        SupervisorState::Fault
    );
    // An end recorded with no start in the log counts as the latest.
    assert_eq!(
        state(Supervisor {
            latest_run: None,
            ..down(
                false,
                &[],
                Some(Some(SupervisorEnd::Error(ErrorKind::Store)))
            )
        }),
        SupervisorState::Fault
    );
}

/// What a page marks of the supervisor is its state and the line `ris
/// status` prints of it, next step and all.
#[test]
fn the_supervisor_s_mark_carries_its_state_and_its_line() {
    let s = Supervisor {
        alive: false,
        due: true,
        queued: Vec::new(),
        last_end: None,
        latest_run: None,
    };
    let mark = supervisor_mark(&s);
    assert_eq!(mark.state, SupervisorState::Fault);
    assert_eq!(mark.line, supervisor_line(&s));
    assert!(mark.line.ends_with("next: `ris up` brings it back"));
    assert_eq!(
        serde_json::to_value(&mark).unwrap()["state"],
        serde_json::json!("fault")
    );
}

/// A seat's latest run is dated from its `run_started` and its
/// `run_stopped`, and carries the whole of the last thing the seat said,
/// over every line of it, where the run has stopped; while it runs there
/// is no end and no closing message, and a seat that has not run has no
/// run.
#[test]
fn a_seat_s_latest_run_has_its_times_and_its_whole_closing_message() {
    use crate::written::{after, loaded, open, seat, text};
    use ris_core::command::Command;
    use ris_core::ids::Actor;
    let start = Command::RunStart {
        seat: seat("rook"),
        actor: Actor::Person,
        runner: text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    };
    let stop = Command::RunStop {
        seat: seat("rook"),
        actor: Actor::Person,
        status: Some(0),
        usage: None,
        resets_at: None,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit: None,
    };
    let cfg = crate::config::AgentConfig {
        role: Role::Builder,
        runner: None,
        model: None,
        reasoning: None,
        person_setup: None,
        allow_read: Vec::new(),
        allow_write: Vec::new(),
        start: true,
        hold_back: std::collections::BTreeMap::new(),
    };
    let dir = crate::scratch::dir("run-of");
    let never = loaded([open("runs")]);
    assert!(run_of(&never, &dir, "rook", &cfg, false).is_none());
    let running = after(never, [start]);
    let n = crate::supervise::latest_start(&running.log, &seat("rook")).expect("a start");
    let closing = "I-7 waits on I-5, which has not merged.\nIts changes are put aside.";
    let output = [
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": closing}]}}),
        serde_json::json!({"type": "result", "subtype": "x", "is_error": false, "result": "r"}),
    ]
    .map(|v| v.to_string())
    .join("\n");
    std::fs::write(dir.join(format!("rook-{n}.jsonl")), format!("{output}\n")).unwrap();
    let began = running.event(n).map(|e| e.at).expect("the start's event");
    let now = run_of(&running, &dir, "rook", &cfg, true).expect("a run");
    assert_eq!(
        (now.started_at, now.ended_at, now.closing),
        (began, None, None)
    );
    let stopped = after(running, [stop]);
    let ended = stopped_at(&stopped, &seat("rook"));
    assert!(ended.is_some());
    let last = run_of(&stopped, &dir, "rook", &cfg, false).expect("a run");
    assert_eq!(
        (last.started_at, last.ended_at, last.closing.as_deref()),
        (began, ended, Some(closing))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
