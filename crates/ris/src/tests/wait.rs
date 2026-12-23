//! What a waiting seat decides, against a real store: a project of the
//! test's own, changed through the core's commands as the shell's would
//! change it. No test waits: each look is one call.

use ris_core::command::{Choice, Command, Tag};
use ris_core::ids::{Actor, AgentName, CommitHash, EvidenceId, Hash, ItemId};
use ris_core::primitives::{DecisionClass, ReviewKind};

use super::*;
use crate::project::{Appended, Project};

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open. Not a git repository: nothing here asks git.
fn project(name: &str) -> Project {
    let dir = crate::scratch::dir(&format!("wait-{name}"));
    let p = with_spot_scope(&Project::init(&dir, false).unwrap(), "off");
    let goal = p.text("goal", "the phase").unwrap();
    p.run(
        &Appended::none(),
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    )
    .unwrap();
    p
}

/// `p` opened again with `scope` written into its configuration as the
/// spot check's scope, in place of one written so before.
fn with_spot_scope(p: &Project, scope: &str) -> Project {
    let path = p.root.join(crate::project::DIR).join("config.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let before = text.split("\n[spot_check]").next().unwrap_or(&text);
    std::fs::write(
        &path,
        format!("{before}\n[spot_check]\nscope = \"{scope}\"\n"),
    )
    .unwrap();
    Project::open(&p.root).unwrap()
}

fn add_item(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    p.run(
        &Appended::none(),
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    )
    .unwrap();
}

fn seat(name: &str) -> AgentName {
    AgentName(name.to_owned())
}

/// `by` hands `item` over at a commit the test names, as `ris done`
/// records it; nothing here reads the commit.
fn hand_over(p: &Project, item: ItemId, by: &str) {
    p.run(
        &Appended::none(),
        &Command::HandOver {
            item,
            by: seat(by),
            commit: CommitHash("abc".into()),
        },
    )
    .unwrap();
}

#[test]
fn a_due_spot_check_wakes_the_auditor_once_for_the_phase() {
    let p = project("spot");
    let auditor = seat("wren");
    let off = since_now(&p, &auditor, Role::Auditor);
    assert!(off.queue.is_empty());
    let p = with_spot_scope(&p, "codebase");
    let l = p.load().unwrap();
    assert_eq!(next(&l, &auditor, Role::Auditor, &off), Next::Start);
    let due = since_now(&p, &auditor, Role::Auditor);
    assert_eq!(due.queue, [due.phase.to_string()]);
    assert_eq!(next(&l, &auditor, Role::Auditor, &due), Next::Wait);
}

#[test]
fn a_seat_waits_after_a_run_that_finished_holding_nothing_while_a_phase_is_open() {
    for reason in ["nothing_left", "work_ready", "holding"] {
        assert!(waits_after(reason, true), "{reason}");
        assert!(!waits_after(reason, false), "{reason} with no phase open");
    }
    for reason in ["usage_limit", "setup_fault", "paused", "ended", "waiting"] {
        assert!(!waits_after(reason, true), "{reason}");
    }
}

/// The work a stopped seat is said to have ready for it
/// (`crate::status::claimable`): an item of the open phase is a lead's
/// and a builder's to claim and never an auditor's, and once it is
/// retired it is nobody's.
#[test]
fn an_open_item_is_claimable_by_a_writing_seat_until_it_is_retired() {
    let p = project("claimable");
    add_item(&p, "the work");
    let l = p.load().unwrap();
    for role in [Role::Lead, Role::Builder] {
        assert_eq!(crate::status::claimable(&l, role), ["I-1"], "{role:?}");
    }
    assert!(crate::status::claimable(&l, Role::Auditor).is_empty());
    let reason = p.text("reason", "not to be built").unwrap();
    p.run(
        &Appended::none(),
        &Command::Retire {
            items: vec![ItemId(1)],
            reason,
            actor: Actor::Person,
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    for role in [Role::Lead, Role::Builder, Role::Auditor] {
        assert!(crate::status::claimable(&l, role).is_empty(), "{role:?}");
    }
}

/// Where `seat`'s wait in `role` starts with the project as it is now.
fn since_now(p: &Project, seat: &AgentName, role: Role) -> Since {
    since(&p.load().unwrap(), seat, role).unwrap()
}

/// A run of `who` started and stopped: two events that change nothing in
/// any seat's queue.
fn unrelated_run(p: &Project, who: &str) {
    let runner = p.text("runner", "claude").unwrap();
    p.run(
        &Appended::none(),
        &Command::RunStart {
            seat: seat(who),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
        },
    )
    .unwrap();
    p.run(
        &Appended::none(),
        &Command::RunStop {
            seat: seat(who),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
        },
    )
    .unwrap();
}

#[test]
fn a_waiting_builder_starts_again_only_once_its_queue_holds_something_new() {
    let p = project("builder");
    let rook = seat("rook");
    let empty = since_now(&p, &rook, Role::Builder);
    assert_eq!(
        next(&p.load().unwrap(), &rook, Role::Builder, &empty),
        Next::Wait
    );

    add_item(&p, "the work");
    let l = p.load().unwrap();
    assert_eq!(queue(&l, &rook, Role::Builder), vec!["I-1".to_owned()]);
    assert_eq!(next(&l, &rook, Role::Builder, &empty), Next::Start);
    // An auditor has nothing in an item that is only ready.
    let wren = seat("wren");
    let wren_since = Since {
        phase: empty.phase,
        queue: Vec::new(),
    };
    assert_eq!(next(&l, &wren, Role::Auditor, &wren_since), Next::Wait);
}

#[test]
fn a_seat_that_stopped_with_work_it_could_not_take_is_not_started_by_unrelated_events() {
    let p = project("unrelated");
    let rook = seat("rook");
    add_item(&p, "the work it cannot take");
    let at_stop = since_now(&p, &rook, Role::Builder);
    assert_eq!(at_stop.queue, vec!["I-1".to_owned()]);

    // The log moves, the queue does not: it waits on.
    let before = p.load().unwrap().state.len;
    unrelated_run(&p, "finch");
    let l = p.load().unwrap();
    assert!(l.state.len > before, "the log moved");
    assert_eq!(next(&l, &rook, Role::Builder, &at_stop), Next::Wait);

    // Something new in the queue starts it.
    add_item(&p, "more work");
    let l = p.load().unwrap();
    assert_eq!(next(&l, &rook, Role::Builder, &at_stop), Next::Start);
}

#[test]
fn a_waiting_auditor_starts_again_for_a_done_item_it_did_not_write_and_has_not_reviewed() {
    let p = project("auditor");
    add_item(&p, "the work");
    let since = since_now(&p, &seat("wren"), Role::Auditor);
    let item = ItemId(1);
    p.run(
        &Appended::none(),
        &Command::Claim {
            item,
            agent: seat("rook"),
        },
    )
    .unwrap();
    // The core asks for evidence and does not read it.
    p.run(
        &Appended::none(),
        &Command::Done {
            item,
            by: seat("rook"),
            evidence: vec![EvidenceId(Hash([1; 32]))],
        },
    )
    .unwrap();
    // Done with no commit handed over, it has no change to read, and
    // does not start the auditor.
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("wren"), Role::Auditor).is_empty());
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, &since), Next::Wait);

    hand_over(&p, item, "rook");
    let l = p.load().unwrap();
    assert_eq!(
        queue(&l, &seat("wren"), Role::Auditor),
        vec!["I-1".to_owned()]
    );
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, &since), Next::Start);
    // Its author does not review it.
    assert!(queue(&l, &seat("rook"), Role::Auditor).is_empty());

    // Its merge refused, its seat is to change the commit: it leaves the
    // queue until the seat hands it over again.
    p.run(
        &Appended::none(),
        &Command::MergeRefused {
            item,
            reason: ris_core::primitives::MergeReason::Conflict,
        },
    )
    .unwrap();
    assert!(queue(&p.load().unwrap(), &seat("wren"), Role::Auditor).is_empty());
    hand_over(&p, item, "rook");
    assert_eq!(
        queue(&p.load().unwrap(), &seat("wren"), Role::Auditor),
        vec!["I-1".to_owned()]
    );

    p.run(
        &Appended::none(),
        &Command::Audit {
            item,
            by: seat("wren"),
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("wren"), Role::Auditor).is_empty());
    assert_eq!(next(&l, &seat("wren"), Role::Auditor, &since), Next::Wait);
}

/// `ris audit`, as `seat` reads it over the open phase, with no spot
/// check due.
fn audit(p: &Project, seat: &str) -> crate::render::Output {
    audit_spot(p, seat, false)
}

/// `ris audit`, as `seat` reads it over the open phase, with the open
/// phase's spot check due where `spot_due` is set.
fn audit_spot(p: &Project, seat: &str, spot_due: bool) -> crate::render::Output {
    let l = p.load().unwrap();
    let open = l.state.open_phase().map(|ph| ph.id);
    crate::render::audit_queue(
        &l,
        &Actor::Agent(self::seat(seat)),
        crate::render::Scope::Open(open),
        open.filter(|_| spot_due),
        crate::style::Styling::PLAIN,
    )
}

#[test]
fn ris_audit_names_a_done_item_with_no_commit_as_waiting_and_lists_it_once_handed_over() {
    let p = project("audit-commit");
    add_item(&p, "the work");
    let item = ItemId(1);
    p.run(
        &Appended::none(),
        &Command::Claim {
            item,
            agent: seat("rook"),
        },
    )
    .unwrap();
    p.run(
        &Appended::none(),
        &Command::Done {
            item,
            by: seat("rook"),
            evidence: vec![EvidenceId(Hash([1; 32]))],
        },
    )
    .unwrap();

    let waiting = audit(&p, "wren");
    assert!(
        waiting.text.starts_with("nothing to review\n"),
        "{}",
        waiting.text
    );
    assert!(
        waiting.text.contains(
            "I-1 waits for its commit: it is done, and no commit of it stands to read; \
             listed to review once rook hands it over with ris done"
        ),
        "{}",
        waiting.text
    );
    assert_eq!(waiting.json["queue"], serde_json::json!([]));
    assert_eq!(
        waiting.json["awaiting_commit"],
        serde_json::json!([{ "item": "I-1", "seat": "rook" }])
    );
    // With a spot check due, the spot check stands in for "nothing to
    // review", after the item that waits.
    let spot = audit_spot(&p, "wren", true);
    let lines: Vec<&str> = spot.text.lines().collect();
    assert_eq!(lines.len(), 2, "{}", spot.text);
    assert!(
        lines[0].starts_with("I-1 waits for its commit"),
        "{}",
        spot.text
    );
    assert!(lines[1].starts_with("spot check due for "), "{}", spot.text);
    // Its author is not asked to review it, nor told it waits.
    assert_eq!(
        audit(&p, "rook").json["awaiting_commit"],
        serde_json::json!([])
    );

    hand_over(&p, item, "rook");
    let listed = audit(&p, "wren");
    assert!(listed.text.starts_with("I-1 "), "{}", listed.text);
    assert!(
        !listed.text.contains("waits for its commit"),
        "{}",
        listed.text
    );
    assert_eq!(listed.json["queue"][0]["id"], "I-1");
    assert_eq!(listed.json["awaiting_commit"], serde_json::json!([]));
}

#[test]
fn a_done_item_not_merged_heads_its_seat_s_queue_and_only_new_work_starts_it() {
    let p = project("done-in-hand");
    let rook = seat("rook");
    add_item(&p, "the work");
    let item = ItemId(1);
    p.run(
        &Appended::none(),
        &Command::Claim {
            item,
            agent: rook.clone(),
        },
    )
    .unwrap();
    p.run(
        &Appended::none(),
        &Command::Done {
            item,
            by: rook.clone(),
            evidence: vec![EvidenceId(Hash([1; 32]))],
        },
    )
    .unwrap();
    // Nothing is ready: the done item alone is its work, and another
    // builder holds none of it.
    let l = p.load().unwrap();
    assert!(crate::status::claimable(&l, Role::Builder).is_empty());
    assert_eq!(queue(&l, &rook, Role::Builder), vec!["I-1".to_owned()]);
    assert!(queue(&l, &seat("heron"), Role::Builder).is_empty());

    // A run that stopped holding it is not started again for it alone,
    // which would start a seat that stops so in a loop.
    let at_stop = since_now(&p, &rook, Role::Builder);
    unrelated_run(&p, "finch");
    assert_eq!(
        next(&p.load().unwrap(), &rook, Role::Builder, &at_stop),
        Next::Wait
    );

    // New work starts it, with the item in hand first in its queue.
    add_item(&p, "more work");
    let l = p.load().unwrap();
    assert_eq!(
        queue(&l, &rook, Role::Builder),
        vec!["I-1".to_owned(), "I-2".to_owned()]
    );
    assert_eq!(next(&l, &rook, Role::Builder, &at_stop), Next::Start);
}

#[test]
fn a_waiting_auditor_starts_again_for_the_reviews_of_the_phase_once_every_item_has_merged() {
    let p = project("reviews");
    add_item(&p, "the work");
    let item = ItemId(1);
    let (rook, wren) = (seat("rook"), seat("wren"));
    p.run(
        &Appended::none(),
        &Command::Claim {
            item,
            agent: rook.clone(),
        },
    )
    .unwrap();
    p.run(
        &Appended::none(),
        &Command::Done {
            item,
            by: rook,
            evidence: vec![EvidenceId(Hash([1; 32]))],
        },
    )
    .unwrap();
    p.run(
        &Appended::none(),
        &Command::Audit {
            item,
            by: wren.clone(),
        },
    )
    .unwrap();
    // The item is reviewed and not merged: no review of the phase yet.
    let since = since_now(&p, &wren, Role::Auditor);
    assert!(since.queue.is_empty());

    p.run(
        &Appended::none(),
        &Command::Merge {
            item,
            commit: CommitHash("abc".into()),
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        queue(&l, &wren, Role::Auditor),
        vec!["code review", "simplify pass", "security review"]
    );
    assert_eq!(next(&l, &wren, Role::Auditor, &since), Next::Start);

    // A kind recorded leaves the queue, and with all three the seat waits.
    for kind in ReviewKind::ALL {
        p.run(
            &Appended::none(),
            &Command::RecordReview {
                by: wren.clone(),
                kind,
                tip: None,
                raised: Vec::new(),
            },
        )
        .unwrap();
    }
    let l = p.load().unwrap();
    assert!(queue(&l, &wren, Role::Auditor).is_empty());
    assert_eq!(next(&l, &wren, Role::Auditor, &since), Next::Wait);
}

#[test]
fn a_decision_sent_back_is_its_raisers_work_and_leaves_the_persons_queue() {
    let p = project("sent-back");
    let rook = seat("rook");
    let question = p.text("question", "which way").unwrap();
    let options = vec![
        p.text("option", "a").unwrap(),
        p.text("option", "b").unwrap(),
    ];
    let rationale = p.text("rationale", "").unwrap();
    p.run(
        &Appended::none(),
        &Command::DecisionRaise {
            by: Actor::Agent(rook.clone()),
            about: None,
            class: DecisionClass::Substantive,
            question,
            options,
            recommended: 0,
            rationale,
        },
    )
    .unwrap();
    let since = since_now(&p, &rook, Role::Builder);
    let l = p.load().unwrap();
    let id = l.state.decisions.keys().next().copied().unwrap();
    let person_inbox = |l: &crate::project::Loaded| {
        crate::render::inbox(
            l,
            &Actor::Person,
            false,
            Vec::new(),
            &Default::default(),
            crate::style::Styling::PLAIN,
        )
        .json
    };
    let decide_queue = |l: &crate::project::Loaded| crate::decide::queue_output(l).json;
    assert_eq!(person_inbox(&l)["decisions"][0]["id"], id.to_string());
    assert_eq!(decide_queue(&l)["queue"].as_array().unwrap().len(), 1);

    let why = p.text("why", "what do a and b change?").unwrap();
    p.run(
        &Appended::none(),
        &Command::SendBack {
            decision: id,
            by: Actor::Person,
            why,
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    // The raiser's work, first in its queue, and it is started for it.
    assert_eq!(queue(&l, &rook, Role::Builder), [id.to_string()]);
    assert_eq!(next(&l, &rook, Role::Builder, &since), Next::Start);
    assert!(queue(&l, &seat("heron"), Role::Lead).is_empty());
    // The raiser's inbox has it with the person's line.
    let inbox = crate::render::inbox(
        &l,
        &Actor::Agent(rook.clone()),
        false,
        Vec::new(),
        &Default::default(),
        crate::style::Styling::PLAIN,
    );
    assert!(
        inbox.text.contains(&format!(
            "{id} sent back by the person as unclear: what do a and b change?"
        )),
        "{}",
        inbox.text
    );
    assert!(inbox.text.contains(&format!("ris decision rewrite {id}")));
    let sent = &inbox.json["sent_back"][0];
    assert_eq!(sent["state"], "sent_back");
    assert_eq!(sent["sent_back"]["why"], "what do a and b change?");
    // Out of the person's queue.
    assert_eq!(person_inbox(&l)["decisions"], serde_json::json!([]));
    assert_eq!(decide_queue(&l)["queue"], serde_json::json!([]));

    let text = |p: &Project, field: &str, s: &str| p.text(field, s).unwrap();
    p.run(
        &Appended::none(),
        &Command::Rewrite {
            decision: id,
            by: Actor::Agent(rook.clone()),
            question: text(&p, "question", "Does ris keep its log in one file?"),
            options: vec![
                text(&p, "option.0", "Yes, as today"),
                text(&p, "option.1", "No, one file a phase"),
            ],
            recommended: 1,
            summary: text(
                &p,
                "summary",
                "where the log is kept, which today is one file",
            ),
            pros: vec![(0, text(&p, "pro", "nothing changes"))],
            cons: vec![(1, text(&p, "con", "a reader changes"))],
            why: text(&p, "why", "a phase's log is read alone"),
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert!(queue(&l, &rook, Role::Builder).is_empty());
    // Back in the person's queue under its number, as written again.
    let back = &person_inbox(&l)["decisions"][0];
    assert_eq!(back["id"], id.to_string());
    assert_eq!(back["question"], "Does ris keep its log in one file?");
    assert_eq!(
        back["options"],
        serde_json::json!(["Yes, as today", "No, one file a phase"])
    );
    assert_eq!(back["state"], "open");
    assert_eq!(decide_queue(&l)["queue"].as_array().unwrap().len(), 1);
}

#[test]
fn a_taken_decision_no_seat_follows_up_is_work_for_every_role_but_the_auditor() {
    let p = project("follow-up");
    let since = since_now(&p, &seat("kite"), Role::Advisor);
    let question = p.text("question", "which way").unwrap();
    let options = vec![
        p.text("option", "a").unwrap(),
        p.text("option", "b").unwrap(),
    ];
    let rationale = p.text("rationale", "because").unwrap();
    p.run(
        &Appended::none(),
        &Command::DecisionRaise {
            by: Actor::Agent(seat("kite")),
            about: None,
            class: DecisionClass::Substantive,
            question,
            options,
            recommended: 0,
            rationale: rationale.clone(),
        },
    )
    .unwrap();
    // Open, it is the person's and nobody's work yet.
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("kite"), Role::Advisor).is_empty());

    let id = l.state.decisions.keys().next().copied().unwrap();
    p.run(
        &Appended::none(),
        &Command::Decide {
            decision: id,
            by: Actor::Person,
            chosen: Choice::Option(0),
            rationale,
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    let d = vec![id.to_string()];
    assert_eq!(queue(&l, &seat("kite"), Role::Advisor), d);
    assert_eq!(queue(&l, &seat("heron"), Role::Lead), d);
    assert_eq!(queue(&l, &seat("rook"), Role::Builder), d);
    assert!(queue(&l, &seat("wren"), Role::Auditor).is_empty());
    assert_eq!(next(&l, &seat("kite"), Role::Advisor, &since), Next::Start);

    // Held by a seat, it is no longer waiting for one.
    p.run(
        &Appended::none(),
        &Command::FollowUpTake {
            decision: id,
            by: Actor::Agent(seat("heron")),
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert!(queue(&l, &seat("kite"), Role::Advisor).is_empty());
}

#[test]
fn a_wait_ends_when_the_seat_is_paused_runs_again_or_the_phase_closes() {
    let p = project("ends");
    add_item(&p, "the work");
    let rook = seat("rook");
    let since = Since {
        phase: since_now(&p, &rook, Role::Builder).phase,
        queue: Vec::new(),
    };

    let runner = p.text("runner", "claude").unwrap();
    p.run(
        &Appended::none(),
        &Command::RunStart {
            seat: rook.clone(),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, &since),
        Next::End("another run of it started")
    );
    p.run(
        &Appended::none(),
        &Command::RunStop {
            seat: rook.clone(),
            actor: Actor::Person,
            status: Some(0),
            usage: None,
        },
    )
    .unwrap();

    p.run(
        &Appended::none(),
        &Command::Pause {
            seats: vec![rook.clone()],
            at: ris_core::primitives::StopAt::Claim,
            actor: Actor::Person,
        },
    )
    .unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, &since),
        Next::End("paused by the person")
    );

    p.run(&Appended::none(), &Command::PhaseClose).unwrap();
    let l = p.load().unwrap();
    assert_eq!(
        next(&l, &rook, Role::Builder, &since),
        Next::End("no phase is open")
    );
}

#[test]
fn a_wait_ends_when_its_phase_closed_and_another_opened_between_two_looks() {
    let p = project("reopened");
    let rook = seat("rook");
    let since = since_now(&p, &rook, Role::Builder);
    p.run(&Appended::none(), &Command::PhaseClose).unwrap();
    let goal = p.text("goal", "the next phase").unwrap();
    p.run(
        &Appended::none(),
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    )
    .unwrap();
    // The new phase has work for it, and it is still not the phase the
    // seat waited in.
    add_item(&p, "work of the next phase");
    let l = p.load().unwrap();
    assert!(l.state.open_phase().is_some_and(|o| o.id != since.phase));
    assert_eq!(
        next(&l, &rook, Role::Builder, &since),
        Next::End("the phase it waited in closed")
    );
}
