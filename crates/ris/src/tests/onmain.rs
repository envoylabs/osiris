//! Which kind of merge on the server put a phase's work on the main
//! line, decided from what git was read to say, given here as plain
//! values: the commits of the main line's history and whether each holds
//! the branch's tip, the cherry-marked commits of each side, and the
//! patch id of each change.

use super::*;

/// A commit named `name`, as long as git's names are, so that what is
/// said of it is cut to twelve.
fn c(name: &str) -> String {
    format!("{name:0<40}")
}

fn on(first: &str, last: &str, how: How) -> OnMain {
    OnMain {
        first: c(first),
        last: c(last),
        how,
    }
}

fn holding(chain: &[(&str, bool)]) -> Vec<(String, bool)> {
    chain
        .iter()
        .map(|(name, holds)| (c(name), *holds))
        .collect()
}

#[test]
fn a_tip_the_main_line_brought_in_by_a_merge_is_found_at_that_merge() {
    // The merge on the main line holds the tip; the commit before it,
    // the main line as it was, does not.
    let found = reached(
        &c("tip"),
        &c("merge"),
        holding(&[("merge", true), ("before", false)]),
        || panic!("a merge needs no merged commit"),
    );
    assert_eq!(found, Found::At(on("merge", "merge", How::Merge)));

    // The history is read only to the first commit that does not hold
    // the tip: an older one that does is not the merge.
    let found = reached(
        &c("tip"),
        &c("later"),
        holding(&[
            ("later", true),
            ("merge", true),
            ("before", false),
            ("old", true),
        ]),
        || None,
    );
    assert_eq!(found, Found::At(on("merge", "merge", How::Merge)));
}

#[test]
fn a_main_line_moved_forward_to_the_tip_starts_at_the_phases_first_merged_commit() {
    let found = reached(
        &c("tip"),
        &c("tip"),
        holding(&[("tip", true), ("before", false)]),
        || Some(c("first")),
    );
    assert_eq!(found, Found::At(on("first", "tip", How::FastForward)));

    // With no merged commit on the branch, there is no work to find.
    let found = reached(&c("tip"), &c("tip"), holding(&[("tip", true)]), || None);
    assert_eq!(found, Found::NoWork);

    // A history git did not give is read as the main line's head alone.
    let found = reached(&c("tip"), &c("merge"), Vec::new(), || None);
    assert_eq!(found, Found::At(on("merge", "merge", How::Merge)));
}

#[test]
fn a_rebase_is_every_commit_of_the_branch_made_again_on_the_main_line() {
    let marked = |lines: &[&str]| -> Vec<String> {
        lines
            .iter()
            .map(|l| match l.strip_prefix('=') {
                Some(name) => format!("={}", c(name)),
                None => format!("+{}", c(l)),
            })
            .collect()
    };
    // Newest first: the main line's own commit, then the two made again.
    let found = rebased_from(
        &marked(&["=two", "=one"]),
        &marked(&["=again-two", "=again-one", "theirs"]),
    );
    assert_eq!(found, Some(on("again-one", "again-two", How::Rebase)));

    // One commit of the branch the main line has no copy of: no rebase.
    assert_eq!(
        rebased_from(&marked(&["=two", "one"]), &marked(&["=again-two"])),
        None
    );
    // A branch with nothing the main line lacks is no rebase either.
    assert_eq!(rebased_from(&[], &marked(&["=again"])), None);
    assert_eq!(rebased_from(&marked(&["=one"]), &marked(&["theirs"])), None);
}

#[test]
fn a_squash_is_the_newest_commit_since_the_fork_that_makes_the_whole_change() {
    let since = |ids: &[(&str, Option<&str>)]| -> Vec<(String, Option<String>)> {
        ids.iter()
            .map(|(name, id)| (c(name), id.map(str::to_owned)))
            .collect()
    };
    // The main line moved on after the squash: the squash is found, not
    // taken to be the last commit. An older commit that makes the same
    // change is not the squash: the newest that does is.
    let found = squash_of(
        "whole",
        since(&[
            ("later", Some("other")),
            ("squash", Some("whole")),
            ("theirs", None),
            ("older", Some("whole")),
        ]),
    );
    assert_eq!(found, Some(on("squash", "squash", How::Squash)));

    // A squash resolved by hand makes another change, and is not found.
    assert_eq!(
        squash_of("whole", since(&[("resolved", Some("more"))])),
        None
    );
}

#[test]
fn a_named_commit_must_be_one_and_on_the_main_line() {
    assert_eq!(
        named_of("no-such", "main", None, false),
        Err("`no-such` refers to no commit in this repository".to_owned())
    );
    assert_eq!(
        named_of("abc", "main", Some(&c("abc")), false),
        Err(format!("{} is not on the main line main", &c("abc")[..12]))
    );
    assert_eq!(
        named_of("abc", "main", Some(&c("abc")), true),
        Ok(on("abc", "abc", How::Named))
    );
}

#[test]
fn each_way_the_work_reached_the_main_line_is_said_with_its_commits_cut_to_twelve() {
    let said = |how| on("first", "last", how).said();
    let (first, last) = (&c("first")[..12], &c("last")[..12]);
    assert_eq!(said(How::Merge), format!("by the merge {last}"));
    assert_eq!(
        said(How::FastForward),
        format!("fast-forwarded, from {first} to {last}")
    );
    assert_eq!(
        said(How::Rebase),
        format!("rebased, from {first} to {last}")
    );
    assert_eq!(said(How::Squash), format!("squashed into {last}"));
    assert_eq!(said(How::Named), format!("at {last}, as given"));
}
