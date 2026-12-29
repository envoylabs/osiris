use std::path::Path;

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, CommitHash, ItemId};

use super::*;
use crate::git::git;
use crate::git_identity as identity;
use crate::render::brief::{Rules, brief};
use crate::style::Styling;
use crate::written;

/// The goal of the item the tests read: it cites `src/exits.rs` with a
/// line and in brackets, `docs/a.md` at the end of a sentence, a file no
/// commit changes, and a directory.
const GOAL: &str = "Fix the exit (src/exits.rs:12). See docs/a.md. Not src/other.rs, nor src/";

/// A repository of the test's own in an empty directory called `name`.
fn repository(name: &str) -> std::path::PathBuf {
    let dir = crate::scratch::dir(name);
    crate::git_apart::repository(|args: &[&str]| git(&dir, args));
    git(&dir, &["config", "user.name", identity::NAME]).unwrap();
    git(&dir, &["config", "user.email", identity::EMAIL]).unwrap();
    dir
}

/// A commit in `dir` that writes `text` to each of `files`: its hash.
fn commit(dir: &Path, files: &[&str], text: &str) -> String {
    files.iter().for_each(|file| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a file is in a directory")).unwrap();
        std::fs::write(path, text).unwrap();
    });
    git(dir, &["add", "."]).unwrap();
    git(dir, &["commit", "--no-gpg-sign", "-q", "-m", text]).unwrap();
    crate::git::head(dir).unwrap()
}

/// I-`item` claimed, done and merged at `commit` by the seat rook.
fn merged_at(item: u32, commit: &str) -> [Command; 3] {
    [
        written::claim(item, "rook"),
        written::done(item, "rook"),
        Command::Merge {
            item: ItemId(item),
            commit: CommitHash(commit.to_owned()),
            lines: None,
        },
    ]
}

/// A log and the repository `dir` its merges are in. I-1 merges, changing
/// both files [`GOAL`] cites, before I-3, whose goal it is, is added.
/// After it, I-2 and I-5 each merge a change to `src/exits.rs`, I-2's
/// with a file the goal does not cite, and I-6 merges at a commit the
/// repository does not hold. I-4 cites no path.
fn stale(dir: &Path) -> Loaded {
    let before = commit(dir, &["src/exits.rs", "docs/a.md"], "before");
    let second = commit(dir, &["src/exits.rs", "src/unrelated.rs"], "second");
    let fifth = commit(dir, &["src/exits.rs"], "fifth");
    let gone = "f".repeat(40);
    let commands: Vec<Command> = [
        written::open("the phase"),
        written::add("the first", Tag::Open),
        written::add("the second", Tag::Open),
    ]
    .into_iter()
    .chain(merged_at(1, &before))
    .chain([
        written::add(GOAL, Tag::Open),
        written::add("a goal that cites no path", Tag::Open),
        written::add("the fifth", Tag::Open),
        written::add("the sixth", Tag::Open),
    ])
    .chain(merged_at(2, &second))
    .chain(merged_at(5, &fifth))
    .chain(merged_at(6, &gone))
    .collect();
    written::loaded(commands)
}

/// What [`changed_since`] gives for I-`item` of `l`.
fn changed(l: &Loaded, item: u32) -> Option<Vec<CitedChange>> {
    changed_since(l, &l.state.items[&ItemId(item)])
}

/// A file a goal cites is listed where a merge recorded after the item
/// was added changed it, with each item that did, in the order merged; a
/// file changed only before the item was added is not, nor is one no
/// commit changed. A goal citing no path lists nothing, and a commit git
/// does not hold stops nothing.
#[test]
fn a_cited_file_changed_after_the_item_was_added_is_listed_with_the_items_that_changed_it() {
    let dir = repository("cited-changed-since");
    let l = looked_up(stale(&dir), &dir);

    assert_eq!(
        changed(&l, 3),
        Some(vec![CitedChange {
            path: "src/exits.rs".to_owned(),
            by: vec![ItemId(2), ItemId(5)],
        }])
    );
    assert_eq!(changed(&l, 4), Some(vec![]));
    // A merged item is given none: nothing is left to build on it.
    assert_eq!(changed(&l, 2), None);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Where git was not asked, or could not answer, nothing is said of any
/// item: that is not the same as no cited file having changed.
#[test]
fn nothing_is_said_where_git_was_not_asked_or_could_not_answer() {
    let dir = repository("cited-not-asked");
    let l = stale(&dir);
    assert_eq!(changed(&l, 3), None);

    let nowhere = crate::scratch::dir("cited-no-repository");
    assert_eq!(read(&nowhere, &l), None);
    assert_eq!(changed(&looked_up(l, &nowhere), 3), None);

    // A log with no merge asks git for no commit, and still says
    // nothing outside a repository.
    let unmerged = written::loaded([written::open("the phase"), written::add(GOAL, Tag::Open)]);
    assert_eq!(read(&nowhere, &unmerged), None);
    assert_eq!(read(&dir, &unmerged), Some(MergedFiles::default()));
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(nowhere).unwrap();
}

/// `ris show` and the brief of a claim each print the one line, and
/// their data carries the list; an item none of whose cited files
/// changed prints no such line.
#[test]
fn show_and_the_brief_print_one_line_for_the_cited_code_that_changed() {
    let dir = repository("cited-line");
    let l = looked_up(
        written::after(stale(&dir), [written::claim(3, "kite")]),
        &dir,
    );
    let line = "  cited code changed since this item was written: \
                src/exits.rs by I-2 and I-5; read it before building\n";

    let shown = crate::render::show(&l, "I-3", &Actor::Person, Styling::PLAIN).unwrap();
    assert!(shown.text.contains(line), "{}", shown.text);
    assert_eq!(
        shown.json["cited_changed"],
        serde_json::json!([{"path": "src/exits.rs", "by": ["I-2", "I-5"]}])
    );
    let rules = Rules {
        path: None,
        content: "",
    };
    let kite = written::agent("kite");
    let (text, data) = brief(&l, ItemId(3), &kite, "builder", &rules);
    assert!(text.contains(line), "{text}");
    assert_eq!(data.cited_changed, changed(&l, 3));

    let unchanged = crate::render::show(&l, "I-4", &Actor::Person, Styling::PLAIN).unwrap();
    assert!(!unchanged.text.contains("cited code"), "{}", unchanged.text);
    assert_eq!(unchanged.json["cited_changed"], serde_json::json!([]));
    std::fs::remove_dir_all(dir).unwrap();
}

/// The line lists each file with the items that changed it, and there is
/// none where no file changed.
#[test]
fn the_line_lists_each_file_with_the_items_that_changed_it() {
    let change = |path: &str, by: &[u32]| CitedChange {
        path: path.to_owned(),
        by: by.iter().copied().map(ItemId).collect(),
    };
    assert_eq!(crate::render::cited_line(&[]), None);
    assert_eq!(
        crate::render::cited_line(&[change("a.rs", &[1, 2]), change("docs/b.md", &[3])]).as_deref(),
        Some(
            "cited code changed since this item was written: \
             a.rs by I-1 and I-2, docs/b.md by I-3; read it before building"
        )
    );
}

/// A goal's words are read without the brackets, quotes and punctuation
/// around them and without a line after a colon.
#[test]
fn a_goal_s_words_are_read_without_what_surrounds_a_path() {
    let words = words_cited("Today (`src/a.rs`, f) and docs/b.md:3-9; .github/c.yml. 'd_e'");
    let expected = [
        "Today",
        "src/a.rs",
        "f",
        "and",
        "docs/b.md",
        ".github/c.yml",
        "d_e",
    ];
    assert_eq!(words, expected.into_iter().collect());
}

/// What git printed is read as the files of each commit; a commit that
/// changed no file has none, and text before the first commit is no
/// commit's.
#[test]
fn a_listing_is_read_as_the_files_of_each_commit() {
    let (one, two) = ("a".repeat(40), "b".repeat(40));
    let files = listed(&format!("\0{one}\n\nsrc/a.rs\ndocs/b.md\n\n\0{two}\n"));
    assert_eq!(
        files.of(&CommitHash(one)),
        Some(&["docs/b.md", "src/a.rs"].map(str::to_owned).into())
    );
    assert_eq!(files.of(&CommitHash(two)), Some(&BTreeSet::new()));
    assert_eq!(listed("stray\n"), MergedFiles::default());
}
