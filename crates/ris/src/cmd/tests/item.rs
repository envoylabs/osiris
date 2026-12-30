//! What `ris claim`, `ris item depend`, `supersede`, `retire`,
//! `retire-request`, `bring-in` and `changed` give back, against a real store (`cmd::own`). Who may run
//! each, and on which items, is the core's and is tested there.

use ris_core::command::Command;
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};
use ris_core::primitives::RetireKind;

use super::{
    bring_in, changed_in, claim, depend, file_line, release, retire, retire_request, supersede,
};
use crate::cmd::own::{self, add, merged, open, run};
use ris::checks::item_of_commit;

#[test]
fn superseding_says_which_item_replaced_which() {
    let p = own::project("item-supersede");
    open(&p, "supersede");
    add(&p, "the old goal");
    add(&p, "the new goal");
    let out = supersede(&p, &Actor::Person, ItemId(1), ItemId(2)).unwrap();
    assert_eq!(out.text, "I-1 superseded by I-2");
}

/// `ris item depend` on an item a seat holds says what it now waits on
/// and that its holder releases it; released, it is out of what a seat
/// may claim until the dependency merges, and then it is back. A
/// dependency that would close a cycle is refused.
#[test]
fn a_dependency_given_later_holds_the_item_out_of_ready_until_it_merges() {
    let p = own::project("item-depend");
    open(&p, "the phase goal");
    add(&p, "the base");
    add(&p, "built on the base");
    let ready = || -> Vec<u32> { p.load().unwrap().state.ready().map(|i| i.id.0).collect() };
    let wren = Actor::Agent(AgentName("wren".to_owned()));
    claim(&p, &wren, ItemId(2)).unwrap();
    let out = depend(&p, &wren, ItemId(2), &[ItemId(1)]).unwrap();
    assert_eq!(
        out.text,
        "I-2 depends on I-1\n  \
         waits on I-1: `ris ready` leaves it out until it has merged\n  \
         next: wren holds it, and releases it with `ris release I-2`"
    );
    assert_eq!(
        out.json,
        serde_json::json!({
            "item": "I-2",
            "added": ["I-1"],
            "depends_on": ["I-1"],
            "waiting_on": ["I-1"],
            "holder": "wren",
        })
    );
    release(&p, &wren, ItemId(2)).unwrap();
    assert_eq!(ready(), [1]);
    assert_eq!(
        own::error(depend(&p, &wren, ItemId(1), &[ItemId(2)])).to_string(),
        "refused: I-2 waits on I-1, so I-1 would wait on itself\n  \
         next: leave I-2 out; `ris show I-2` lists what it depends on"
    );
    merged(&p, 1, "abc");
    assert_eq!(ready(), [2]);
}

/// The brief `ris claim` prints cites the project's rules file while it
/// is there and the built-in rules once it is not, and gives the seat
/// the role the configuration gives it.
#[test]
fn a_claim_s_brief_names_the_rules_file_that_is_there_and_the_seat_s_role() {
    let p = own::project("item-claim");
    open(&p, "the phase goal");
    add(&p, "the base");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let out = claim(&p, &heron, ItemId(1)).unwrap();
    assert!(out.text.starts_with("claimed I-1\n"), "{}", out.text);
    assert_eq!(out.json["rules"]["path"], "OSIRIS.md");
    assert_eq!(out.json["project"]["role"], "lead");

    release(&p, &heron, ItemId(1)).unwrap();
    std::fs::remove_file(p.root.join("OSIRIS.md")).unwrap();
    let out = claim(&p, &heron, ItemId(1)).unwrap();
    assert!(out.text.contains("rules:   `ris rules`"), "{}", out.text);
    assert!(!out.text.contains("OSIRIS.md"), "{}", out.text);
}

/// `heron`'s report, kept as its run would keep it, of a five-hour
/// window at `used` that resets at `resets_at`.
fn report_usage(p: &ris::project::Project, used: f64, resets_at: u64) {
    ris::usage_windows::keep(
        &p.root,
        "heron",
        &ris::usage_windows::Report {
            read_at: ris::project::now_millis(),
            windows: vec![ris::usage_windows::Window {
                name: "five_hour".to_owned(),
                used,
                resets_at: Some(resets_at),
                length_mins: None,
            }],
        },
    );
}

/// A seat whose five-hour window is at the threshold its binding sets
/// is refused a claim, giving the window, the share, the threshold and
/// the reset, while it still hands back what it holds; below the
/// threshold, or once the window has reset, it claims.
#[test]
fn a_seat_at_its_threshold_is_refused_a_claim_and_still_hands_back_what_it_holds() {
    let p = own::seated(
        &own::project("item-claim-held-back"),
        "[agents.heron]\nrole = \"lead\"\nhold_back = { five_hour = \"90%\" }\n",
    );
    open(&p, "the phase goal");
    add(&p, "the first");
    add(&p, "the second");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let reset = ris::project::now_millis() + 3_600_000;
    report_usage(&p, 0.89, reset);
    claim(&p, &heron, ItemId(1)).expect("below its threshold it claims");
    report_usage(&p, 0.92, reset);
    let refused = own::error(claim(&p, &heron, ItemId(2)));
    let ris::project::CliError::HeldBack { seat, held } = &refused else {
        panic!("expected a hold, got {refused:?}");
    };
    assert_eq!(seat, "heron");
    assert_eq!(held.until, reset);
    let text = refused.to_string();
    assert!(
        text.starts_with(
            "refused: heron is held back near its usage limit: five_hour 92% used, at its \
             threshold of 90%, resets "
        ) && text.contains("\n  next: end the session"),
        "{text}"
    );
    assert_eq!(crate::exit_code(&refused), 2, "a refusal's exit status");
    // What it holds it still hands back.
    release(&p, &heron, ItemId(1)).expect("a release goes on while it holds back");
    // A share whose window has reset holds nothing back.
    report_usage(&p, 0.92, ris::project::now_millis() - 1);
    claim(&p, &heron, ItemId(2)).expect("the window has reset");
}

/// A seat at its threshold that stopped with an item in hand is started
/// to finish it, so `ris status` shows its stop as any seat's and not as
/// held back; once it has nothing in hand, its hold is why it is
/// stopped.
#[test]
fn a_seat_at_its_threshold_is_shown_held_back_only_with_nothing_in_hand() {
    use ris::status::StopReason;
    let p = own::seated(
        &own::project("item-held-in-hand"),
        "[agents.heron]\nrole = \"lead\"\nhold_back = { five_hour = \"90%\" }\n",
    );
    open(&p, "the phase goal");
    add(&p, "the work");
    let name = AgentName("heron".to_owned());
    let heron = Actor::Agent(name.clone());
    let runner = p.text("runner", "claude").unwrap();
    run(
        &p,
        &Command::RunStart {
            seat: name.clone(),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
    // The run's output, which its stop is read from.
    let started = p.load().unwrap().state.running[&name];
    let runs = p.runs_dir();
    std::fs::create_dir_all(&runs).unwrap();
    let output = serde_json::json!({"type": "result", "is_error": false, "result": "done"});
    std::fs::write(
        ris::runner::run_file(&runs, "heron", started),
        output.to_string(),
    )
    .unwrap();
    claim(&p, &heron, ItemId(1)).expect("below its threshold it claims");
    report_usage(&p, 0.92, ris::project::now_millis() + 3_600_000);
    run(
        &p,
        &Command::RunStop {
            seat: name,
            actor: Actor::Person,
            status: Some(0),
            usage: None,
            resets_at: None,
            ended_at: None,
            held_back_until: None,
            unreachable: false,
            usage_limit: None,
        },
    );
    let reason = |p: &ris::project::Project| {
        ris::status::seats(p, &p.load().unwrap())
            .into_iter()
            .find(|s| s.seat == "heron")
            .and_then(|s| s.stopped)
            .map(|st| st.reason)
    };
    let in_hand = reason(&p);
    assert!(
        in_hand.is_some_and(|r| r != StopReason::HeldBack),
        "{in_hand:?}"
    );
    release(&p, &heron, ItemId(1)).expect("a release goes on while it holds back");
    assert_eq!(reason(&p), Some(StopReason::HeldBack));
}

/// A stand-in for asking a tool's usage apart from a run
/// (`ris::adapter::UsageAsker`): a primary window at 95%, resetting in
/// an hour, over the 90% threshold of [`finch`].
fn near_its_limit(
    _program: &str,
    _bound: std::time::Duration,
) -> Result<Vec<ris::usage_windows::Window>, String> {
    Ok(vec![ris::usage_windows::Window {
        name: "primary".to_owned(),
        used: 0.95,
        resets_at: Some(ris::project::now_millis() + 3_600_000),
        length_mins: Some(300),
    }])
}

/// A seat on `runner` holding back at 90% of its primary window, or with
/// no threshold where `threshold` is false.
fn finch(runner: &str, threshold: bool) -> String {
    let hold = if threshold {
        "hold_back = { primary = \"90%\" }\n"
    } else {
        ""
    };
    format!("[agents.finch]\nrole = \"builder\"\nrunner = \"{runner}\"\n{hold}")
}

/// A project named `name` whose seats are `seats`, with an open phase and
/// one item.
fn phase_for(name: &str, seats: &str) -> ris::project::Project {
    let p = own::seated(&own::project(name), seats);
    open(&p, "the phase goal");
    add(&p, "the work");
    p
}

/// finch's run started in `p`'s log, as `ris seat start` records it.
fn start_finch(p: &ris::project::Project) {
    let runner = p.text("runner", "codex").unwrap();
    run(
        p,
        &Command::RunStart {
            seat: AgentName("finch".to_owned()),
            actor: Actor::Person,
            runner,
            model: None,
            reasoning: None,
            process: None,
            at_reset: false,
            held_back_until: None,
        },
    );
}

/// finch's mark in `p`'s log (`ris::usage_ask::mark`), from its run's
/// start.
fn finchs_mark(p: &ris::project::Project) -> u64 {
    let l = p.load().unwrap();
    let seat = AgentName("finch".to_owned());
    ris::usage_ask::mark(&l.log, &seat, l.state.running[&seat])
}

/// finch's tool asked with the log `at` events long, the answer
/// [`near_its_limit`].
fn asked_at(p: &ris::project::Project, at: u64) {
    ris::usage_ask::ask_once(&p.root, "finch", near_its_limit, "codex", at);
}

/// What a claim by finch finds of the asking it is held to, and whether
/// it may take new work, given no time to wait: the deadline is now, so
/// a claim that would wait finds no asking since its mark.
fn claim_now(
    p: &ris::project::Project,
) -> (ris::usage_ask::Awaited, Result<(), ris::project::CliError>) {
    let now = std::time::Instant::now();
    (
        ris::usage_ask::awaited(p, "finch", now).unwrap(),
        ris::hold_back::takes_new_work_by(p, &own::seat("finch"), now),
    )
}

/// A seat whose tool is asked apart from a run, with a threshold and a
/// live run, is held to the asking since its mark: with only a note from
/// before the mark it goes through, though the report is over its
/// threshold, and with a note since the mark over its threshold it is
/// held back.
#[test]
fn a_claim_is_held_to_the_asking_since_its_mark_and_goes_through_where_none_came() {
    let p = phase_for("item-claim-awaited", &finch("codex", true));
    start_finch(&p);
    let mark = finchs_mark(&p);
    asked_at(&p, mark - 1);
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, ris::usage_ask::Awaited::Unanswered);
    takes.expect("with no asking since its mark the claim goes through");

    asked_at(&p, p.load().unwrap().state.len);
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, ris::usage_ask::Awaited::Answered);
    let refused = takes.expect_err("the answer since its mark is over its threshold");
    assert!(
        matches!(&refused, ris::project::CliError::HeldBack { seat, .. } if seat == "finch"),
        "{refused:?}"
    );
}

/// Where the seat's tool is not asked apart from a run, it has no
/// threshold, or no run of it is alive, the claim waits for no asking:
/// the report stands as it is, so a seat with a threshold is held back
/// by the report before its mark. Each case has a note only from before
/// the mark, so a claim that waited would find none and go through.
#[test]
fn a_claim_waits_for_no_asking_where_none_is_made() {
    let held = |refused: Result<(), ris::project::CliError>, case: &str| {
        assert!(
            matches!(refused, Err(ris::project::CliError::HeldBack { .. })),
            "{case}: {refused:?}"
        );
    };
    let not_asked = ris::usage_ask::Awaited::NotAsked;

    // No threshold.
    let p = phase_for("item-claim-no-threshold", &finch("codex", false));
    start_finch(&p);
    asked_at(&p, finchs_mark(&p) - 1);
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, not_asked, "with no threshold");
    takes.expect("with no threshold nothing holds the seat back");

    // A tool whose run output reports its usage, so it is not asked apart.
    let p = phase_for("item-claim-not-asked-apart", &finch("claude", true));
    start_finch(&p);
    asked_at(&p, finchs_mark(&p) - 1);
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, not_asked, "on a tool not asked apart from a run");
    held(takes, "on a tool not asked apart from a run");

    // No run started.
    let p = phase_for("item-claim-no-run", &finch("codex", true));
    asked_at(&p, 0);
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, not_asked, "with no run started");
    held(takes, "with no run started");

    // A run whose process has gone: its lock is there and nobody holds it.
    let p = phase_for("item-claim-run-gone", &finch("codex", true));
    start_finch(&p);
    asked_at(&p, finchs_mark(&p) - 1);
    let lock = ris::status::run_lock_file(&p, "finch");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    std::fs::write(&lock, "").unwrap();
    assert!(!ris::status::run_alive(&p, "finch"), "the run is gone");
    let (awaited, takes) = claim_now(&p);
    assert_eq!(awaited, not_asked, "with no run alive");
    held(takes, "with no run alive");

    // A seat the configuration does not name.
    let p = phase_for("item-claim-unnamed", "");
    assert_eq!(
        claim_now(&p).0,
        not_asked,
        "for a seat the configuration does not name"
    );
}

/// `ris item add` with `args` after it, as typed.
fn item_add(args: &[&str]) -> crate::ItemAdd {
    match crate::tests::parsed(&[&["item", "add"][..], args].concat()) {
        crate::Cmd::Item {
            action: crate::ItemCmd::Add(a),
        } => a,
        _ => panic!("ris item add parses to Add"),
    }
}

/// `ris item add` and `ris item phase` say where the item is: in the
/// open phase, tagged for a later one, or in the backlog. A writing seat
/// or an auditor adds to the open phase or the backlog and is refused a
/// later phase, which the advisor and the person may name.
#[test]
fn an_item_is_added_and_tagged_saying_where_it_is_and_only_a_planner_names_a_later_phase() {
    use ris::project::CliError;
    let seat = |name: &str| Actor::Agent(AgentName(name.to_owned()));
    let p = own::seated(
        &own::project("item-tag"),
        "[agents.heron]\nrole = \"lead\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.kite]\nrole = \"advisor\"\n",
    );
    let out = super::add(&p, &Actor::Person, &item_add(&["someday"])).unwrap();
    assert_eq!(
        out.text,
        "added I-1 with no phase (the backlog)\n  \
         next: tag it for a phase with `ris item phase I-1 <P-n>`"
    );
    assert!(out.json["phase"].is_null(), "{}", out.json);
    let out = super::add(&p, &Actor::Person, &item_add(&["first", "--phase", "P-1"])).unwrap();
    assert_eq!(
        out.text,
        "added I-2, tagged for P-1, which has it when it opens"
    );
    assert_eq!(
        (&out.json["item"], &out.json["phase"]),
        (&"I-2".into(), &"P-1".into())
    );
    super::add(&p, &seat("kite"), &item_add(&["second", "--phase", "P-2"])).unwrap();

    for name in ["heron", "wren"] {
        let refused = super::add(&p, &seat(name), &item_add(&["mine", "--phase", "P-1"])).err();
        assert!(
            matches!(&refused, Some(CliError::RoleForbids { what, .. }) if *what == ris::project::PLANS_PHASES),
            "{name}: {refused:?}"
        );
        for args in [&["found on the way"][..], &["a gap", "--phase", "none"]] {
            let out = super::add(&p, &seat(name), &item_add(args)).unwrap();
            assert!(out.json["phase"].is_null(), "{name}: {}", out.json);
        }
    }

    let out = super::tag(&p, &seat("kite"), ItemId(1), Some(PhaseId(2))).unwrap();
    assert_eq!(out.text, "I-1 tagged for P-2, which has it when it opens");
    assert_eq!(
        (&out.json["item"], &out.json["phase"]),
        (&"I-1".into(), &"P-2".into())
    );
    let out = super::tag(&p, &seat("kite"), ItemId(1), None).unwrap();
    assert_eq!(out.text, "I-1 has no phase (the backlog)");
    assert!(out.json["phase"].is_null(), "{}", out.json);

    // With P-1 open, a writing seat gives it, and still no later one.
    open(&p, "the first");
    let out = super::add(&p, &seat("heron"), &item_add(&["here", "--phase", "P-1"])).unwrap();
    assert_eq!(out.text, "added I-8");
    assert!(super::add(&p, &seat("heron"), &item_add(&["there", "--phase", "P-2"])).is_err());
    let out = super::tag(&p, &Actor::Person, ItemId(1), Some(PhaseId(1))).unwrap();
    assert_eq!(out.text, "I-1 is in P-1, the open phase");
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// `ris item add <goal>` as the person, with `--reworks` and
/// `--no-rework` as given.
fn add_saying(goal: &str, reworks: Option<ItemId>, no_rework: bool) -> crate::ItemAdd {
    crate::ItemAdd {
        goal: goal.to_owned(),
        checks: Vec::new(),
        no_checks: true,
        depends_on: Vec::new(),
        carries: Vec::new(),
        reworks,
        no_rework,
        further: false,
        phase: None,
    }
}

/// With I-1 merged and M-1 a finding about it, an item citing M-1 is
/// refused with neither flag, and each flag reaches the core as what it
/// says: `--reworks I-1` links the item, `--no-rework` adds it with no
/// link.
#[test]
fn an_item_naming_a_finding_about_merged_work_is_added_with_either_flag() {
    let p = own::project("item-rework");
    open(&p, "rework");
    add(&p, "the merged work");
    merged(&p, 1, "abc");
    let heron = AgentName("heron".to_owned());
    let body = p.text("body", "what was seen").unwrap();
    run(
        &p,
        &Command::MessageSend {
            from: Actor::Agent(AgentName("wren".to_owned())),
            to: heron,
            kind: ris_core::primitives::MessageKind::Finding,
            about: Some(ItemId(1)),
            body,
        },
    );
    let goal = "Fix what M-1 found.";
    let refused = super::add(&p, &Actor::Person, &add_saying(goal, None, false)).err();
    assert!(
        matches!(
            refused,
            Some(ris::project::CliError::Refused(
                ris_core::refusal::Refusal::FindingNotReworked { .. }
            ))
        ),
        "{refused:?}"
    );
    super::add(
        &p,
        &Actor::Person,
        &add_saying(goal, Some(ItemId(1)), false),
    )
    .unwrap();
    super::add(&p, &Actor::Person, &add_saying(goal, None, true)).unwrap();
    let items = p.load().unwrap().state.items;
    assert_eq!(items[&ItemId(2)].reworks, Some(ItemId(1)));
    assert_eq!(items[&ItemId(3)].reworks, None);
}

/// `ris item add` with no `--check` holds the item to every declared
/// check, with `--check` to those named, and with `--no-checks` to none.
#[test]
fn an_item_added_naming_no_checks_gets_every_declared_check_and_no_checks_none() {
    let made = own::project("item-checks");
    let p = own::with_build_and_test(&made);
    open(&p, "checks");
    let adding = |goal: &str, checks: &[&str], no_checks: bool| crate::ItemAdd {
        checks: checks.iter().map(|c| (*c).to_owned()).collect(),
        no_checks,
        ..add_saying(goal, None, false)
    };
    for a in [
        adding("by hand", &[], false),
        adding("one", &["test"], false),
        adding("by hand, none", &[], true),
    ] {
        super::add(&p, &Actor::Person, &a).unwrap();
    }
    let checks: Vec<Vec<String>> = p
        .load()
        .unwrap()
        .state
        .items
        .values()
        .map(|i| i.checks.iter().map(|c| c.0.clone()).collect())
        .collect();
    assert_eq!(
        checks,
        [
            vec!["build".to_owned(), "test".to_owned()],
            vec!["test".to_owned()],
            vec![]
        ]
    );
}

/// Items retired in one command are listed once each, in the order they
/// were given.
#[test]
fn retiring_names_each_item_once_in_the_order_given() {
    let p = own::project("item-retire");
    open(&p, "retire");
    add(&p, "base");
    add(&p, "built on base");
    let items = [ItemId(1), ItemId(2), ItemId(1)];
    let out = retire(&p, &Actor::Person, &items, "the client dropped it", None).unwrap();
    assert_eq!(out.text, "retired I-1, I-2");
    assert_eq!(out.json["items"], serde_json::json!(["I-1", "I-2"]));
}

/// The person's retire of an item a seat has claimed ends the claim, and
/// the seat is sent a handoff about the item saying so; the ready item
/// retired with it tells no one.
#[test]
fn retiring_a_claimed_item_tells_its_seat_by_a_handoff() {
    let p = own::project("item-retire-claimed");
    open(&p, "retire");
    add(&p, "claimed");
    add(&p, "ready");
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".to_owned()),
        },
    );
    let both = [ItemId(1), ItemId(2)];
    let out = retire(&p, &Actor::Person, &both, "not needed", None).unwrap();
    assert_eq!(
        out.text,
        "retired I-1, I-2\n  heron held I-1: told by a handoff that its claim ended"
    );
    let l = p.load().unwrap();
    let told: Vec<_> = l
        .state
        .messages
        .iter()
        .map(|m| (m.to.0.as_str(), m.kind, m.about))
        .collect();
    assert_eq!(
        told,
        [(
            "heron",
            ris_core::primitives::MessageKind::Handoff,
            Some(ItemId(1))
        )]
    );
    assert_eq!(l.state.in_hand(&AgentName("heron".to_owned())).count(), 0);
}

/// A seat's request sets the item aside and shows in `ris status`, item,
/// seat and reason, apart from the decisions; the person's `ris item
/// retire` closes it, and records the kind the request gave where the
/// person gives none. No decision is raised on the way.
#[test]
fn a_retire_request_shows_in_status_until_the_person_retires_the_item() {
    let p = own::project("item-retire-request");
    open(&p, "retire requests");
    add(&p, "fix the scan");
    let heron = own::seat("heron");
    let why = "852664e already fixed it";
    let built = Some(RetireKind::Built);
    let out = retire_request(&p, &heron, ItemId(1), why, built, false).unwrap();
    assert_eq!(
        out.text,
        "asked the person to retire I-1; it is set aside until they answer \
         (`ris item retire I-1 --reason \"<why>\"` retires it; \
         `ris item retire-request I-1 --refuse --reason \"<why>\"` returns it to ready \
         and tells the seat)"
    );
    assert_eq!(
        out.json,
        serde_json::json!({ "item": "I-1", "refused": false, "seat": "heron", "state": "blocked" })
    );
    let status = ris::status::render(&p, &p.load().unwrap());
    assert_eq!(
        status.json["retire_requests"],
        serde_json::json!([{
            "item": "I-1",
            "seat": "heron",
            "reason": "852664e already fixed it",
            "said": "heron asks to retire I-1: 852664e already fixed it",
        }])
    );
    assert!(
        status.text.contains(
            "1 retire request(s) wait on you, apart from the decisions\n  \
             heron asks to retire I-1: 852664e already fixed it\n  next: "
        ),
        "{}",
        status.text
    );
    retire(
        &p,
        &Actor::Person,
        &[ItemId(1)],
        "nothing left to build",
        None,
    )
    .unwrap();
    let l = p.load().unwrap();
    let recorded = l.log.iter().find_map(|e| match &e.structure {
        Structure::ItemsRetired { kind, .. } => Some(*kind),
        _ => None,
    });
    assert_eq!(recorded, Some(built));
    assert_eq!(l.state.retire_requests().count(), 0);
    assert!(l.state.decisions.is_empty());
    let status = ris::status::render(&p, &l);
    assert_eq!(status.json["retire_requests"], serde_json::json!([]));
    assert!(!status.text.contains("retire request"), "{}", status.text);
}

/// The person's refusal returns the item to ready and sends the reason
/// to the seat that asked, as a handoff about the item.
#[test]
fn a_refused_retire_request_returns_the_item_and_tells_the_seat() {
    let p = own::project("item-retire-refuse");
    open(&p, "retire requests");
    add(&p, "fix the scan");
    let heron = own::seat("heron");
    retire_request(
        &p,
        &heron,
        ItemId(1),
        "852664e already fixed it",
        None,
        false,
    )
    .unwrap();
    let out = retire_request(
        &p,
        &Actor::Person,
        ItemId(1),
        "the second case is not tested",
        None,
        true,
    )
    .unwrap();
    assert_eq!(
        out.text,
        "refused heron's request to retire I-1, and sent it the reason; I-1 is ready"
    );
    assert_eq!(
        out.json,
        serde_json::json!({ "item": "I-1", "refused": true, "seat": "heron", "state": "ready" })
    );
    let l = p.load().unwrap();
    let told = l.state.messages.last().expect("the seat is told");
    assert_eq!(
        (&told.to, told.kind, told.about),
        (
            &AgentName("heron".into()),
            ris_core::primitives::MessageKind::Handoff,
            Some(ItemId(1))
        )
    );
    assert_eq!(l.text(told.at, "body"), "the second case is not tested");
    assert!(l.state.decisions.is_empty());
}

/// In a repository of the test's own, retiring an item and superseding
/// one each remove the branch of the item's checkpoint, and leave the
/// branch of an item still in the work.
#[test]
fn retiring_and_superseding_remove_the_items_checkpoint_branches() {
    let p = own::project("item-retire-checkpoint");
    own::git_repo(&p);
    std::fs::write(p.root.join("notes.txt"), "base line\n").unwrap();
    own::commit(&p, &["notes.txt"], "base");
    open(&p, "settle");
    ["retired", "superseded", "its replacement"]
        .into_iter()
        .for_each(|goal| add(&p, goal));
    let branches = [1, 2, 3].map(|n| ris::checkpoint::branch(ItemId(n)));
    branches
        .iter()
        .for_each(|b| ris::git::git(&p.root, &["branch", b]).map(drop).unwrap());

    retire(&p, &Actor::Person, &[ItemId(1)], "not needed", None).unwrap();
    supersede(&p, &Actor::Person, ItemId(2), ItemId(3)).unwrap();
    let there = branches.map(|b| ris::git::branch_exists(&p.root, &b));
    assert_eq!(there, [false, false, true]);
}

/// In a repository of the test's own, `ris item changed` gives the
/// merged item whose commit last changed a line, and no item for a line
/// of a commit that is no item's, nor for one whose trailer cites an
/// item that has not merged. I-1's commit carries no trailer, as with
/// trailers off, so it is found by the merge the log records at its
/// hash alone.
#[test]
fn a_line_names_the_merged_item_whose_commit_last_changed_it() {
    let p = own::project("item-changed");
    own::git_repo(&p);
    let notes = p.root.join("notes.txt");
    std::fs::write(&notes, "base line\n").unwrap();
    let base = own::commit(&p, &["notes.txt"], "base");
    open(&p, "rework");
    add(&p, "first");
    add(&p, "second");
    std::fs::write(&notes, "base line\nfirst's line\n").unwrap();
    let first = own::commit(&p, &["notes.txt"], "feat: first");
    merged(&p, 1, &first);
    std::fs::write(&notes, "base line\nfirst's line\nsecond's line\n").unwrap();
    own::commit(
        &p,
        &["notes.txt"],
        "feat: second\n\nItem: I-2\nAgent: heron",
    );

    let out = changed_in(&p, &p.root, "notes.txt:2").unwrap();
    assert_eq!(
        out.text,
        format!("notes.txt:2 was last changed by I-1, at commit {first}")
    );
    assert_eq!(out.json["item"], "I-1");
    assert_eq!(out.json["line"], 2);

    let out = changed_in(&p, &p.root, "notes.txt:1").unwrap();
    assert!(out.text.ends_with("which is no item's"), "{}", out.text);
    assert_eq!(out.json["item"], serde_json::Value::Null);
    assert_eq!(out.json["commit"], base.as_str());

    let out = changed_in(&p, &p.root, "notes.txt:3").unwrap();
    assert_eq!(out.json["item"], serde_json::Value::Null, "{}", out.json);

    match changed_in(&p, &p.root, "notes.txt").err() {
        Some(ris::project::CliError::Other(why)) => {
            assert!(why.contains("<path>:<line>"), "{why}")
        }
        other => panic!("expected a file and a line to be asked for, got {other:?}"),
    }
}

/// In a repository of the test's own, a claim whose brief says that
/// merged work has changed code the item cites writes the record `ris
/// metrics` counts by, after the claim; a claim whose brief says nothing
/// of the kind writes none.
#[test]
fn a_claim_records_that_its_brief_showed_changed_cited_code() {
    let p = own::project("item-claim-cited");
    own::git_repo(&p);
    let notes = p.root.join("notes.txt");
    std::fs::write(&notes, "base line\n").unwrap();
    own::commit(&p, &["notes.txt"], "base");
    open(&p, "cited");
    add(&p, "first");
    add(&p, "Change the line in notes.txt again.");
    add(&p, "Something that cites no file.");
    std::fs::write(&notes, "base line\nfirst's line\n").unwrap();
    let first = own::commit(&p, &["notes.txt"], "feat: first");
    merged(&p, 1, &first);

    let out = claim(&p, &own::seat("heron"), ItemId(2)).unwrap();
    assert!(
        out.text
            .contains("cited code changed since this item was written: notes.txt by I-1"),
        "{}",
        out.text
    );
    claim(&p, &own::seat("wren"), ItemId(3)).unwrap();
    let l = p.load().unwrap();
    let shown: Vec<(ItemId, &str)> = l
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::CitedChangeShown { item, to } => Some((*item, to.0.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(shown, [(ItemId(2), "heron")]);
}

/// A commit's item is the one merged at it, or else the merged item its
/// trailer cites; a trailer citing an item not merged cites none.
#[test]
fn a_commit_s_item_is_the_one_merged_at_it_or_the_merged_one_its_trailer_names() {
    let p = own::project("item-of-commit");
    open(&p, "rework");
    add(&p, "first");
    add(&p, "second");
    merged(&p, 1, "abc");
    let l = p.load().unwrap();
    assert_eq!(item_of_commit(&l, "abc", None), Some(ItemId(1)));
    assert_eq!(item_of_commit(&l, "def", Some(ItemId(1))), Some(ItemId(1)));
    assert_eq!(item_of_commit(&l, "def", Some(ItemId(2))), None);
    assert_eq!(item_of_commit(&l, "def", None), None);
}

/// A place is a path and a line counted from 1.
#[test]
fn a_place_is_a_path_and_a_line() {
    assert_eq!(file_line("src/main.rs:12").unwrap(), ("src/main.rs", 12));
    for bad in ["notes.txt", "notes.txt:0", ":3", "notes.txt:x"] {
        assert!(file_line(bad).is_err(), "{bad}");
    }
}

/// I-1 is left unmerged by P-1 and has no phase; brought in, it is in
/// the open P-2, and the command's data says so.
#[test]
fn bringing_in_names_the_item_and_the_phase_it_is_now_in() {
    let p = own::project("item-bring-in");
    open(&p, "first");
    add(&p, "old work");
    run(&p, &Command::PhaseClose);
    open(&p, "second");
    let out = bring_in(&p, &Actor::Person, ItemId(1)).unwrap();
    assert_eq!(out.json["item"], "I-1");
    assert_eq!(out.json["phase"], "P-2");
}
