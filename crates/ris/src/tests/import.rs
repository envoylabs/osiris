//! What `ris import` plans from a file, on logs the test writes: the
//! commands it would run, in order, or every problem in the file, with
//! nothing planned. That the plan is written whole or not at all, and
//! only by the person, is `cmd::log::import`'s, tested in
//! `cmd/tests/log.rs`.

use itertools::Itertools;
use ris_core::command::{Choice, Command, Rework, Tag};
use ris_core::ids::{Actor, CheckId, DecisionId, ItemId};
use ris_core::primitives::MessageKind;
use ris_core::text::Policy;

use super::{Plan, Recorded, plan};
use crate::config::ChecksConfig;
use crate::project::Loaded;
use crate::written::{add, after, agent, claim, done, loaded, merge, open, retire, seat, text};

/// A file of two items, the second depending on the first by its key,
/// and three decisions: one taken by an option, one taken by an answer
/// outside its options, and one open with a recommendation.
const GOOD: &str = include_str!("backlog.toml");

/// A project's declared checks: `build` and `test`.
fn build_and_test() -> ChecksConfig {
    ChecksConfig::parse("[checks.build]\ncommand = \"true\"\n\n[checks.test]\ncommand = \"true\"\n")
        .unwrap()
}

/// What `source` plans against `l`, with `build` and `test` declared and
/// a policy with an empty denylist.
fn planned(source: &str, l: &Loaded) -> Result<Plan, Vec<String>> {
    plan(
        source,
        &l.state,
        &Recorded::from(l),
        &build_and_test(),
        &Policy::default(),
    )
}

/// The problems `source` is refused with against `l`.
fn problems(source: &str, l: &Loaded) -> Vec<String> {
    planned(source, l)
        .err()
        .expect("the file is refused with its problems")
}

/// The checks of each item a plan adds, by name.
fn checks_of(p: &Plan) -> Vec<Vec<String>> {
    p.commands
        .iter()
        .filter_map(|c| match c {
            Command::ItemAdd { checks, .. } => {
                Some(checks.iter().map(|CheckId(c)| c.clone()).collect())
            }
            _ => None,
        })
        .collect()
}

/// The items are added first, in order, a dependency by key resolved to
/// the item it names; then each decision is raised as the person's
/// substantive one, and taken by the person where the file answers it,
/// by its option or by its answer outside them. The open question is
/// raised with its recommendation and not taken.
#[test]
fn a_file_plans_its_items_then_its_decisions_each_the_person_s() {
    let l = loaded([open("import")]);
    let p = planned(GOOD, &l).unwrap_or_else(|problems| panic!("{problems:?}"));
    assert_eq!((p.items, p.decisions, p.open), (2, 3, 1));
    assert_eq!(p.commands.len(), 7, "two adds, three raises, two answers");
    match &p.commands[1] {
        Command::ItemAdd {
            goal, depends_on, ..
        } => {
            assert_eq!(goal.as_str(), "A cli over the store");
            assert_eq!(depends_on, &[ItemId(1)]);
        }
        _ => panic!("the second command adds the second item"),
    }
    let raised: Vec<(usize, &Actor)> = p
        .commands
        .iter()
        .filter_map(|c| match c {
            Command::DecisionRaise {
                recommended, by, ..
            } => Some((*recommended, by)),
            _ => None,
        })
        .collect();
    assert_eq!(
        raised,
        [
            (0, &Actor::Person),
            (0, &Actor::Person),
            (1, &Actor::Person)
        ]
    );
    let answered: Vec<(DecisionId, &Actor, String)> = p
        .commands
        .iter()
        .filter_map(|c| match c {
            Command::Decide {
                decision,
                by,
                chosen,
                ..
            } => Some((
                *decision,
                by,
                match chosen {
                    Choice::Option(n) => format!("option {n}"),
                    Choice::Other(t) => t.as_str().to_owned(),
                },
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        answered,
        [
            (DecisionId(1), &Actor::Person, "option 0".to_owned()),
            (
                DecisionId(2),
                &Actor::Person,
                "later, with leases".to_owned()
            ),
        ],
        "D-3, open, is not taken"
    );
}

/// An item that names no checks is held to every declared check, one
/// that names some to those, and one that names an empty list to none.
#[test]
fn an_item_naming_no_checks_gets_every_declared_check_and_an_empty_list_none() {
    let l = loaded([open("defaults")]);
    let p = planned(
        "[[item]]\ngoal = \"all of them\"\n\n[[item]]\ngoal = \"one\"\nchecks = [\"test\"]\n\n\
         [[item]]\ngoal = \"none, done on evidence\"\nchecks = []\n",
        &l,
    )
    .unwrap_or_else(|problems| panic!("{problems:?}"));
    assert_eq!(
        checks_of(&p),
        [
            vec!["build".to_owned(), "test".to_owned()],
            vec!["test".to_owned()],
            vec![]
        ]
    );
}

/// The same file planned again, after it was written, is refused whole:
/// each entry names what it repeats. A goal differing only in case,
/// spacing and a full stop still counts as the same.
#[test]
fn a_file_already_recorded_is_refused_naming_what_each_entry_repeats() {
    let before = loaded([open("import")]);
    let written = planned(GOOD, &before).unwrap_or_else(|problems| panic!("{problems:?}"));
    let l = after(before, written.commands);
    let again = GOOD.replace("goal = \"A store\"", "goal = \"a   STORE.\"");
    let found = problems(&again, &l);
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(
        found
            .iter()
            .any(|p| p.starts_with("item 1: the same goal as I-1")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|p| p.starts_with("decision 3: the same question as D-3")),
        "{found:?}"
    );
}

/// One bad entry anywhere: every problem in the file is named, by entry,
/// and the text that caused one is not echoed.
#[test]
fn every_problem_in_a_file_is_named_and_its_text_is_not_echoed() {
    // The canary is assembled at runtime: the exit scan has no
    // exceptions.
    let canary = ["/Us", "ers/someone/x.rs"].concat();
    let found = problems(
        &format!(
            "[[item]]\ngoal = \"fine\"\n\n[[item]]\ngoal = \"see {canary}\"\n\n\
             [[item]]\ngoal = \"ok\"\nchecks = [\"nope\"]\ndepends = [\"missing\"]\n"
        ),
        &loaded([open("import")]),
    );
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found
            .iter()
            .any(|p| p.starts_with("item 2") && p.contains("absolute path")),
        "{found:?}"
    );
    assert!(found.iter().any(|p| p.contains("`nope`")), "{found:?}");
    assert!(found.iter().any(|p| p.contains("`missing`")), "{found:?}");
    assert!(
        found.iter().all(|p| !p.contains(&canary[..10])),
        "{found:?}"
    );
}

/// An open question needs a recommendation in range, and a decision is
/// answered by an option or outside them, not both.
#[test]
fn an_open_question_needs_a_recommendation_and_cannot_be_half_answered() {
    let found = problems(
        r#"
[[decision]]
question = "No recommendation"
options = ["a", "b"]
rationale = "open"

[[decision]]
question = "Both answers"
options = ["a", "b"]
answer = 0
other = "c"
rationale = "x"

[[decision]]
question = "Recommendation out of range"
options = ["a", "b"]
recommend = 2
rationale = "open"
"#,
        &loaded([open("import")]),
    );
    assert_eq!(found.len(), 3, "{found:?}");
    let says = |entry: &str, words: &str| {
        found
            .iter()
            .any(|p| p.starts_with(entry) && p.contains(words))
    };
    assert!(says("decision 1", "needs `recommend`"), "{found:?}");
    assert!(says("decision 2", "not both"), "{found:?}");
    assert!(says("decision 3", "recommend 2"), "{found:?}");
}

/// A log whose I-1 has merged and has a finding about it, M-1, and whose
/// I-2 is retired.
fn merged_with_a_finding_and_a_retired_item() -> Loaded {
    loaded([
        open("import"),
        add("the merged work", Tag::Open),
        add("the work given up", Tag::Open),
        claim(1, "heron"),
        done(1, "heron"),
        merge(1),
        Command::MessageSend {
            from: agent("wren"),
            to: seat("heron"),
            kind: MessageKind::Finding,
            about: Some(ItemId(1)),
            body: text("a fault in the merged work"),
        },
        retire(2, "given up"),
    ])
}

/// What each item a plan adds says of the merged work it corrects.
fn reworks_of(p: &Plan) -> Vec<Rework> {
    p.commands
        .iter()
        .filter_map(|c| match c {
            Command::ItemAdd { reworks, .. } => Some(*reworks),
            _ => None,
        })
        .collect()
}

/// What the core would refuse when the file is written is a problem of
/// the file, found by the plan: an item whose goal names a finding about
/// merged work says whether it corrects that work, by a key of the file
/// the problem names, and is planned once it says either. The item
/// before it in the file is planned with it or not at all.
#[test]
fn an_item_naming_a_finding_about_merged_work_says_whether_it_corrects_it() {
    let l = merged_with_a_finding_and_a_retired_item();
    let file = |said: &str| {
        format!("[[item]]\ngoal = \"first\"\n\n[[item]]\ngoal = \"Fix what M-1 found\"\n{said}")
    };
    let found = problems(&file(""), &l);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("item 2: ")
            && found[0].contains("M-1, a finding about I-1")
            && found[0].contains("`reworks = \"I-1\"`")
            && found[0].contains("`no_rework = true`")
            && !found[0].contains("--"),
        "{found:?}"
    );
    let planned_as = |said: &str| {
        reworks_of(&planned(&file(said), &l).unwrap_or_else(|problems| panic!("{problems:?}")))
    };
    assert_eq!(
        planned_as("reworks = \"I-1\"\n"),
        [Rework::Unstated, Rework::Of(ItemId(1))]
    );
    assert_eq!(
        planned_as("no_rework = true\n"),
        [Rework::Unstated, Rework::Disclaimed]
    );
}

/// The two keys are held to what they can say: one or the other, an item
/// that exists, and, by the core, one that has merged. So is a
/// dependency on a retired item, which the core refuses.
#[test]
fn the_rework_keys_and_a_retired_dependency_are_refused_by_the_plan() {
    let l = merged_with_a_finding_and_a_retired_item();
    let problem_of = |keys: &str| {
        let found = problems(&format!("[[item]]\ngoal = \"work\"\n{keys}"), &l);
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].clone()
    };
    let both = problem_of("reworks = \"I-1\"\nno_rework = true\n");
    assert!(both.starts_with("item 1: give `reworks` or"), "{both}");
    let unknown = problem_of("reworks = \"I-9\"\n");
    assert!(
        unknown.contains("`I-9`, which is not an existing"),
        "{unknown}"
    );
    let unmerged = problem_of("reworks = \"I-2\"\n");
    assert!(
        unmerged.contains("I-2 has not merged") && unmerged.ends_with("leave out `reworks`"),
        "{unmerged}"
    );
    let retired = problem_of("depends = [\"I-2\"]\n");
    assert!(
        retired.contains("I-2 is retired") && retired.ends_with("leave I-2 out of `depends`"),
        "{retired}"
    );
}

/// The first TOML example in `text`: what lies between its opening
/// fence and the fence that closes it.
fn toml_example(text: &str) -> &str {
    let (_, from) = text
        .split_once("```toml\n")
        .expect("the text has a TOML example");
    let (example, _) = from.split_once("```").expect("the example is closed");
    example
}

/// The example at the head of `import.rs`, as its doc comment shows it.
fn module_head_example() -> String {
    let head = include_str!("../import.rs")
        .lines()
        .filter_map(|l| l.strip_prefix("//!"))
        .map(|l| l.strip_prefix(' ').unwrap_or(l))
        .join("\n");
    toml_example(&head).to_owned()
}

/// A log where the ids the examples name stand as they say: I-2 has
/// merged, for `reworks`, and I-3 exists, for `depends`.
fn the_ids_the_examples_name() -> Loaded {
    loaded([
        open("import"),
        add("one", Tag::Open),
        add("two", Tag::Open),
        add("three", Tag::Open),
        claim(2, "heron"),
        done(2, "heron"),
        merge(2),
    ])
}

/// The import file example of the onboarding skill and the one at the
/// head of the module each plan as written, as a seat would copy them:
/// they show `reworks` and `no_rework`, which exclude each other, as
/// one key and its alternative, never as two keys of one item.
#[test]
fn the_skill_s_example_and_the_module_s_plan_as_written() {
    let l = the_ids_the_examples_name();
    let skill = crate::skills::named("osiris-onboard")
        .expect("the onboarding skill")
        .text;
    for (place, example) in [
        ("the onboarding skill", toml_example(skill).to_owned()),
        ("the head of import.rs", module_head_example()),
    ] {
        let p = planned(&example, &l).unwrap_or_else(|found| panic!("{place}: {found:?}"));
        assert_eq!(reworks_of(&p)[0], Rework::Of(ItemId(2)), "{place}");
    }
}
