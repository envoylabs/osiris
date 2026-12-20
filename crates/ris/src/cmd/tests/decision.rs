//! What `ris decision explain` reads of what it is typed, against a
//! real store (`cmd::own`) for the project's policy. Whether a case is
//! accepted (by whom, with a point for every option, while the decision
//! is open) is the core's and is tested there.

use ris::project::{CliError, Project};
use ris::render::Output;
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
    ris::render::show(&p.load().unwrap(), id, &Actor::Person)
        .unwrap()
        .json
}

/// The walk of the queue by `actor` with `typed` as stdin's lines: what
/// it returned, and the screens it wrote.
// Mutable by interface: `ris_core::store::Store::append` takes the
// store through `&mut self`, so the walk, which writes, takes its
// project so.
fn walked(p: &mut Project, actor: &Actor, typed: &str) -> (Result<Output, CliError>, String) {
    // Mutable by interface: `ris::decide::Input` reads a key through
    // `&mut self`, as a reader must to move on.
    let mut input = ris::decide::Lines(typed.as_bytes());
    // Mutable by interface: `std::io::Write` writes through `&mut self`,
    // and the walk writes each screen to one.
    let mut screen = Vec::new();
    let out = ris::decide::walk(p, actor, &mut input, &mut screen);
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
            rationale: String::new(),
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
                none: Some("done".to_owned()),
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
