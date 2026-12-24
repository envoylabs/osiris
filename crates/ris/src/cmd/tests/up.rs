use std::collections::BTreeMap;

use ris::config::{AgentConfig, Role, RunnerConfig};
use ris::project::CliError;

use ris::work::Kind;
use ris_core::ids::ItemId;
use ris_core::primitives::StopAt;

use super::{
    Doing, Keeps, Outcome, Start, ToolMissing, awake_said, cannot_read, down_said, finish_said,
    held_back, held_lines, holding_back, rebase_held_back, said, seats_named, settled_commits,
    settled_of, stop_at, tools_missing, tools_missing_said, works_in_a_worktree,
};

/// A seat that holds back near its usage limit is named with why and
/// until when, and that its threshold is changed with `ris seat set`;
/// the others are not named, nor one that has an item in hand to finish,
/// which is started as any seat.
#[test]
fn a_seat_that_holds_back_is_named_with_why_and_until_when() {
    let held = ris::hold_back::Held {
        windows: vec![ris::hold_back::Holding {
            window: "five_hour".into(),
            used: 92,
            threshold: ris::hold_back::Percent::parse("90%").unwrap(),
            resets_at: 1_797_066_000_000,
        }],
        until: 1_797_066_000_000,
    };
    let seats = ["kite".to_owned(), "rook".to_owned()];
    let held_rook = |seat: &str| (seat == "rook").then(|| held.clone());
    assert_eq!(holding_back(&seats, &held_rook, &|seat| seat == "rook"), []);
    let lines = holding_back(&seats, &held_rook, &|_| false);
    assert_eq!(
        lines,
        [(
            "rook".to_owned(),
            "rook: not started yet: held back near its usage limit: five_hour 92% used, at its \
             threshold of 90%, resets 2026-12-12 09:00 UTC; the supervisor starts it at \
             2026-12-12 09:00 UTC; its threshold is changed with `ris seat set rook \
             --hold-back` or `--clear-hold-back`"
                .to_owned()
        )]
    );
}

/// A seat's branch is moved past a server's squash or rebase only where
/// every commit of its own is a merged item of a phase whose work is on
/// the main line: how many, and those phases, each once.
#[test]
fn a_seat_holding_only_settled_commits_is_moved_and_one_with_its_own_is_not() {
    use ris_core::ids::PhaseId;
    let settled: BTreeMap<String, PhaseId> = [
        ("a1".to_owned(), PhaseId(1)),
        ("a2".to_owned(), PhaseId(1)),
        ("b1".to_owned(), PhaseId(2)),
    ]
    .into();
    assert_eq!(settled_of(["a1"], &settled), Some((1, "P-1".to_owned())));
    assert_eq!(
        settled_of(["b1", "a2", "a1"], &settled),
        Some((3, "P-1, P-2".to_owned()))
    );
    // A commit of its own, merged nowhere: moving it would lose it.
    assert_eq!(settled_of(["mine", "a1"], &settled), None);
    // Nothing of its own: nothing to move past.
    assert_eq!(settled_of([], &settled), None);
}

/// The settled commits are those of the items merged in a phase that
/// closed on a merge made elsewhere, whichever way the server made it;
/// a phase whose closing merge was made here, or one still open, has
/// none.
#[test]
fn the_settled_commits_are_the_merged_items_of_phases_whose_work_is_on_the_main_line() {
    use crate::cmd::own;
    use ris_core::command::Command;
    use ris_core::ids::{CommitHash, PhaseId};
    let p = own::project("settled-commits");
    let phase = |goal: &str, item: u32, commit: &str| {
        own::open(&p, goal);
        own::add(&p, goal);
        own::merged(&p, item, commit);
    };
    // P-1 closes on the server's squash, P-2 on its own closing merge,
    // and P-3 is open.
    phase("first", 1, "c1");
    own::run(
        &p,
        &Command::PhaseCloseMerged {
            first: CommitHash("s1".to_owned()),
            last: CommitHash("s1".to_owned()),
        },
    );
    phase("second", 2, "c2");
    own::run(&p, &Command::PhaseClose);
    phase("third", 3, "c3");

    let settled = settled_commits(&p.load().unwrap());
    assert_eq!(settled, BTreeMap::from([("c1".to_owned(), PhaseId(1))]));
}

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
    let agents = ["finch", "kite", "wren"].into_iter().fold(
        agents(&[
            ("finch", Role::Builder),
            ("kite", Role::Builder),
            ("rook", Role::Builder),
            ("wren", Role::Auditor),
        ]),
        |agents, seat| on(agents, seat, "codex"),
    );
    let agents = with(agents, "kite", |kite| AgentConfig {
        allow_read: vec!["Bash(cat *)".to_owned()],
        ..kite
    });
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
    let every = RunnerConfig {
        allow: BTreeMap::from([("read".to_owned(), vec!["Bash(ls *)".to_owned()])]),
        ..RunnerConfig::default()
    };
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
                    hold_back: std::collections::BTreeMap::new(),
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

/// `ris up` says that the machine is kept awake, what that does not
/// prevent and the key that turns it off; where it is not kept awake,
/// why, and what to do; and nothing where the key is off.
#[test]
fn up_says_whether_the_machine_is_kept_awake_and_names_the_key() {
    use ris::awake::{Guard, Kept};
    assert_eq!(awake_said(&Kept::Off), None);
    let guard = Guard {
        program: "caffeinate".to_owned(),
        args: vec!["-i".to_owned(), "-w".to_owned()],
    };
    assert_eq!(
        awake_said(&Kept::By(guard)).unwrap(),
        "the machine is kept from sleeping for want of input while a seat's run, its \
         handed-over work or the checks after a merge go (`caffeinate`); a closed lid still \
         sleeps it, and `ris up` starts the seats again after one\n  \
         to leave the machine to sleep: `keep_awake = false` under [runner] in \
         .osiris/config.toml"
    );
    assert_eq!(
        awake_said(&Kept::NoGuard).unwrap(),
        "the machine is not kept awake: ris has no guard against idle sleep for this \
         system, so a machine left alone may sleep in the middle of the work\n  \
         next: set the system not to sleep while the seats run, or name a program that \
         takes the arguments of macOS's caffeinate as `keep_awake_with` under [runner] in \
         .osiris/config.toml; `keep_awake = false` leaves this line out"
    );
    assert_eq!(
        awake_said(&Kept::Missing("caffeinate".to_owned())).unwrap(),
        "the machine is not kept awake: `caffeinate`, which guards against idle sleep, is \
         not on PATH, so a machine left alone may sleep in the middle of the work\n  \
         next: install it, or name another program as `keep_awake_with` under [runner] in \
         .osiris/config.toml; `keep_awake = false` leaves this line out"
    );
    // A program named by a path is looked for there and not on PATH,
    // and the line says so.
    assert_eq!(
        awake_said(&Kept::Missing("tools/guard".to_owned())).unwrap(),
        "the machine is not kept awake: `tools/guard`, which guards against idle sleep, is \
         not found, so a machine left alone may sleep in the middle of the work\n  \
         next: install it, or name another program as `keep_awake_with` under [runner] in \
         .osiris/config.toml; `keep_awake = false` leaves this line out"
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

/// The seats as `agents` gives them, with `seat`, which is one of them,
/// as `change` makes it.
fn with(
    agents: BTreeMap<String, AgentConfig>,
    seat: &str,
    change: impl Fn(AgentConfig) -> AgentConfig,
) -> BTreeMap<String, AgentConfig> {
    assert!(agents.contains_key(seat), "{seat} is no seat of these");
    agents
        .into_iter()
        .map(|(name, agent)| match name == seat {
            true => (name, change(agent)),
            false => (name, agent),
        })
        .collect()
}

/// The seats as `agents` gives them, with `seat` moved to `runner`.
fn on(
    agents: BTreeMap<String, AgentConfig>,
    seat: &str,
    runner: &str,
) -> BTreeMap<String, AgentConfig> {
    with(agents, seat, |agent| AgentConfig {
        runner: Some(runner.to_owned()),
        ..agent
    })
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
    let empty = crate::cmd::own::dir("up-no-tool");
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
    let attended = with(agents.clone(), "rook", |rook| AgentConfig {
        start: false,
        ..rook
    });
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

/// A seat behind the phase branch is fast-forwarded only with no commit
/// of its own, nothing in hand and nothing uncommitted, whether or not
/// its agent runs; moved past settled commits of its own only with
/// nothing in hand, nothing uncommitted and its agent stopped. The first
/// that holds is said.
#[test]
fn a_seat_behind_is_left_alone_for_the_first_thing_a_move_could_lose() {
    let keeps = |ahead, claim, uncommitted, running, past_settled| Keeps {
        ahead,
        claim,
        uncommitted,
        running,
        past_settled,
    };
    let why = |k: Keeps| held_back("rook", &k);
    // A fast-forward.
    assert_eq!(why(keeps(0, None, 0, true, false)), None);
    assert_eq!(
        why(keeps(1, Some("I-1"), 1, false, false)).as_deref(),
        Some("its branch holds commits of its own")
    );
    assert_eq!(
        why(keeps(0, Some("I-1"), 1, false, false)).as_deref(),
        Some("it holds I-1")
    );
    assert_eq!(
        why(keeps(0, None, 1, false, false)).as_deref(),
        Some("its worktree has uncommitted changes")
    );
    // Past settled commits: those are its own commits, and the move is
    // not made under a running agent.
    assert_eq!(why(keeps(2, None, 0, false, true)), None);
    assert_eq!(
        why(keeps(2, Some("I-1"), 1, true, true)).as_deref(),
        Some("it holds I-1")
    );
    assert_eq!(
        why(keeps(2, None, 1, true, true)).as_deref(),
        Some("its worktree has uncommitted changes")
    );
    assert_eq!(
        why(keeps(2, None, 0, true, true)).as_deref(),
        Some("its agent is running\n  next: `ris up rook` once it has stopped")
    );
}

/// The rebase over a rules-file change is not begun over uncommitted
/// changes, nor under a running agent, and each says what to do next.
#[test]
fn a_rebase_over_a_rules_file_waits_for_a_clean_worktree_and_a_stopped_agent() {
    assert_eq!(rebase_held_back("rook", 0, false), None);
    assert_eq!(
        rebase_held_back("rook", 2, true).as_deref(),
        Some(
            "its worktree has uncommitted changes\n  next: commit or clear them, then `ris up rook`"
        )
    );
    assert_eq!(
        rebase_held_back("rook", 0, true).as_deref(),
        Some("its agent is running\n  next: `ris up rook` once it has stopped")
    );
}

/// A seat cannot bring the harness up or down: both are refused before
/// anything is looked at or changed.
#[test]
fn a_seat_brings_nothing_up_or_down() {
    use ris_core::ids::{Actor, AgentName};
    let p = crate::cmd::own::project("up-by-a-seat");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let refused = |r: Result<ris::render::Output, CliError>| {
        matches!(
            r,
            Err(CliError::Refused(
                ris_core::Refusal::SeatControlIsForThePerson
            ))
        )
    };
    assert!(refused(super::up(&p, &heron, &[], false)));
    assert!(refused(super::down(&p, &heron, &[], StopAt::Claim)));
}
