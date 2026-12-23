//! What `ris decision explain` reads of what it is typed, against a
//! real store (`cmd::own`) for the project's policy. Whether a case is
//! accepted (by whom, with a point for every option, while the decision
//! is open) is the core's and is tested there.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, DecisionId, ItemId};
use ris_core::primitives::DecisionClass;

use super::points;
use crate::cmd::own::{self, add, open, run};

fn heron() -> Actor {
    Actor::Agent(AgentName("heron".to_owned()))
}

/// heron raises a substantive decision about no item, with options
/// `first` and `second`, recommending the first.
fn raise(p: &Project, question: &str) {
    raise_about(p, None, question);
}

/// heron raises a substantive decision about `about`, or no item, with
/// options `first` and `second`, recommending the first.
fn raise_about(p: &Project, about: Option<ItemId>, question: &str) {
    run(
        p,
        &Command::DecisionRaise {
            by: heron(),
            about,
            class: DecisionClass::Substantive,
            question: p.text("question", question).unwrap(),
            options: vec![
                p.text("option.0", "first").unwrap(),
                p.text("option.1", "second").unwrap(),
            ],
            recommended: 0,
            rationale: p.text("rationale", "").unwrap(),
        },
    );
}

/// The decision `id` as `ris --json show` gives it.
fn shown(p: &Project, id: &str) -> serde_json::Value {
    ris::render::show(&p.load().unwrap(), id, &Actor::Person, Styling::PLAIN)
        .unwrap()
        .json
}

/// The walk of the queue by `actor` with `typed` as stdin's lines: what
/// it returned, and the screens it wrote.
// Mutable by interface: `ris_core::store::Store::append` takes the
// store through `&mut self`, so the walk, which writes, takes its
// project so.
fn walked(p: &mut Project, actor: &Actor, typed: &str) -> (Result<Output, CliError>, String) {
    let input = ris::decide::Lines(typed.as_bytes());
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the walk writes each screen to one.
    let mut screen = Vec::new();
    let out = ris::decide::walk(p, actor, input, &mut screen, Styling::PLAIN);
    (out, String::from_utf8(screen).unwrap())
}

/// `ris decide` with no decision: only the person walks the queue; the
/// queue as JSON is each decision's eli5 document; each screen is the
/// case and then a prompt naming every way to answer; a key that is no
/// answer is read past; each answer is taken at once, so the end of
/// input or `q` keeps what was taken; Enter skips the rationale; `o`
/// takes the person's own answer, an empty one going back to the prompt,
/// and records it as `ris decide D-n --other` does.
#[test]
fn the_person_walks_the_queue_one_decision_at_a_time() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-walk");
    open(&p, "decide");
    raise(&p, "Which engine?");
    raise(&p, "Which format?");
    raise(&p, "Which name?");
    run(
        &p,
        &Command::Explain {
            decision: DecisionId(1),
            by: heron(),
            summary: p.text("summary", "Where the log lives today").unwrap(),
            pros: vec![(0, p.text("option.0.pro", "nothing to install").unwrap())],
            cons: vec![(1, p.text("option.1.con", "a native build").unwrap())],
            why: p.text("why", "One file to back up").unwrap(),
        },
    );

    match walked(&mut p, &heron(), "0\n\n").0 {
        Err(CliError::Other(why)) => assert!(why.contains("the person's"), "{why}"),
        Err(other) => panic!("expected the walk refused to a seat, got {other:?}"),
        Ok(out) => panic!("expected the walk refused to a seat, got {}", out.text),
    }

    let q = ris::decide::queue_output(&p.load().unwrap()).json;
    let queue = q["queue"].as_array().unwrap();
    let ids: Vec<&str> = queue
        .iter()
        .map(|e| e["decision"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["D-1", "D-2", "D-3"], "{q}");
    assert_eq!(
        queue[0]["explanation"]["summary"], "Where the log lives today",
        "{q}"
    );
    assert!(queue[1]["explanation"].is_null(), "{q}");

    // Option 1 for D-1 with a rationale, past an unknown key and an
    // out-of-range digit; D-2 skipped; input ends at D-3, which quits.
    let (out, screen) = walked(&mut p, &Actor::Person, "x\n7\n1\nnative is fine here\ns\n");
    let out = out.unwrap();
    assert!(screen.contains("Where the log lives today"), "{screen}");
    assert!(screen.contains("+ nothing to install"), "{screen}");
    for id in ["D-1", "D-2", "D-3"] {
        let prompt =
            format!("{id}: pick 0-1, o for none of these (your own answer), s to skip, q to quit");
        assert_eq!(screen.matches(&prompt).count(), 1, "{prompt}: {screen}");
    }
    assert!(!screen.contains("answer:  ris decide"), "{screen}");
    assert!(screen.contains("D-1 taken: option 1"), "{screen}");
    assert!(screen.contains("Which format?"), "{screen}");
    assert!(screen.contains("Which name?"), "{screen}");
    assert!(out.text.contains("still open: D-2, D-3"), "{}", out.text);
    let d1 = shown(&p, "D-1");
    assert_eq!(d1["state"], "taken", "{d1}");
    assert_eq!(d1["chosen"], 1, "{d1}");
    assert_eq!(d1["rationale"], "native is fine here", "{d1}");
    assert_eq!(shown(&p, "D-2")["state"], "open");

    // q quits at once and takes nothing.
    let (out, screen) = walked(&mut p, &Actor::Person, "q\n");
    assert!(out.unwrap().text.contains("taken: none"));
    assert!(!screen.contains("Which name?"), "{screen}");

    // Enter skips D-2's rationale. For D-3, an empty own answer goes back
    // to the prompt; a typed one is taken with its rationale.
    let (out, screen) = walked(
        &mut p,
        &Actor::Person,
        "0\n\no\n\no\nneither: a third name\nnone fits\n",
    );
    out.unwrap();
    assert!(screen.contains("D-2 taken: option 0"), "{screen}");
    assert_eq!(
        screen.matches("your own answer (Enter goes back)").count(),
        2,
        "{screen}"
    );
    assert_eq!(
        screen.matches("D-3: pick 0-1, o for none of these").count(),
        2,
        "{screen}"
    );
    assert!(
        screen.contains("D-3 taken: your own answer, recorded as a new option"),
        "{screen}"
    );
    let d2 = shown(&p, "D-2");
    assert_eq!(d2["state"], "taken", "{d2}");
    assert_eq!(d2["rationale"], "", "{d2}");
    let d3 = shown(&p, "D-3");
    assert_eq!(d3["state"], "taken", "{d3}");
    assert_eq!(d3["rationale"], "none fits", "{d3}");
    assert!(d3.to_string().contains("neither: a third name"), "{d3}");

    // The record is the one `ris decide D-n --other` makes: apart from
    // the decision's own id, question and place in the log, the two
    // documents are equal.
    raise(&p, "Which colour?");
    super::decide(
        &mut p,
        &Actor::Person,
        DecisionId(4),
        None,
        Some("neither: a third name"),
        "none fits",
    )
    .unwrap();
    let without_place = |doc: serde_json::Value| -> serde_json::Value {
        doc.as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| !["id", "question", "raised_at_event"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    assert_eq!(without_place(d3), without_place(shown(&p, "D-4")));

    let (out, _) = walked(&mut p, &Actor::Person, "");
    assert_eq!(out.unwrap().text, "no open substantive decisions");
    let q = ris::decide::queue_output(&p.load().unwrap()).json;
    assert_eq!(q["queue"], serde_json::json!([]));
}

/// `ris decide D-n` with neither `--choose` nor `--other` is refused,
/// naming `--choose`; with `--choose` and no rationale it is taken with
/// an empty one.
#[test]
fn a_named_decision_needs_an_answer_and_its_rationale_is_optional() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-named");
    open(&p, "decide");
    raise(&p, "Which engine?");
    match super::decide(&mut p, &Actor::Person, DecisionId(1), None, None, "") {
        Err(CliError::Other(why)) => assert!(why.contains("--choose"), "{why}"),
        Err(other) => panic!("expected an answer asked for, got {other:?}"),
        Ok(out) => panic!("expected an answer asked for, got {}", out.text),
    }
    super::decide(&mut p, &Actor::Person, DecisionId(1), Some(0), None, "").unwrap();
    assert_eq!(shown(&p, "D-1")["rationale"], "");
}

/// A substantive decision raised about an item says it is queued for
/// the person and that the item is set aside, so the seat takes another.
#[test]
fn a_substantive_decision_about_an_item_says_the_item_is_set_aside() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-raise");
    open(&p, "four steps");
    add(&p, "needs a judgement");
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".to_owned()),
        },
    );
    let out = super::raise(
        &mut p,
        &heron(),
        &crate::DecisionRaise {
            wording: crate::DecisionWording {
                question: "which way?".to_owned(),
                options: vec!["a".to_owned(), "b".to_owned()],
                recommend: 0,
            },
            about: Some(ItemId(1)),
            substantive: true,
            reason: String::new(),
        },
    )
    .unwrap();
    assert_eq!(
        out.text,
        "D-1 queued for the person's review; I-1 is set aside, take another"
    );
}

/// heron's `ris claim I-1`.
fn claim_the_work(p: &Project) {
    run(
        p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".to_owned()),
        },
    );
}

/// `ris decide D-n` says in its text and its JSON what follows from the
/// answer: a decision about an item in the work, taken by an option,
/// puts the item back to ready and is carried by it; one about no item,
/// or answered outside its options, is queued, and with no seat running
/// `ris up` is named to take it up. `ris status` counts what is queued,
/// held or not, and says nothing of it once each is recorded.
#[test]
fn decide_says_whether_the_item_carries_it_or_it_waits_and_status_counts_the_wait() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-follow-up");
    own::git_repo(&p);
    open(&p, "first");
    add(&p, "the work");
    claim_the_work(&p);
    raise_about(&p, Some(ItemId(1)), "which way?");
    raise(&p, "which way?");

    let carried = super::decide(&mut p, &Actor::Person, DecisionId(1), Some(1), None, "").unwrap();
    assert_eq!(
        carried.text,
        "D-1 taken: option 1; ready again: I-1; carried out by I-1"
    );
    assert_eq!(carried.json["carried_by"], serde_json::json!(["I-1"]));
    assert_eq!(carried.json["queued"], false);
    let queued = super::decide(&mut p, &Actor::Person, DecisionId(2), Some(0), None, "").unwrap();
    assert_eq!(
        queued.text,
        "D-2 taken: option 0; queued for a follow-up (`ris decision follow-ups`): \
         no seat is running to take it up: `ris up` starts the seats"
    );
    assert_eq!(queued.json["carried_by"], serde_json::json!([]));
    assert_eq!(queued.json["queued"], true);

    // Answered outside its options, a decision about the item is queued
    // too: what follows from an answer of the person's own is not known.
    claim_the_work(&p);
    raise_about(&p, Some(ItemId(1)), "and now?");
    let other = super::decide(
        &mut p,
        &Actor::Person,
        DecisionId(3),
        None,
        Some("neither"),
        "r",
    )
    .unwrap();
    assert_eq!(other.json["queued"], true, "{}", other.json);

    let status = |p: &Project| ris::status::render(p, &p.load().unwrap());
    let waiting = "2 taken decision(s) wait for a follow-up (`ris decision follow-ups`): \
                   no seat is running to take them up: `ris up` starts the seats";
    let out = status(&p);
    assert_eq!(out.json["follow_ups"], 2, "{}", out.json);
    assert!(out.text.contains(waiting), "{}", out.text);

    // Held by a seat, it still waits.
    super::follow(&mut p, &heron(), DecisionId(2)).unwrap();
    assert_eq!(status(&p).json["follow_ups"], 2);

    for d in [2, 3] {
        super::followed(
            &mut p,
            &heron(),
            &crate::DecisionFollowed {
                decision: DecisionId(d),
                items: Vec::new(),
                none: true,
                reason: Some("done".to_owned()),
            },
        )
        .unwrap();
    }
    let out = status(&p);
    assert_eq!(out.json["follow_ups"], 0, "{}", out.json);
    assert!(!out.text.contains("wait for a follow-up"), "{}", out.text);
}

#[test]
fn a_point_names_its_option_by_number() {
    let p = own::project("decision-points");
    let typed = |list: &[&str]| {
        let list: Vec<String> = list.iter().map(|s| (*s).to_owned()).collect();
        points(&p, "pro", &list)
    };
    let read = typed(&["0: bundled, nothing to install", " 1 :fast appends"]).unwrap();
    let read: Vec<(usize, &str)> = read.iter().map(|(n, t)| (*n, t.as_str())).collect();
    assert_eq!(
        read,
        [(0, "bundled, nothing to install"), (1, "fast appends")]
    );
    for bad in ["zero: x", "no option at all"] {
        match typed(&[bad]) {
            Err(CliError::Other(why)) => assert_eq!(
                why,
                "--pro takes \"<option number>: <text>\", as in --pro \"0: cheaper to reverse\""
            ),
            other => panic!("{bad}: expected a refusal in words, got {other:?}"),
        }
    }
}

/// heron's `ris decision raise --substantive` about no item, with
/// `question` and two plain options.
// Mutable by interface: `ris_core::store::Store::append` takes the
// store through `&mut self`, so a command that writes takes its
// project so.
fn raise_typed(p: &mut Project, question: &str) -> Result<Output, CliError> {
    super::raise(
        p,
        &heron(),
        &crate::DecisionRaise {
            wording: crate::DecisionWording {
                question: question.to_owned(),
                options: vec!["It waits".to_owned(), "It goes on".to_owned()],
                recommend: 0,
            },
            about: None,
            substantive: true,
            reason: String::new(),
        },
    )
}

/// The refusals of a raise the log records, each as its seat and the
/// points it was refused for.
fn refusals_recorded(p: &Project) -> Vec<(Actor, Vec<ris_core::standard::Point>)> {
    p.load()
        .unwrap()
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            ris_core::event::Structure::DecisionRefused { by, points } => {
                Some((by.clone(), points.clone()))
            }
            _ => None,
        })
        .collect()
}

/// A substantive decision refused for how it is written is refused as
/// before, and the log then holds the refusal, with each point once, for
/// `ris metrics` to count; one raised as the standard has it leaves no
/// such record.
#[test]
fn a_raise_refused_for_how_it_is_written_is_recorded_and_still_refused() {
    use ris_core::standard::Point;
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-refused");
    open(&p, "measure");
    // Two ids in the question are one point, failed twice over.
    match raise_typed(&mut p, "Does I-7 wait for D-3, as claim_state has it?") {
        Err(CliError::Refused(ris_core::Refusal::NotAsADecisionIsWritten { faults })) => {
            assert_eq!(
                faults.iter().map(|f| f.point).collect::<Vec<_>>(),
                [Point::NoId, Point::NoCodeName]
            );
        }
        Err(other) => panic!("expected the refusal for how it is written, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
    assert_eq!(
        refusals_recorded(&p),
        [(heron(), vec![Point::NoId, Point::NoCodeName])]
    );
    assert!(p.load().unwrap().state.decisions.is_empty());

    raise_typed(&mut p, "Does the merge wait for the person?").unwrap();
    assert_eq!(refusals_recorded(&p).len(), 1);
    let measured = ris::render::metrics::phase(&p.load().unwrap(), ris_core::ids::PhaseId(1)).json;
    assert_eq!(
        measured["decisions_written"]["heron"],
        serde_json::json!({
            "raised": 1,
            "passed_first_reading": 0,
            "case_replaced": 0,
            "refused_at_raising": 1
        })
    );
}

/// wren's `ris decision read D-1`, failing each of `fails` with
/// `finding` where one is given.
// Mutable by interface: `ris_core::store::Store::append` takes the
// store through `&mut self`, so a command that writes takes its
// project so.
fn read_typed(
    p: &mut Project,
    fails: &[ris_core::standard::ReaderPoint],
    finding: Option<&str>,
) -> Result<Output, CliError> {
    super::read(
        p,
        &Actor::Agent(AgentName("wren".to_owned())),
        &crate::DecisionRead {
            decision: DecisionId(1),
            fails: fails.to_vec(),
            finding: finding.map(str::to_owned),
        },
    )
}

/// `ris decision read` records a reading and says what is left to read;
/// a failed one sends the raiser a finding that states the points
/// failed, the auditor's words and what to do next, and the decision is
/// read again once its case is replaced.
#[test]
fn a_reading_is_recorded_and_a_failed_one_is_sent_to_the_raiser() {
    use ris_core::standard::ReaderPoint;
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("decision-read");
    open(&p, "measure");
    raise_typed(&mut p, "Does the merge wait for the person?").unwrap();
    let case = Command::Explain {
        decision: DecisionId(1),
        by: heron(),
        summary: p.text("summary", "Today the merge waits").unwrap(),
        pros: vec![(0, p.text("option.0.pro", "nothing changes").unwrap())],
        cons: vec![(1, p.text("option.1.con", "a merge lands unseen").unwrap())],
        why: p.text("why", "It is what the person knows").unwrap(),
    };
    run(&p, &case);

    let failed = read_typed(
        &mut p,
        &[ReaderPoint::OneThing],
        Some("it asks about the merge and about the review"),
    )
    .unwrap();
    assert_eq!(
        failed.text,
        "D-1 read by wren: failed; M-1 sent to heron as a finding, and it is read again once \
         its case is replaced\n  next: no decision is left to read"
    );
    assert_eq!(
        failed.json,
        serde_json::json!({
            "decision": "D-1", "by": "wren", "failed": ["one_thing"], "finding": "M-1"
        })
    );
    let l = p.load().unwrap();
    assert_eq!(
        l.log_text(l.state.messages[0].at, "body"),
        Some(
            "D-1, as the person will read it, fails the checklist of `ris skill \
             osiris-decide`:\n- It asks one thing.\nit asks about the merge and about the \
             review\nnext: attach its case again with `ris decision explain D-1`, opening with \
             the question and each option restated in plain words; it is read again then"
        )
    );

    // The person's review, as JSON, lists it as failed and gives the
    // phase's figures.
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the review writes as it goes to one.
    let mut nowhere = Vec::new();
    let reviewed = ris::review::run(
        &mut p,
        &Actor::Person,
        "",
        false,
        &mut nowhere,
        Styling::PLAIN,
    )
    .unwrap()
    .json;
    assert_eq!(
        reviewed["decisions_failed"],
        serde_json::json!([{
            "decision": "D-1", "raised_by": "heron", "read_by": "wren", "failed": ["one_thing"]
        }])
    );
    assert_eq!(reviewed["decisions_unread"], serde_json::json!([]));
    assert_eq!(
        reviewed["decisions_written"],
        serde_json::json!({
            "raised": 1,
            "passed_first_reading": 0,
            "case_replaced": 0,
            "refused_at_raising": 0
        })
    );

    // Its case replaced, it is wren's to read again, and passes.
    run(&p, &case);
    assert_eq!(
        ris::standard::to_read_by(&p.load().unwrap(), &AgentName("wren".to_owned())).len(),
        1
    );
    let passed = read_typed(&mut p, &[], None).unwrap();
    assert_eq!(
        passed.text,
        "D-1 read by wren: passed\n  next: no decision is left to read"
    );
    assert_eq!(
        passed.json,
        serde_json::json!({"decision": "D-1", "by": "wren", "failed": []})
    );

    // The review the person walks gives the figures in one line after
    // the phase's state and before the queue, which is empty here once
    // the decision is taken.
    run(
        &p,
        &Command::Decide {
            decision: DecisionId(1),
            by: Actor::Person,
            chosen: ris_core::command::Choice::Option(0),
            rationale: p.text("rationale", "as it is").unwrap(),
        },
    );
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the review writes as it goes to one.
    let mut screen = Vec::new();
    ris::review::run(
        &mut p,
        &Actor::Person,
        "the state",
        true,
        &mut screen,
        Styling::PLAIN,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(screen).unwrap(),
        "the state\n\ndecisions written in P-1: 1 raised by seats, 0 passed the auditor's \
         reading at the first attempt, 1 had the case replaced, 0 refused by ris at raising\n\n"
    );
}
