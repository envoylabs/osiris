//! What `ris leap` gives back, against a project of the test's own
//! (`cmd::own`) with a real store and a git repository: a leap is the
//! person's; it draws places in tracked source and records the draw;
//! each place's orientation names the item that last changed it and the
//! spot checks that drew it; an answer becomes an item, in the backlog
//! or the phase as a spot check's finding does, and only then shows what
//! the spot checks found at the place. The window on the work records
//! an answer a page asks for by the same functions, called here as the
//! window calls them, with no window.

use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::refusal::Refusal;
use serde_json::{Value, json};

use ris_core::event::Structure;

use super::{Form, answer, form, leap, nothing_wrong};
use crate::cmd::own::{self, add, merged, open, seat};

/// `ris leap --list`: a leap drawn and printed.
fn draw(
    p: &ris::project::Project,
    actor: &Actor,
    count: Option<usize>,
) -> Result<ris::render::Output, ris::project::CliError> {
    leap(p, actor, count, Form::Printed)
}

/// A leap is shown in the window only where the person runs it at a
/// terminal, in a ris built with a window, and asks for neither the
/// list nor JSON.
#[test]
fn a_leap_is_shown_in_the_window_only_to_the_person_at_a_terminal() {
    let person = Actor::Person;
    assert_eq!(form(&person, false, false, true, true), Form::Window);
    // No window in this ris, the list or JSON asked for, or output that
    // a program reads: printed.
    assert_eq!(form(&person, false, false, true, false), Form::Printed);
    assert_eq!(form(&person, false, true, true, true), Form::Printed);
    assert_eq!(form(&person, true, false, true, true), Form::Printed);
    assert_eq!(form(&person, false, false, false, true), Form::Printed);
    assert_eq!(
        form(&seat("heron"), false, false, true, true),
        Form::Printed
    );
}

/// The refusal a command failed with; panics on any other failure.
fn refusal(result: Result<ris::render::Output, ris::project::CliError>) -> Refusal {
    match own::error(result) {
        ris::project::CliError::Refused(r) => r,
        other => panic!("not a refusal: {other}"),
    }
}

/// A project of the test's own, named `name`, in a git repository,
/// with a lead and an auditor, its phase P-1 open and I-1 merged: two
/// functions in `tracked.rs`. The project, and I-1's commit.
fn delivered(name: &str) -> (ris::project::Project, String) {
    let p = own::seated(
        &own::project(name),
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
    (p, commit)
}

/// The Leap document the window's reader builds first for the project
/// `p` as `l` has it, at time 5: the path the window takes.
fn built(
    p: &ris::project::Project,
    l: &std::sync::Arc<ris::project::Loaded>,
) -> ris::schema::LeapView {
    use ris::log_follower::Build;
    ris::leap_view::Reader::new().build(p, l, 5).1.unwrap()
}

/// The window's Leap document is the latest leap of the open phase,
/// read back from the log and the repository: what `ris leap` gave when
/// it drew it, with the colours of its code, and read at the commit it
/// was drawn at whatever is committed since.
#[test]
fn the_window_s_document_is_the_latest_leap_read_back() {
    let (p, _) = delivered("leap-read-back");
    let document = |p: &ris::project::Project| built(p, &std::sync::Arc::new(p.load().unwrap()));
    let none = document(&p);
    assert!(none.leap.is_none() && none.shown.is_empty());
    assert_eq!(
        none.line,
        "no leap has been drawn in P-1: `ris leap` draws one and shows it here"
    );

    draw(&p, &Actor::Person, Some(1)).unwrap();
    let latest = draw(&p, &Actor::Person, Some(2)).unwrap();
    let doc = document(&p);
    assert_eq!(serde_json::to_value(&doc.leap).unwrap(), latest.json);
    assert_eq!(doc.shown.len(), 2);
    // Each place's first line opens with `fn`, coloured as a keyword.
    let colours = serde_json::to_value(&doc.colours).unwrap();
    for place in latest.json["places"].as_array().unwrap() {
        let first = place["start"].to_string();
        assert_eq!(
            colours["tracked.rs"]["new"][&first][0],
            json!([0, 2, "keyword"]),
            "{colours}"
        );
        assert_eq!(colours["tracked.rs"]["old"], json!({}));
    }

    // The functions move down a line in a later commit: the leap is
    // still read at the commit it was drawn at.
    std::fs::write(
        p.root.join("tracked.rs"),
        "// moved\nfn one() {\n    1\n}\nfn two() {}\n",
    )
    .unwrap();
    own::commit(&p, &["tracked.rs"], "chore: move them");
    assert_eq!(
        serde_json::to_value(&document(&p).leap).unwrap(),
        latest.json
    );
}

/// The window's reader reads a leap back from the repository once: a
/// later event that changes nothing the document shows gives the
/// document it read, at the new time, with no repository to read.
#[test]
fn the_window_s_reader_reads_a_leap_back_only_when_what_it_shows_changes() {
    use ris::log_follower::Build;
    let (p, _) = delivered("leap-read-once");
    draw(&p, &Actor::Person, Some(2)).unwrap();
    let (reader, first) =
        ris::leap_view::Reader::new().build(&p, &std::sync::Arc::new(p.load().unwrap()), 5);
    let first = first.unwrap();
    assert_eq!(first.built_at, 5);

    add(&p, "something else");
    std::fs::rename(p.root.join(".git"), p.root.join("git-gone")).unwrap();
    let l = std::sync::Arc::new(p.load().unwrap());
    let (_, second) = reader.build(&p, &l, 9);
    let second = second.unwrap();
    assert_eq!(second.built_at, 9);
    assert_eq!(
        serde_json::to_value(&second.leap).unwrap(),
        serde_json::to_value(&first.leap).unwrap()
    );
    // A reader that has read nothing has the repository to read, and
    // says why it cannot.
    assert!(ris::leap_view::Reader::new().build(&p, &l, 9).1.is_err());
}

#[test]
fn a_leap_orients_the_person_and_takes_what_is_wrong_as_an_item() {
    let (p, commit) = delivered("leap");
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
    assert_eq!(totals.answered, 2);
}

/// The answer the window gives a page that sent `asked`, acting as the
/// person in `p` (`cmd::ui::act`, which is what a window calls).
fn window(p: &ris::project::Project, asked: &Value) -> Value {
    let answer = crate::cmd::ui::act(&p.root, &Actor::Person, &asked.to_string());
    serde_json::from_str(&answer).expect("the answer is JSON")
}

/// A page's answer at a place of a leap is recorded by the window as
/// the command records it, and answered in the command's words: that
/// nothing is wrong is recorded for the place and adds no item; a line
/// of what is wrong adds the item, which the log holds as the leap's
/// finding at that place, in the backlog or about the phase item named.
/// The Leap view's document then says each at its place, and the
/// phase's leaps count the places answered and the items.
#[test]
fn the_window_records_an_answer_at_a_place_as_the_command_does() {
    let (p, _) = delivered("leap-by-window");
    let leap = draw(&p, &Actor::Person, None).unwrap().json;
    let number = leap["draw"].as_u64().unwrap();
    let items = p.load().unwrap().state.items.size();

    let said = window(
        &p,
        &json!({"act": "leap_nothing_wrong", "draw": number, "place": 2}),
    );
    assert_eq!(
        said,
        json!({"ok": true, "said": format!(
            "recorded that nothing is wrong at place 2 of leap {number}\n\
             no spot check has drawn this place"
        )})
    );
    let l = p.load().unwrap();
    assert_eq!(l.state.items.size(), items);
    assert_eq!(
        l.log.last().unwrap().structure,
        Structure::LeapNothingWrong {
            phase: PhaseId(1),
            draw: number,
            place: 2,
        }
    );

    let wrong = |place: usize, about: Value, line: &str| json!({"act": "leap_answer", "draw": number, "place": place, "about": about, "wrong": line});
    assert_eq!(
        window(&p, &wrong(1, Value::Null, "it reads badly")),
        json!({"ok": true, "said": "added I-2 to backlog\nno spot check has drawn this place"})
    );
    let l = p.load().unwrap();
    assert_eq!(
        l.log.last().unwrap().structure,
        Structure::LeapFinding {
            phase: PhaseId(1),
            draw: number,
            place: 1,
            item: ItemId(2),
            about: None,
        }
    );
    assert_eq!(
        l.text(l.state.items[&ItemId(2)].at, "goal"),
        "it reads badly"
    );
    assert_eq!(
        window(&p, &wrong(1, json!("I-1"), "and it is wrong"))["said"],
        "added I-3 to P-1, about I-1\nno spot check has drawn this place"
    );

    let l = std::sync::Arc::new(p.load().unwrap());
    let doc = built(&p, &l);
    assert_eq!(
        doc.shown[0].answered,
        [
            "you said what is wrong here: I-2 it reads badly",
            "you said what is wrong here: I-3 and it is wrong",
            "no spot check has drawn this place",
        ]
    );
    assert_eq!(
        doc.shown[1].answered,
        [
            "you said nothing is wrong here",
            "no spot check has drawn this place",
        ]
    );
    let totals = ris::leap::totals(&l, PhaseId(1));
    assert_eq!((totals.answered, totals.items), (2, 2));
}

/// The window refuses an answer the command refuses, in the command's
/// words, and records nothing: at a place the leap does not have, and
/// for a leap that is none of the open phase's.
#[test]
fn the_window_refuses_an_answer_at_a_place_the_leap_does_not_have() {
    let (p, _) = delivered("leap-by-window-refused");
    let person = Actor::Person;
    let number = draw(&p, &person, None).unwrap().json["draw"]
        .as_u64()
        .unwrap();
    let before = p.load().unwrap().log.len();
    for (leap, place) in [(number, 3), (number, 0), (number + 40, 1)] {
        let words = own::error(nothing_wrong(&p, &person, leap, place)).to_string();
        assert_eq!(
            window(
                &p,
                &json!({"act": "leap_nothing_wrong", "draw": leap, "place": place})
            ),
            json!({"ok": false, "said": words}),
            "{leap} {place}"
        );
        let words = own::error(answer(&p, &person, leap, place, None, "wrong")).to_string();
        assert_eq!(
            window(
                &p,
                &json!({
                    "act": "leap_answer", "draw": leap, "place": place,
                    "about": null, "wrong": "wrong"
                })
            ),
            json!({"ok": false, "said": words}),
            "{leap} {place}"
        );
    }
    assert_eq!(
        own::refused(nothing_wrong(&p, &person, number, 3)),
        "choose a numbered place in the leap"
    );
    assert_eq!(
        refusal(nothing_wrong(&p, &seat("heron"), number, 1)),
        Refusal::LeapIsForThePerson
    );
    assert_eq!(p.load().unwrap().log.len(), before);
}
