use std::collections::BTreeMap;

use ris::config::{AgentConfig, Role, RunnerConfig};
use ris::project::CliError;

use ris::work::Kind;
use ris_core::ids::ItemId;
use ris_core::primitives::StopAt;

use super::{
    Doing, Outcome, Start, ToolMissing, cannot_read, down_said, finish_said, held_lines, said,
    seats_named, stop_at, tools_missing, tools_missing_said, works_in_a_worktree,
};

/// What a seat is doing: its agent `running` or not, with `hand` in
/// hand and `work` running apart from its commands.
fn doing(running: bool, hand: Option<(u32, bool)>, work: &[(Kind, u32)]) -> Doing {
    Doing {
        running,
        hand: hand.map(|(i, done)| (ItemId(i), done)),
        work: work.iter().map(|(k, i)| (*k, ItemId(*i))).collect(),
    }
}

#[test]
fn ris_down_s_flags_say_how_far_the_seats_go() {
    assert_eq!(stop_at(false, false), StopAt::Claim);
    assert_eq!(stop_at(true, false), StopAt::Commit);
    assert_eq!(stop_at(false, true), StopAt::Now);
}

/// Each line says what the seat is doing now and how far it goes.
#[test]
fn ris_down_says_for_each_seat_what_it_is_doing_and_how_far_it_goes() {
    let cases = [
        (
            StopAt::Claim,
            doing(true, Some((3, false)), &[]),
            "heron: paused; it finishes and hands over I-3, which ris checks and merges, then it \
             stops at its next claim",
        ),
        (
            StopAt::Claim,
            doing(false, Some((3, true)), &[]),
            "heron: paused; it hands over I-3, which is done, for ris to merge, then stops at its \
             next claim",
        ),
        (
            StopAt::Claim,
            doing(true, Some((3, true)), &[(Kind::Merge, 3)]),
            "heron: paused; its merge of I-3 is running and lands, then it stops at its next claim",
        ),
        (
            StopAt::Claim,
            doing(false, Some((3, false)), &[(Kind::Done, 3)]),
            "heron: paused; ris runs the checks of I-3 and merges it once they pass, and it \
             stops at its next claim",
        ),
        // The worker of a hand-over makes the merge too: once the item is
        // done, its merge has started and lands.
        (
            StopAt::Claim,
            doing(false, Some((3, true)), &[(Kind::Done, 3)]),
            "heron: paused; its merge of I-3 is running and lands, then it stops at its next claim",
        ),
        (
            StopAt::Commit,
            doing(false, Some((3, true)), &[(Kind::Done, 3)]),
            "heron: paused at its commit; its merge of I-3 is running and lands, then it stops \
             at its next claim",
        ),
        (
            StopAt::Commit,
            doing(true, Some((3, false)), &[]),
            "heron: paused at its commit; it finishes and hands over I-3, which ris checks, and \
             once they pass its merge waits for `ris up heron`",
        ),
        (
            StopAt::Claim,
            doing(true, None, &[]),
            "heron: paused; its agent stops at its next claim",
        ),
        (
            StopAt::Claim,
            doing(false, None, &[]),
            "heron: paused; its agent is not running",
        ),
        (
            StopAt::Commit,
            doing(false, Some((3, false)), &[(Kind::Done, 3)]),
            "heron: paused at its commit; ris runs the checks of I-3, and once they pass its \
             merge waits for `ris up heron`",
        ),
        (
            StopAt::Commit,
            doing(true, Some((3, true)), &[]),
            "heron: paused at its commit; I-3 is done, and its merge waits for `ris up heron`",
        ),
        (
            StopAt::Now,
            doing(true, Some((3, false)), &[(Kind::Done, 3)]),
            "heron: paused now; ris ends its agent and `ris done I-3`; I-3 stays claimed, and \
             what is not committed stays in its worktree",
        ),
        (
            StopAt::Now,
            doing(false, Some((3, false)), &[(Kind::Done, 3)]),
            "heron: paused now; ris ends `ris done I-3`; I-3 stays claimed, and what is not \
             committed stays in its worktree",
        ),
        (
            StopAt::Now,
            doing(false, Some((3, true)), &[(Kind::Merge, 3)]),
            "heron: paused now; ris ends `ris merge I-3`; I-3 stays done and not merged, and \
             what is not committed stays in its worktree",
        ),
        (
            StopAt::Now,
            doing(false, None, &[]),
            "heron: paused now; nothing of it is running",
        ),
    ];
    for (at, doing, said) in cases {
        assert_eq!(down_said("heron", at, &doing), said, "{at:?} {doing:?}");
    }
}

#[test]
fn ris_up_finish_starts_only_a_seat_with_something_in_hand_and_its_agent_stopped() {
    assert_eq!(
        finish_said("heron", &[ItemId(3)], false),
        Ok(
            "heron: brought up to finish I-3; it takes nothing new, and is paused once its run \
             stops"
                .to_owned()
        )
    );
    assert_eq!(
        finish_said("heron", &[], false),
        Err("heron: not started: it holds nothing to finish".to_owned())
    );
    let running = finish_said("heron", &[ItemId(3)], true).unwrap_err();
    assert!(
        running.starts_with("heron: not started: its agent is running"),
        "{running}"
    );
}

/// The seats on a tool that reads by shell command with no command to
/// read with are named, each with what to run; one with its own read
/// command, one given one project-wide, and one on a tool with reading
/// tools of its own, are not.
#[test]
fn a_seat_with_nothing_to_read_with_is_named_and_the_others_are_not() {
    let mut agents = agents(&[
        ("finch", Role::Builder),
        ("kite", Role::Builder),
        ("rook", Role::Builder),
        ("wren", Role::Auditor),
    ]);
    for seat in ["finch", "kite", "wren"] {
        agents.get_mut(seat).unwrap().runner = Some("codex".to_owned());
    }
    agents.get_mut("kite").unwrap().allow_read = vec!["Bash(cat *)".to_owned()];
    let seats: Vec<String> = agents.keys().cloned().collect();
    let none = RunnerConfig::default();
    let unread = cannot_read(&agents, &none, &seats);
    let named: Vec<&str> = unread.iter().map(|(s, _)| s.as_str()).collect();
    assert_eq!(named, ["finch", "wren"]);
    assert!(
        unread[0]
            .1
            .starts_with("finch: not started: seat finch is on codex, which reads files"),
        "{}",
        unread[0].1
    );
    assert!(
        unread[0]
            .1
            .contains("`ris seat set finch --add-read 'Bash(cat *)'")
    );
    // A project-wide read command reaches every seat.
    let mut every = RunnerConfig::default();
    every
        .allow
        .insert("read".to_owned(), vec!["Bash(ls *)".to_owned()]);
    assert!(cannot_read(&agents, &every, &seats).is_empty());
}

fn agents(seats: &[(&str, Role)]) -> BTreeMap<String, AgentConfig> {
    seats
        .iter()
        .map(|(name, role)| {
            (
                (*name).to_owned(),
                AgentConfig {
                    role: *role,
                    runner: None,
                    model: None,
                    reasoning: None,
                    person_setup: None,
                    allow_read: Vec::new(),
                    allow_write: Vec::new(),
                    start: true,
                },
            )
        })
        .collect()
}

#[test]
fn the_seats_are_those_named_or_every_seat_and_an_unknown_name_is_refused() {
    let agents = agents(&[("rook", Role::Builder), ("heron", Role::Lead)]);
    // None named: every seat, in the configuration's order.
    assert_eq!(seats_named(&agents, &[]).unwrap(), ["heron", "rook"]);
    // Named: those, in the order given.
    let named = ["rook".to_owned(), "heron".to_owned()];
    assert_eq!(seats_named(&agents, &named).unwrap(), ["rook", "heron"]);
    // One the configuration does not hold refuses the whole command.
    let unknown = ["rook".to_owned(), "wren".to_owned()];
    match seats_named(&agents, &unknown) {
        Err(CliError::UnknownAgent(name)) => assert_eq!(name, "wren"),
        other => panic!("expected the unknown seat to be refused, got {other:?}"),
    }
}

#[test]
fn a_builder_always_works_in_a_worktree_and_the_lead_only_with_phase_branches() {
    assert!(works_in_a_worktree(Role::Builder, true));
    assert!(works_in_a_worktree(Role::Builder, false));
    assert!(works_in_a_worktree(Role::Lead, true));
    assert!(!works_in_a_worktree(Role::Lead, false));
    for reads in [Role::Auditor, Role::Advisor] {
        assert!(!works_in_a_worktree(reads, true));
        assert!(!works_in_a_worktree(reads, false));
    }
}

#[test]
fn up_says_what_changed_or_that_nothing_did_and_names_the_seats_left_alone() {
    let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        said(&[], &[], &[], 0, true),
        "nothing to do: the harness matches .osiris/config.toml"
    );
    assert_eq!(
        said(
            &lines(&["rook: resumed", "rook: paused"]),
            &[],
            &[],
            0,
            true
        ),
        "rook: resumed\nrook: paused"
    );
    // Seats left alone are said after either, the retired first.
    assert_eq!(
        said(&[], &lines(&["kite", "swift"]), &lines(&["wren"]), 0, true),
        "nothing to do: the harness matches .osiris/config.toml\n\
         in the log but not in the file, left alone: kite, swift\n\
         attended (start = false), left alone: wren"
    );
    assert_eq!(
        said(&lines(&["rook: resumed"]), &[], &lines(&["wren"]), 0, true),
        "rook: resumed\nattended (start = false), left alone: wren"
    );
}

/// Once a seat's agent is running, `ris up` names how to watch the
/// work: the progress window where this ris has one, the summary where
/// not. A start that failed, or that stopped at once, is nothing to
/// watch. What decides is how many are running, not what a line says.
#[test]
fn up_names_how_to_watch_the_work_once_a_seat_has_started() {
    // The line `ris up` writes for a seat that started.
    let started = vec![
        "rook: resumed".to_owned(),
        crate::cmd::seat::started_line("rook"),
    ];
    assert_eq!(
        said(&started, &[], &["wren".to_owned()], 1, true),
        "rook: resumed\n\
         rook: started; `ris logs rook` follows it\n  \
         next: `ris ui` opens a window that follows the work until you close it\n\
         attended (start = false), left alone: wren"
    );
    assert!(
        said(&started, &[], &[], 1, false)
            .ends_with("follows it\n  next: `ris summary` shows where the work stands")
    );
    for line in [
        "rook: failed to start: no agent tool",
        "rook: started and already stopped: nothing to claim",
        // A failure that quotes a tool's words holding a start's.
        "rook: failed to start: the tool said heron: started; then quit",
    ] {
        assert!(!said(&[line.to_owned()], &[], &[], 0, true).contains("next:"));
    }
}

/// A start of `seat` as `ris up` saw it.
fn start(seat: &str, outcome: Outcome, line: &str) -> Start {
    Start {
        seat: seat.to_owned(),
        outcome,
        line: line.to_owned(),
    }
}

/// The seats as `agents` gives them, with `seat` moved to `runner`.
fn on(
    mut agents: BTreeMap<String, AgentConfig>,
    seat: &str,
    runner: &str,
) -> BTreeMap<String, AgentConfig> {
    agents.get_mut(seat).unwrap().runner = Some(runner.to_owned());
    agents
}

/// A seat on the second tool is refused before anything starts when
/// that tool's program is not found, with what to do next. A seat on
/// the first tool is not looked for here, an attended seat is started
/// by nobody, and a seat not among those named is not this command's.
#[test]
fn a_seat_whose_tool_is_looked_for_and_not_found_is_refused() {
    let agents = on(
        agents(&[("rook", Role::Builder), ("heron", Role::Lead)]),
        "rook",
        "codex",
    );
    let runner = RunnerConfig::default();
    let all = ["heron".to_owned(), "rook".to_owned()];
    // A directory this test makes, holding nothing: no program is in it.
    let empty = std::env::temp_dir().join(format!("ris-up-no-tool-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let empty = std::fs::canonicalize(&empty).unwrap();
    let path = empty.to_str().unwrap();

    let absent = tools_missing(&agents, &runner, &all, Some(path));
    assert_eq!(
        absent,
        [ToolMissing {
            seat: "rook".into(),
            runner: "codex",
            program: "codex".into(),
        }]
    );
    assert_eq!(
        tools_missing_said(&absent),
        "seat rook has runner = \"codex\", whose program `codex` is not on PATH\n  \
         next: install it, or take the runner line off the seat in .osiris/config.toml, \
         then `ris up`"
    );
    // With no PATH at all it is not found either.
    assert_eq!(tools_missing(&agents, &runner, &all, None).len(), 1);
    // Not named, so not started by this command.
    assert!(tools_missing(&agents, &runner, &["heron".to_owned()], Some(path)).is_empty());
    // Attended: the person starts it, and finds out then.
    let mut attended = agents.clone();
    attended.get_mut("rook").unwrap().start = false;
    assert!(tools_missing(&attended, &runner, &all, Some(path)).is_empty());

    // Found once a file of that name is on the path.
    std::fs::write(empty.join("codex"), "").unwrap();
    assert!(tools_missing(&agents, &runner, &all, Some(path)).is_empty());
    std::fs::remove_dir_all(&empty).unwrap();
}

/// After the line that says a seat started, `ris up` says what holds a
/// seat whose tool does not hold it to the command list. A seat on the
/// first tool, and a seat that failed to start, get no such line.
#[test]
fn up_says_what_holds_a_started_seat_on_the_second_tool() {
    let agents = on(
        on(
            agents(&[
                ("rook", Role::Builder),
                ("heron", Role::Lead),
                ("wren", Role::Auditor),
            ]),
            "rook",
            "codex",
        ),
        "wren",
        "codex",
    );
    let line = crate::cmd::seat::started_line;
    let starts = [
        start("heron", Outcome::Running, &line("heron")),
        start("rook", Outcome::Running, &line("rook")),
        start(
            "wren",
            Outcome::Failed,
            "wren: failed to start: no agent tool",
        ),
    ];
    let lines = held_lines(&agents, &starts);
    assert_eq!(lines[0], starts[0].line);
    assert_eq!(lines[1], starts[1].line);
    let held = ris::adapter::named(Some("codex")).unwrap().held_by();
    assert!(!held.is_empty());
    for (line, held) in lines[2..].iter().zip(held) {
        assert_eq!(line, &format!("rook: on codex: {held}"));
    }
    assert_eq!(lines.len(), 2 + held.len() + 1, "{lines:?}");
    assert_eq!(lines.last().unwrap(), &starts[2].line);
}
