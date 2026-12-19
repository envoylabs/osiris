//! The style sheet of the states' colours, read: each state of an item
//! has a colour no other has, and no page states a state's colour beside
//! the sheet.

use std::collections::BTreeMap;
use std::path::Path;

use itertools::Itertools;

use super::*;

/// The states a page draws an item in: the words `super::shown_state`
/// gives, less `superseded` and `retired`, whose items no page lists
/// (`render::progress::progress` and `render::backlog::backlog` leave
/// them out).
const ITEM_STATES: [&str; 6] = ["ready", "waiting", "claimed", "done", "merged", "blocked"];

/// Each value a style sheet names, by its name: `--name: value;`.
fn named(css: &str) -> BTreeMap<&str, &str> {
    css.split("--")
        .skip(1)
        .filter_map(|rest| {
            let (name, after) = rest.split_once(':')?;
            let (value, _) = after.split_once(';')?;
            let is_a_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            is_a_name.then_some((name, value.trim()))
        })
        .collect()
}

/// The colour `sheet` states for `state`, as written: a value, or the
/// name of one.
fn stated<'a>(sheet: &'a str, state: &str) -> &'a str {
    let rule = format!(".state.{state} {{");
    sheet
        .lines()
        .find_map(|line| line.trim().strip_prefix(rule.as_str()))
        .and_then(|rest| rest.split_once("color:"))
        .and_then(|(_, rest)| rest.split_once(';'))
        .map(|(value, _)| value.trim())
        .unwrap_or_else(|| panic!("no colour is stated for {state}"))
}

/// The colour `sheet` gives `state` in a page whose own style is
/// `page`: where the sheet names a value, the value named, in lower
/// case, so one colour written two ways is one colour.
fn colour(sheet: &str, page: &str, state: &str) -> String {
    let written = stated(sheet, state);
    let name = written
        .strip_prefix("var(--")
        .and_then(|rest| rest.strip_suffix(')'));
    match name {
        None => written.to_lowercase(),
        Some(name) => named(sheet)
            .get(name)
            .or(named(page).get(name))
            .unwrap_or_else(|| panic!("{state} is given --{name}, which nothing names"))
            .to_lowercase(),
    }
}

/// The states among `states` that `sheet` gives a colour another of
/// them has, in a page whose own style is `page`.
fn sharing(sheet: &str, page: &str, states: &[&str]) -> Vec<String> {
    states
        .iter()
        .map(|state| (colour(sheet, page, state), *state))
        .into_group_map()
        .into_values()
        .filter(|of_one_colour| of_one_colour.len() > 1)
        .map(|of_one_colour| of_one_colour.join(" and "))
        .sorted()
        .collect()
}

/// An item that is done and not merged is told from a ready one, a
/// claimed one and a merged one by its colour, as every state of an
/// item is told from every other.
#[test]
fn no_two_states_of_an_item_share_a_colour() {
    let shared = sharing(STATES, super::super::progress::PAGE, &ITEM_STATES);
    assert!(shared.is_empty(), "one colour for {shared:?}");
}

/// The reading the test above rests on finds two states of one colour,
/// whether the colour is written out or named, and in either case of
/// letters.
#[test]
fn two_states_of_one_colour_are_found() {
    let page = ":root { --text: #CDD6FF; --risk: #ffb300; }";
    let sheet = "  :root { --done: #cdd6ff; }\n\
                 \x20 .state.ready { color: var(--text); }\n\
                 \x20 .state.done { color: var(--done); }\n\
                 \x20 .state.waiting { color: var(--risk); }\n\
                 \x20 .state.claimed { color: #FFB300; }\n\
                 \x20 .state.merged { color: #39ff88; }\n";
    assert_eq!(
        sharing(
            sheet,
            page,
            &["ready", "done", "waiting", "claimed", "merged"]
        ),
        ["ready and done", "waiting and claimed"]
    );
}

/// A state's colour is stated in the sheet and nowhere else: no page of
/// the window has a rule of its own for a state's element.
#[test]
fn no_page_states_a_state_s_colour_itself() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let pages: Vec<_> = std::fs::read_dir(&assets)
        .expect("the pages' directory is read")
        .map(|entry| entry.expect("an entry is read").path())
        .filter(|path| path.extension().is_some_and(|e| e == "html"))
        .sorted()
        .collect();
    assert!(pages.len() >= 6, "the pages are found: {pages:?}");
    let stating: Vec<_> = pages
        .iter()
        .filter(|path| {
            std::fs::read_to_string(path)
                .expect("a page is read")
                .contains(".state.")
        })
        .filter_map(|path| path.file_name())
        .collect();
    assert!(
        stating.is_empty(),
        "a state's colour is stated in {stating:?}"
    );
}
