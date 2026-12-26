//! What `ris leap` gives back, against a project of the test's own
//! (`cmd::own`) with a real store and a git repository: a leap is the
//! person's; it draws places in tracked source and records the draw;
//! each place's orientation names the item that last changed it and the
//! spot checks that drew it; an answer becomes an item, in the backlog
//! or the phase as a spot check's finding does, and only then shows what
//! the spot checks found at the place.

use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::refusal::Refusal;
use serde_json::{Value, json};

use super::{answer, draw};
use crate::cmd::own::{self, add, merged, open, seat};

/// The refusal a command failed with; panics on any other failure.
fn refusal(result: Result<ris::render::Output, ris::project::CliError>) -> Refusal {
    match own::error(result) {
        ris::project::CliError::Refused(r) => r,
        other => panic!("not a refusal: {other}"),
    }
}

#[test]
fn a_leap_orients_the_person_and_takes_what_is_wrong_as_an_item() {
    let p = own::seated(
        &own::project("leap"),
        "[agents.heron]\nrole = \"lead\"\n[agents.wren]\nrole = \"auditor\"\n",
    );
    own::git_repo(&p);
    open(&p, "sample");
    add(&p, "delivered the functions");
    std::fs::write(
        p.root.join("tracked.rs"),
        "fn one() {\n    1\n}\nfn two() {}\n",
    )
    .unwrap();
    let commit = own::commit(
        &p,
        &["tracked.rs"],
        "feat: delivered\n\nItem: I-1\nAgent: heron",
    );
    merged(&p, 1, &commit);
    let person = Actor::Person;

    assert_eq!(
        refusal(draw(&p, &seat("heron"), None)),
        Refusal::LeapIsForThePerson
    );

    // A spot check draws both functions and finds fault with its first.
    let pick = crate::cmd::audit::pick(&p, &seat("wren")).unwrap().json;
    let spotted = pick["places"][0]["function"].as_str().unwrap().to_owned();
    let number = pick["pick"].as_u64().unwrap();
    crate::cmd::audit::finding(&p, &seat("wren"), number, 1, None, "name it plainly").unwrap();

    let one = draw(&p, &person, Some(1)).unwrap();
    let places = one.json["places"].as_array().unwrap();
    assert_eq!(places.len(), 1, "{}", one.json);
    let place = &places[0];
    assert_eq!(place["place"], 1);
    assert_eq!(place["path"], "tracked.rs");
    assert_eq!(
        place["last_changed"],
        json!({
            "commit": commit,
            "item": "I-1",
            "goal": "delivered the functions",
            "phase": "P-1",
        })
    );
    assert_eq!(place["spot_picks"], json!([number]));
    let code = match place["function"].as_str().unwrap() {
        "one" => "fn one() {\n    1\n}\n",
        _ => "fn two() {}\n",
    };
    assert_eq!(place["code"], code);
    let leap = one.json["draw"].as_u64().unwrap();
    assert!(
        one.text.starts_with(&format!(
            "leap {leap} of P-1 at {commit}: 1 place(s)\n  say what is wrong at one: \
             ris leap --answer \"what is wrong\" --draw {leap} --place N [--about I-n]\n"
        )),
        "{}",
        one.text
    );
    assert!(
        one.text.contains(&format!(
            "   last changed by I-1 in P-1, at commit {commit}: delivered the functions\n"
        )),
        "{}",
        one.text
    );

    // With no count, the spot check's: both functions, though the spot
    // check drew them, since a leap may land where one has read.
    let all = draw(&p, &person, None).unwrap().json;
    let both = all["places"].as_array().unwrap();
    assert_eq!(both.len(), 2, "{all}");
    let at = |name: &str| {
        both.iter()
            .position(|p| p["function"] == name)
            .map(|n| n + 1)
            .unwrap()
    };
    let leap = all["draw"].as_u64().unwrap();

    assert_eq!(
        refusal(answer(&p, &seat("heron"), leap, 1, None, "wrong")),
        Refusal::LeapIsForThePerson
    );
    assert_eq!(
        refusal(answer(&p, &person, number, 1, None, "wrong")),
        Refusal::NotALeap(number)
    );
    assert_eq!(
        own::refused(answer(&p, &person, leap, 3, None, "wrong")),
        "choose a numbered place in the leap"
    );

    let other = if spotted == "one" { "two" } else { "one" };
    let found = answer(&p, &person, leap, at(&spotted), None, "it reads badly").unwrap();
    assert_eq!(
        found.text,
        format!(
            "added I-3 to backlog\nspot check {number} by wren has not finished reading, \
             and has found so far:\n  I-2 name it plainly"
        )
    );
    // Once the spot check's review is recorded, it has finished reading,
    // and a place it found nothing at is said to be so.
    crate::cmd::audit::review(
        &p,
        &seat("wren"),
        ris_core::primitives::ReviewKind::SpotCheck,
        &[],
    )
    .unwrap();
    let nothing = answer(&p, &person, leap, at(other), Some(ItemId(1)), "it is wrong").unwrap();
    assert_eq!(
        nothing.text,
        format!("added I-4 to P-1, about I-1\nspot check {number} by wren found nothing here")
    );
    let item = |id: u32| {
        let i = p.load().unwrap().state.items[&ItemId(id)].clone();
        (i.phase, i.reworks)
    };
    assert_eq!(item(3), (None, None));
    assert_eq!(item(4), (Some(PhaseId(1)), Some(ItemId(1))));
    assert_eq!(
        [
            &nothing.json["item"],
            &nothing.json["phase"],
            &nothing.json["spot"][0]["found"]
        ],
        [&Value::from("I-4"), &Value::from("P-1"), &json!([])]
    );

    let totals = ris::leap::totals(&p.load().unwrap(), PhaseId(1));
    assert_eq!((totals.draws, totals.places, totals.items), (2, 3, 2));
}
