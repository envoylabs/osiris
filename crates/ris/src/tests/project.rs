use super::*;
use crate::config::Role;
use crate::written::agent;
use crate::written::{add, claim, loaded, loaded_with, open, seat};
use ris_core::command::Tag;

/// A Loaded folded again, as at a point of its log or with a command's
/// own events after it, keeps the spot-check scope it was loaded with,
/// and so whether the open phase's spot check is due: under `off` it is
/// not, under `codebase` it is.
#[test]
fn a_log_folded_again_keeps_its_spot_check_scope() {
    use crate::config::SpotScope;
    for (scope, due) in [
        (SpotScope::Off, None),
        (SpotScope::Codebase, Some(ris_core::ids::PhaseId(1))),
    ] {
        let l = loaded_with(scope, [open("spot it")]);
        let seq = l.log.last().expect("written").seq;
        let at = l.as_at(seq).expect("folds");
        assert_eq!((at.spot_scope, at.spot_check_due), (scope, due));
        let own = crate::written::after(l, [add("more", Tag::Open)]);
        assert_eq!((own.spot_scope, own.spot_check_due), (scope, due));
    }
}

/// A line is added to an exclude file once, after a newline the file
/// lacked, and not at all where the file holds it already.
#[test]
fn each_line_is_added_once_and_only_where_missing() {
    assert_eq!(with_lines("", &["a", "b", "a"]), "a\nb\n");
    assert_eq!(with_lines("x", &["a"]), "x\na\n");
    assert_eq!(with_lines("x\n", &["a"]), "x\na\n");
    assert_eq!(with_lines("x\n  a \n", &["a"]), "x\n  a \n");
    assert_eq!(with_lines("x", &["x"]), "x");
}

/// Every event of a log is placed in the phase open at it: none before
/// the first opens and none between a close and the next open, and a
/// phase's opening and its close are both in it. The events a phase
/// holds and the phase an event is in are one reading of the log.
#[test]
fn each_event_is_placed_in_the_phase_open_at_it() {
    let l = loaded([
        add("before any phase", Tag::None),
        open("the first"),
        add("in the first", Tag::None),
        Command::PhaseClose,
        add("between", Tag::None),
        open("the second"),
        add("in the second", Tag::None),
    ]);
    // The events the commands are about, by what they record: the
    // other events a command writes beside them are not looked at.
    let what = |e: &Event| match &e.structure {
        Structure::ItemAdded { item, .. } => Some(item.to_string()),
        Structure::PhaseOpened { .. } => Some("opened".to_owned()),
        Structure::PhaseClosed { .. } => Some("closed".to_owned()),
        _ => None,
    };
    let phase_of = phase_of_each(&l.log);
    let placed: Vec<(String, Option<PhaseId>)> = l
        .log
        .iter()
        .filter_map(|e| Some((what(e)?, phase_of.get(&e.seq).copied())))
        .collect();
    let (p1, p2) = (Some(PhaseId(1)), Some(PhaseId(2)));
    let expected = [
        ("I-1", None),
        ("opened", p1),
        ("I-2", p1),
        ("closed", p1),
        ("I-3", None),
        ("opened", p2),
        ("I-4", p2),
    ]
    .map(|(what, phase)| (what.to_owned(), phase));
    assert_eq!(placed, expected);
    let held = |phase| -> Vec<String> { during(&l.log, PhaseId(phase)).filter_map(what).collect() };
    assert_eq!(held(1), ["opened", "I-2", "closed"]);
    assert_eq!(held(2), ["opened", "I-4"]);
    let spans: Vec<Vec<String>> = phase_spans(&l.log)
        .into_iter()
        .map(|(_, span)| l.log[span].iter().filter_map(what).collect())
        .collect();
    assert_eq!(spans, [held(1), held(2)]);
}

/// The seat that last claimed an item is read at a point of the log: no
/// seat before its first claim, the first seat until the item is
/// claimed again, the later seat after, and never the seat that claimed
/// another item.
#[test]
fn the_seat_that_last_claimed_an_item_is_read_at_a_point_of_the_log() {
    let l = loaded([
        open("a phase"),
        add("claimed twice", Tag::Open),
        add("claimed once", Tag::Open),
        add("never claimed", Tag::Open),
        claim(1, "wren"),
        claim(2, "kite"),
        Command::Release {
            item: ItemId(1),
            by: Actor::Agent(seat("wren")),
        },
        claim(1, "heron"),
    ]);
    let claims: Vec<usize> = l
        .log
        .iter()
        .positions(|e| matches!(e.structure, Structure::ItemClaimed { .. }))
        .collect();
    let [first, _, again] = claims[..] else {
        panic!("three claims were written, and the log holds {claims:?}");
    };
    let at = |end: usize, item| claimer(&l.log[..end], ItemId(item)).cloned();
    assert_eq!(at(first, 1), None);
    assert_eq!(at(again, 1), Some(seat("wren")));
    assert_eq!(at(l.log.len(), 1), Some(seat("heron")));
    assert_eq!(at(l.log.len(), 2), Some(seat("kite")));
    assert_eq!(at(l.log.len(), 3), None);
}

/// Each role's refusal gives its own next step: only an auditor is
/// pointed at the review queue, only an advisor at what it may do.
#[test]
fn a_role_refusal_names_that_role_s_next_step() {
    for &role in Role::ALL {
        let text = CliError::RoleForbids {
            seat: "kite".into(),
            role,
            what: "claim an item",
        }
        .to_string();
        assert!(
            text.contains(&format!("is an {role}")) || text.contains(&format!("is a {role}")),
            "{text}"
        );
        assert!(
            !text.contains("an lead") && !text.contains("an builder"),
            "{text}"
        );
        assert_eq!(text.contains("ris audit"), role == Role::Auditor, "{text}");
        assert_eq!(
            text.contains("ris item add"),
            role == Role::Advisor,
            "{text}"
        );
    }
}

/// The rules `ris init` writes keep the rule that a test does not
/// depend on the machine it runs on, in their Tests section, with the
/// one exception for a wait whose length is what the test checks.
#[test]
fn the_rules_say_a_test_does_not_depend_on_its_machine() {
    let tests = RULES
        .split("\n## ")
        .find(|section| section.starts_with("Tests\n"))
        .expect("the rules have a Tests section");
    let said = tests.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "A test never depends on the machine it runs on",
        "no path, clock speed, system tool or configuration that differs between systems",
        "A test that needs one sets it up itself",
        "waits for a condition and never for a fixed time",
        "The one fixed wait a test may keep is a wait whose length is itself what the test checks",
        "with a comment beside it saying so",
    ] {
        assert!(said.contains(part), "missing {part:?} in:\n{tests}");
    }
}

/// A project with the seats rook and wren.
fn two_seats() -> Config {
    Config::parse("[agents.rook]\nrole = \"builder\"\n[agents.wren]\nrole = \"auditor\"\n").unwrap()
}

/// A seat's command run in a shell that replayed the person's startup
/// carries RIS_AGENT=person, or whatever that startup set: the run's
/// mark keeps it the seat's, so a person-only command is refused as
/// the seat's.
#[test]
fn a_runs_mark_names_the_seat_whatever_ris_agent_says() {
    let root = Path::new("project");
    let config = two_seats();
    for said in [Some("person"), Some("wren"), Some("kite"), Some(""), None] {
        assert_eq!(
            actor_from(Some("rook"), Some(root), said, root, &config).unwrap(),
            agent("rook"),
            "RIS_AGENT {said:?}"
        );
    }
}

/// A mark giving no seat is refused, and is not passed over for
/// RIS_AGENT: the person's name is no seat's.
#[test]
fn a_mark_naming_no_seat_is_refused() {
    let root = Path::new("project");
    let config = two_seats();
    for mark in ["kite", "person"] {
        let refused = actor_from(Some(mark), Some(root), Some("person"), root, &config);
        match refused {
            Err(CliError::UnknownSeatMark(name)) => assert_eq!(name, mark),
            other => panic!("{mark}: {other:?}"),
        }
    }
    let said = CliError::UnknownSeatMark("kite".into()).to_string();
    assert!(said.starts_with("refused: RIS_SEAT=kite"), "{said}");
}

/// With no mark, or a blank one, RIS_AGENT is read as it always was.
#[test]
fn with_no_mark_ris_agent_says_who_is_acting() {
    let root = Path::new("project");
    let config = two_seats();
    for mark in [None, Some(""), Some("  ")] {
        let actor = |said| actor_from(mark, Some(root), said, root, &config);
        assert_eq!(actor(Some("person")).unwrap(), Actor::Person);
        assert_eq!(actor(Some(" rook ")).unwrap(), agent("rook"));
        assert!(matches!(
            actor(Some("kite")),
            Err(CliError::UnknownAgent(name)) if name == "kite"
        ));
        assert!(matches!(actor(None), Err(CliError::NoActor(_))));
        assert!(matches!(actor(Some(" ")), Err(CliError::NoActor(_))));
    }
}

/// Unset, the refusal gives RIS_AGENT, the person's way to act and the
/// configuration's seats, so whoever lost the variable can set it.
#[test]
fn an_unset_ris_agent_is_refused_naming_the_person_and_the_seats() {
    let root = Path::new("project");
    let refused = actor_from(None, Some(root), None, root, &two_seats()).unwrap_err();
    let CliError::NoActor(seats) = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(seats, &["rook", "wren"]);
    let said = refused.to_string();
    for words in ["RIS_AGENT is not set", "RIS_AGENT=person", "rook", "wren"] {
        assert!(said.contains(words), "{words}: {said}");
    }
}

/// A run is of one project: in another, which a seat's run reaches by
/// leaving RIS_ROOT out or giving that project in it (as every test
/// that starts ris in its own scratch project does), RIS_AGENT says
/// who is acting.
#[test]
fn a_mark_counts_only_in_the_project_its_run_was_started_in() {
    let root = Path::new("scratch");
    let config = two_seats();
    for run_root in [None, Some(Path::new("project"))] {
        assert_eq!(
            actor_from(Some("rook"), run_root, Some("person"), root, &config).unwrap(),
            Actor::Person,
            "run root {run_root:?}"
        );
    }
}

/// The rules send a seat to the skill on how a decision put to the
/// person is written, and the skill, not the rules, states it: its
/// question, its options, one thing to a decision, a merged change put
/// by itself and how its case opens. An auditor's rules hold its read
/// of the queued decisions against the same skill.
#[test]
fn the_rules_send_a_seat_to_the_skill_on_writing_a_decision() {
    let section = |name: &str| {
        RULES
            .split("\n## ")
            .find(|section| section.starts_with(name))
            .unwrap_or_else(|| panic!("the rules have a section {name:?}"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let decisions = section("Decisions\n");
    for part in [
        "write each so that they can take it from what `ris eli5` prints and nothing else",
        "How that is done is the skill osiris-decide",
        "read it (`ris skill osiris-decide`) before you raise a substantive decision, attach its case or write one again",
        "`ris` refuses a decision a seat writes for the person that fails a point of the checklist a program can check",
    ] {
        assert!(decisions.contains(part), "the rules do not say: {part}");
    }
    // The standard itself is stated once, in the skill, and not here.
    let skill = crate::skills::named(ris_core::standard::SKILL)
        .expect("the skill is shipped")
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "One sentence that says what the person is asked to choose",
        "in the words the person would use for it",
        "It cites no key, function, file, event, id, or part of an item",
        "One sentence that says what happens if it is chosen, from the person's side",
        "It says so where it is what happens today",
        "gives the command or the flag as the person would type it",
        "No general word stands in for the thing itself",
        "Where you find two questions, they are two decisions",
        "A change that is already merged and needed the person's say is put as that, by itself",
        "What happened and what is asked, in the plain words of the question, before any detail",
        "starting from what the person or a seat types",
        "Check each one where it is recorded",
    ] {
        assert!(skill.contains(part), "the skill does not say: {part}");
        assert!(!decisions.contains(part), "the rules say it too: {part}");
    }
    let auditor = section("An auditor's seat\n");
    for part in [
        "in the skill on writing one (`ris skill osiris-decide`)",
        "An auditor reads each queued decision another seat wrote for the person, once it has its case, as it reads its items",
        "against the points of the checklist that only a reader checks",
        "ris decision read D-4 --fails answered-alone --fails one-thing",
        "A failed reading goes to the seat that raised the decision as a finding about the decision's item",
    ] {
        assert!(
            auditor.contains(part),
            "an auditor's rules do not say: {part}"
        );
    }
    // The rules list each point an auditor may fail a decision on, as
    // the command takes it.
    for point in ris_core::standard::ReaderPoint::ALL {
        let named = format!("`{}`", point.name());
        assert!(
            auditor.contains(&named),
            "an auditor's rules do not list {named}"
        );
    }
}

/// The rules put the follow-up queue in the loop: read when a seat
/// starts and between items, looked at before it stops for want of
/// work, and worked by taking, adding and recording a follow-up.
#[test]
fn the_rules_put_the_follow_up_queue_in_the_loop() {
    let said = RULES.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "ris decision follow-ups # taken decisions waiting for their work; read between items",
        "Stop for want of work only when `ris decision follow-ups` lists nothing for you to take",
        "Read the queue when you start and between items",
        "ris decision follow D-4",
        "ris item add --carries D-4",
        "ris decision followed D-4 --item I-9",
        "ris decision followed D-4 --none",
        "add only what is missing",
        "unless the answer says the work is for later",
        "An auditor leaves the queue to the others",
    ] {
        assert!(said.contains(part), "the rules do not say: {part}");
    }
}

/// A record of one appended event, the `seq`th of a log.
fn appended_one(seq: u64) -> Appended {
    let hash = ris_core::ids::Hash::default();
    Appended::none().with(&[Event {
        seq,
        version: 1,
        prev: hash,
        at: 0,
        structure: ris_core::event::Structure::SetupFault {
            seat: ris_core::ids::AgentName("heron".into()),
            about: None,
        },
        text_hash: hash,
        salt: None,
        text: None,
        hash,
    }])
}

/// The numbers of the events in a record, oldest first.
fn seqs(appended: &Appended) -> Vec<u64> {
    appended.0.iter().map(|e| e.seq).collect()
}

#[test]
fn each_step_is_given_what_the_one_before_appended_and_what_they_made_is_in_order() {
    let step = |appended: &Appended, x: u64| {
        let after = appended.with(&appended_one(x).0);
        Ok::<_, String>((seqs(appended), after))
    };
    let (made, appended) = try_each_after(&appended_one(1), [2, 3], step).unwrap();
    assert_eq!(made, vec![vec![1], vec![1, 2]]);
    assert_eq!(seqs(&appended), vec![1, 2, 3]);
}

#[test]
fn with_nothing_to_step_over_the_record_is_as_it_was() {
    let step = |appended: &Appended, (): ()| Ok::<_, String>(((), appended.clone()));
    let (made, appended) = try_each_after(&appended_one(1), [], step).unwrap();
    assert!(made.is_empty());
    assert_eq!(seqs(&appended), vec![1]);
}

#[test]
fn the_first_step_that_fails_ends_the_steps() {
    let step = |appended: &Appended, x: u64| match x {
        2 => Err(format!("failed at {x}")),
        3 => panic!("a step ran after one failed"),
        _ => Ok((x, appended.clone())),
    };
    let ended = try_each_after(&Appended::none(), [1, 2, 3], step);
    assert_eq!(ended, Err("failed at 2".to_owned()));
}

#[test]
fn a_step_that_cannot_fail_is_given_what_the_one_before_appended() {
    let step = |appended: &Appended, x: u64| (seqs(appended), appended.with(&appended_one(x).0));
    let (made, appended) = each_after(&appended_one(1), [2, 3], step);
    assert_eq!(made, vec![vec![1], vec![1, 2]]);
    assert_eq!(seqs(&appended), vec![1, 2, 3]);
}
