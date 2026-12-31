//! What `ris decision explain` reads of what it is typed, against a
//! real store (`cmd::own`) for the project's policy. Whether a case is
//! accepted (by whom, with a point for every option, while the decision
//! is open) is the core's and is tested there.

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::fact::Facts;
use ris_core::ids::{Actor, AgentName, DecisionId, ItemId};
use ris_core::primitives::DecisionClass;

use super::points;
use crate::cmd::own::{self, add, open, run, shown};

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
            by: own::seat("heron"),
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

/// The walk of the queue by `actor` with `typed` as stdin's lines: what
/// it returned, and the screens it wrote.
fn walked(p: &Project, actor: &Actor, typed: &str) -> (Result<Output, CliError>, String) {
    let input = ris::decide::Lines(typed.as_bytes());
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the walk writes each screen to one.
    let mut screen = Vec::new();
    let out = ris::decide::walk(p, actor, input, &mut screen, Styling::PLAIN).map(|(said, _)| said);
    (out, String::from_utf8(screen).unwrap())
}

/// `ris decide` with no decision: only the person walks the queue; the
/// queue as JSON is each decision's eli5 document; each screen is the
/// case and then a prompt listing every way to answer; a key that is no
/// answer is read past; each answer is taken at once, so the end of
/// input or `q` keeps what was taken; Enter skips the rationale; `o`
/// takes the person's own answer, an empty one going back to the prompt,
/// and records it as `ris decide D-n --other` does.
#[test]
fn the_person_walks_the_queue_one_decision_at_a_time() {
    let p = own::project("decision-walk");
    open(&p, "decide");
    raise(&p, "Which engine?");
    raise(&p, "Which format?");
    raise(&p, "Which name?");
    run(
        &p,
        &Command::Explain {
            decision: DecisionId(1),
            by: own::seat("heron"),
            summary: p.text("summary", "Where the log lives today").unwrap(),
            pros: vec![(0, p.text("option.0.pro", "nothing to install").unwrap())],
            cons: vec![(1, p.text("option.1.con", "a native build").unwrap())],
            why: p.text("why", "One file to back up").unwrap(),
            facts: Facts::NoneBecause(p.text("no_facts", "it asks a preference").unwrap()),
        },
    );

    match walked(&p, &own::seat("heron"), "0\n\n").0 {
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
    let (out, screen) = walked(&p, &Actor::Person, "x\n7\n1\nnative is fine here\ns\n");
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
    let (out, screen) = walked(&p, &Actor::Person, "q\n");
    assert!(out.unwrap().text.contains("taken: none"));
    assert!(!screen.contains("Which name?"), "{screen}");

    // Enter skips D-2's rationale. For D-3, an empty own answer goes back
    // to the prompt; a typed one is taken with its rationale.
    let (out, screen) = walked(
        &p,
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
        &p,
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

    let (out, _) = walked(&p, &Actor::Person, "");
    assert_eq!(out.unwrap().text, "no open substantive decisions");
    let q = ris::decide::queue_output(&p.load().unwrap()).json;
    assert_eq!(q["queue"], serde_json::json!([]));
}

/// `ris decide D-n` with neither `--choose` nor `--other` is refused,
/// citing `--choose`; with `--choose` and no rationale it is taken with
/// an empty one.
#[test]
fn a_named_decision_needs_an_answer_and_its_rationale_is_optional() {
    let p = own::project("decision-named");
    open(&p, "decide");
    raise(&p, "Which engine?");
    match super::decide(&p, &Actor::Person, DecisionId(1), None, None, "") {
        Err(CliError::Other(why)) => assert!(why.contains("--choose"), "{why}"),
        Err(other) => panic!("expected an answer asked for, got {other:?}"),
        Ok(out) => panic!("expected an answer asked for, got {}", out.text),
    }
    super::decide(&p, &Actor::Person, DecisionId(1), Some(0), None, "").unwrap();
    assert_eq!(shown(&p, "D-1")["rationale"], "");
}

/// A substantive decision raised about an item says it is queued for
/// the person and that the item is set aside, so the seat takes another.
#[test]
fn a_substantive_decision_about_an_item_says_the_item_is_set_aside() {
    let p = own::project("decision-raise");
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
        &p,
        &own::seat("heron"),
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
/// `ris up` is given to take it up. `ris status` counts what is queued,
/// held or not, and says nothing of it once each is recorded.
#[test]
fn decide_says_whether_the_item_carries_it_or_it_waits_and_status_counts_the_wait() {
    let p = own::project("decision-follow-up");
    own::git_repo(&p);
    open(&p, "first");
    add(&p, "the work");
    claim_the_work(&p);
    raise_about(&p, Some(ItemId(1)), "which way?");
    raise(&p, "which way?");

    let carried = super::decide(&p, &Actor::Person, DecisionId(1), Some(1), None, "").unwrap();
    assert_eq!(
        carried.text,
        "D-1 taken: option 1; ready again: I-1; carried out by I-1"
    );
    assert_eq!(carried.json["carried_by"], serde_json::json!(["I-1"]));
    assert_eq!(carried.json["queued"], false);
    let queued = super::decide(&p, &Actor::Person, DecisionId(2), Some(0), None, "").unwrap();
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
        &p,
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
    super::follow(&p, &own::seat("heron"), DecisionId(2)).unwrap();
    assert_eq!(status(&p).json["follow_ups"], 2);

    for d in [2, 3] {
        super::followed(
            &p,
            &own::seat("heron"),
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
        points(&p, ris_core::event::key::Side::Pro, &list)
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

/// heron's `ris decision explain D-1` with the facts as typed.
fn explain_typed(
    p: &Project,
    facts: &[&str],
    unchecked: &[&str],
    no_facts: Option<&str>,
) -> Result<Output, CliError> {
    let owned = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect();
    super::explain(
        p,
        &own::seat("heron"),
        &crate::DecisionExplain {
            decision: DecisionId(1),
            case: crate::DecisionCase {
                summary: "Today the merge waits".to_owned(),
                pros: vec!["0: nothing changes".to_owned()],
                cons: vec!["1: a merge lands unseen".to_owned()],
                reason: "It is what the person knows".to_owned(),
                facts: owned(facts),
                unchecked: owned(unchecked),
                no_facts: no_facts.map(str::to_owned),
            },
        },
    )
}

/// `--fact` and `--unchecked` are read as "<the fact> | <check>": a
/// place is looked up on the branch merges land on, as git holds it
/// and not as the worktree does; a check in none of the forms, or a
/// fact typed without its bar, is refused in words; and the case lists
/// the checked facts first.
#[test]
fn a_fact_is_typed_with_its_check_and_the_place_it_cites_is_looked_up() {
    let p = own::project("decision-facts");
    own::git_repo(&p);
    std::fs::write(p.root.join("notes.txt"), "one\ntwo\n").unwrap();
    own::commit(&p, &["notes.txt"], "two lines");
    // A third line in the worktree, not committed, is not on the branch.
    std::fs::write(p.root.join("notes.txt"), "one\ntwo\nthree\n").unwrap();
    open(&p, "measure");
    raise_typed(&p, "Does the merge wait for the person?").unwrap();

    match own::error(explain_typed(
        &p,
        &["the note says so | notes.txt:3"],
        &[],
        None,
    )) {
        CliError::Refused(ris_core::Refusal::FactNotFound { fact, missing, .. }) => {
            assert_eq!(
                (fact, missing),
                (
                    1,
                    ris_core::fact::Missing::PastEnd {
                        path: "notes.txt".into(),
                        line: 3,
                        lines: 2
                    }
                )
            );
        }
        other => panic!("expected the place refused, got {other:?}"),
    }
    let unread = own::refused(explain_typed(
        &p,
        &["the note says so | the notes"],
        &[],
        None,
    ));
    assert!(unread.contains("is none ris reads"), "{unread}");
    let unbarred = own::refused(explain_typed(&p, &[], &["no bar here"], None));
    assert!(
        unbarred.starts_with("--unchecked takes \"<the fact> | <why not>\""),
        "{unbarred}"
    );

    explain_typed(
        &p,
        &[
            "the note says so | notes.txt:2",
            "the decision asks it | D-1",
        ],
        &["no seat asked | the seats' sessions are not read"],
        None,
    )
    .unwrap();
    let l = p.load().unwrap();
    let case = ris::render::case(&l, &l.state.decisions[&DecisionId(1)]);
    let listed: Vec<(String, bool, String)> = case
        .explanation
        .unwrap()
        .facts
        .into_iter()
        .map(|f| (f.fact, f.checked, f.how))
        .collect();
    assert_eq!(
        listed,
        [
            ("the note says so".into(), true, "notes.txt:2".into()),
            ("the decision asks it".into(), true, "D-1".into()),
            (
                "no seat asked".into(),
                false,
                "the seats' sessions are not read".into()
            ),
        ]
    );
}

/// Where the branch merges land on cannot be worked out (here the
/// project is in no git repository), a fact citing a place fails with
/// that error, and is not refused as citing a file that is not there;
/// a fact that cites no place is not held to the branch.
#[test]
fn a_place_on_a_branch_that_cannot_be_found_fails_with_that_error() {
    let p = own::project("decision-facts-no-branch");
    open(&p, "measure");
    raise_typed(&p, "Does the merge wait for the person?").unwrap();

    match own::error(explain_typed(
        &p,
        &["the note says so | notes.txt:1"],
        &[],
        None,
    )) {
        // git's own words differ with its version and language, so the
        // test holds only that this is not the refusal for a fact.
        CliError::Other(why) => assert!(!why.contains("none ris reads"), "{why}"),
        other => panic!("expected git's error, got {other:?}"),
    }
    explain_typed(&p, &["the decision asks it | D-1"], &[], None).unwrap();
}

#[test]
fn the_lines_of_a_file_count_a_last_line_with_no_newline() {
    assert_eq!(super::lines_in(b""), 0);
    assert_eq!(super::lines_in(b"one\n"), 1);
    assert_eq!(super::lines_in(b"one\ntwo"), 2);
    assert_eq!(super::lines_in(b"\n\n"), 2);
}

/// heron's `ris decision raise --substantive` about no item, with
/// `question` and two plain options.
fn raise_typed(p: &Project, question: &str) -> Result<Output, CliError> {
    super::raise(
        p,
        &own::seat("heron"),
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
    let p = own::project("decision-refused");
    open(&p, "measure");
    // Two ids in the question are one point, failed twice over.
    match raise_typed(&p, "Does I-7 wait for D-3, as claim_state has it?") {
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
        [(own::seat("heron"), vec![Point::NoId, Point::NoCodeName])]
    );
    assert!(p.load().unwrap().state.decisions.is_empty());

    raise_typed(&p, "Does the merge wait for the person?").unwrap();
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
fn read_typed(
    p: &Project,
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
/// failed and the auditor's words, and the decision is
/// read again once its case is replaced.
#[test]
fn a_reading_is_recorded_and_a_failed_one_is_sent_to_the_raiser() {
    use ris_core::standard::ReaderPoint;
    let p = own::project("decision-read");
    open(&p, "measure");
    raise_typed(&p, "Does the merge wait for the person?").unwrap();
    let case = Command::Explain {
        decision: DecisionId(1),
        by: own::seat("heron"),
        summary: p.text("summary", "Today the merge waits").unwrap(),
        pros: vec![(0, p.text("option.0.pro", "nothing changes").unwrap())],
        cons: vec![(1, p.text("option.1.con", "a merge lands unseen").unwrap())],
        why: p.text("why", "It is what the person knows").unwrap(),
        facts: Facts::NoneBecause(p.text("no_facts", "it asks a preference").unwrap()),
    };
    run(&p, &case);

    let failed = read_typed(
        &p,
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
             review"
        )
    );

    // The person's review, as JSON, lists it as failed and gives the
    // phase's figures.
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the review writes as it goes to one.
    let mut nowhere = Vec::new();
    let reviewed = ris::review::run(&p, &Actor::Person, "", false, &mut nowhere, Styling::PLAIN)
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
    let passed = read_typed(&p, &[], None).unwrap();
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
        &p,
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

/// The walk takes one decision after another, and reads the log before
/// each: every screen after a decision is taken is read by a process
/// that has appended. Where a newer ris writes after the first is taken,
/// the walk stops at the second citing the first, and is not handed over
/// to be walked from its start.
#[test]
fn the_walk_carries_each_decision_it_took_to_the_next_screen() {
    let p = own::project("decision-walk-appended");
    open(&p, "decide");
    raise(&p, "Which engine?");
    raise(&p, "Which format?");
    // The last event of the write that takes a decision about no item.
    own::newer_writes_after(&p, "follow_up_queued");
    let (stopped, screen) = walked(&p, &Actor::Person, "0\n\n0\n\n");
    own::stopped_having_appended(stopped, &["decision_taken", "follow_up_queued"]);
    assert!(screen.contains("D-1 taken: option 0"), "{screen}");
    assert!(!screen.contains("Which format?"), "{screen}");
}
