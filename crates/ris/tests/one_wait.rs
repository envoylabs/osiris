//! The tests have one wait and one deadline, stated once: in
//! `crates/ris/src/tests/until.rs`, which every test tree of the
//! workspace takes in (the library's unit tests as `crate::until`, the
//! integration tests' `common` and the store's tests by its path). A
//! test that waits by itself, by name or not, fails here: what is read
//! is what a wait is made of (a sleep, a read of the clock, a receive
//! with a bound, a constant length of time), wherever in a test tree it
//! stands outside that file. The few that stay are listed in [`KEPT`],
//! each with why its length is not the shared deadline's to give.

use std::path::{Path, PathBuf};

use itertools::Itertools;

use crate::common::{self, Called};

/// The one file a wait is made in, from the workspace's root.
const ONE: &str = "crates/ris/src/tests/until.rs";

/// What a wait is made of, as this check names each.
const SLEEP: &str = "a sleep";
const CLOCK: &str = "a read of the clock";
const RECEIVE: &str = "a receive with a bound";
const LENGTH: &str = "a constant length of time";

/// Each piece of a wait that stays outside [`ONE`], once for each place
/// it stands, by file and kind, with why.
const KEPT: &[(&str, &str, &str)] = &[
    (
        "crates/ris/src/tests/checks.rs",
        SLEEP,
        "proves an absence, that nothing a killed check started writes once its time \
         has passed; the length is what is checked, and no condition can be waited for",
    ),
    (
        "crates/ris/src/tests/log_wait.rs",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/src/tests/log_wait.rs",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/src/tests/progress.rs",
        CLOCK,
        "a reading of the clock the code under test is given; nothing waits",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        CLOCK,
        "a deadline of 300 ms given to the wait under test, whose length is what is checked",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/tests/action.rs",
        SLEEP,
        "proves an absence, that nothing a killed check started writes once its time \
         has passed; the length is what is checked, and no condition can be waited for",
    ),
    (
        "crates/ris/tests/bounded_waits.rs",
        CLOCK,
        "a test of the bound of the wait on a child, whose length is what is checked",
    ),
    (
        "crates/ris/tests/common/first_run.rs",
        CLOCK,
        "measures how long a program's first run took, which is kept as its outcome",
    ),
    (
        "crates/ris/tests/common/ris.rs",
        LENGTH,
        "FIRST_RUN, the bound on the operating system's hold on a program's first run, \
         measured and said beside it, which no test is about",
    ),
    (
        "crates/ris/tests/common/run.rs",
        LENGTH,
        "READ_REST, how long a test that has already failed gathers a hung child's \
         output to show; no test waits on it",
    ),
    (
        "crates/ris/tests/merge_lock_wait.rs",
        RECEIVE,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris/tests/up.rs",
        CLOCK,
        "a test of the one wait itself: that it ends as soon as its condition holds",
    ),
    (
        "crates/ris/tests/wake.rs",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/tests/wake.rs",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/tests/watch.rs",
        RECEIVE,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        SLEEP,
        "300 ms, thirty turns of the merge lock's wait, whose length is what is checked",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        CLOCK,
        "a measure of the append path's speed, which the rules do not allow a test: I-491",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        CLOCK,
        "a measure of the load's speed, reported and not checked: I-491",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        RECEIVE,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        RECEIVE,
        "300 ms in which the lock must not be taken, whose length is what is checked",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        RECEIVE,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
];

#[test]
fn every_wait_of_the_tests_is_made_through_the_one_wait() {
    let found = found();
    let kept: Vec<(String, String)> = KEPT
        .iter()
        .map(|(file, kind, _)| ((*file).to_owned(), (*kind).to_owned()))
        .collect();
    let sorted = |v: &[(String, String)]| v.iter().cloned().sorted().collect::<Vec<_>>();
    assert_eq!(
        sorted(&found),
        sorted(&kept),
        "every wait of the tests is made through {ONE}; a piece of one found \
         elsewhere is either made through it, or listed in KEPT with why its \
         length is not the shared deadline's. Found:\n{}",
        found
            .iter()
            .map(|(file, kind)| format!("(\"{file}\", {kind}),"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Each piece of a wait in a test tree of the workspace outside [`ONE`],
/// as (file from the root, kind), in file order.
fn found() -> Vec<(String, String)> {
    let root = workspace();
    test_files(&root)
        .into_iter()
        .filter(|path| !path.ends_with(ONE))
        .flat_map(|path| pieces(&root, &path))
        .collect()
}

/// The workspace's root, two above this crate's directory.
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Every Rust file of a test tree in the workspace: each crate's `tests`
/// directory, and the unit tests' files under a `tests` directory in its
/// source. A crate is a directory under `crates` with a `Cargo.toml`;
/// any other directory there, such as one a tool left in a checkout,
/// is none.
fn test_files(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|krate| krate.join("Cargo.toml").is_file())
        .flat_map(|krate| {
            let tests = krate.join("tests");
            let unit = common::rust_sources(&krate.join("src"))
                .into_iter()
                .filter(|path| path.components().any(|c| c.as_os_str() == "tests"));
            let integration = if tests.is_dir() {
                common::rust_sources(&tests)
            } else {
                Vec::new()
            };
            unit.chain(integration).collect::<Vec<_>>()
        })
        .collect()
}

/// The pieces of a wait in the file at `path`, as (file from `root`,
/// kind). A call is read as code, so text in a string or a comment is
/// none.
fn pieces(root: &Path, path: &Path) -> Vec<(String, String)> {
    let source = std::fs::read_to_string(path).unwrap();
    let shown = path
        .strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string();
    kinds(&source)
        .into_iter()
        .map(|kind| (shown.clone(), kind.to_owned()))
        .collect()
}

/// The pieces of a wait in `source`, each by its kind.
fn kinds(source: &str) -> Vec<&'static str> {
    let source = source.to_owned();
    let calls = common::calls(&source).into_iter().filter_map(|call| {
        match (call.name.as_str(), &call.called) {
            ("sleep", _) => Some(SLEEP),
            ("now", Called::Path(path)) if path.ends_with("Instant") => Some(CLOCK),
            ("recv_timeout", _) => Some(RECEIVE),
            _ => None,
        }
    });
    let tree = common::parse_rust(&source);
    let nodes = common::nodes(tree.root_node());
    let lengths = nodes
        .iter()
        .filter(|node| node.kind() == "const_item")
        .filter(|node| {
            node.child_by_field_name("type")
                .is_some_and(|t| source[t.byte_range()].ends_with("Duration"))
        })
        .map(|_| LENGTH);
    let in_macros = nodes
        .iter()
        .filter(|node| node.kind() == "token_tree")
        .flat_map(|tokens| in_tokens(*tokens, &source));
    calls.chain(lengths).chain(in_macros).collect()
}

/// A wait planted in a test is found whatever it is called and wherever
/// it stands, in a function or in a macro's arguments, and text in a
/// string or a comment is none.
#[test]
fn a_wait_planted_in_a_test_is_found_by_what_it_is() {
    let planted = r#"
const SOON: Duration = Duration::from_millis(5);
fn wait_a_bit() {
    let start = Instant::now();
    while start.elapsed() < SOON {
        std::thread::sleep(SOON);
    }
    let _ = rx.recv_timeout(SOON);
}
#[test]
fn t() {
    assert!(rx.recv_timeout(SOON).is_err());
    assert!(Instant::now() > earlier);
    // std::thread::sleep(SOON) in a comment is not a wait.
    let s = "Instant::now() and sleep(SOON) in a string are not either";
}
"#;
    assert_eq!(
        kinds(planted).into_iter().sorted().collect::<Vec<_>>(),
        [LENGTH, CLOCK, SLEEP, RECEIVE, RECEIVE, CLOCK]
            .into_iter()
            .sorted()
            .collect::<Vec<_>>()
    );
    assert!(kinds("fn quiet() { let x = 1; }").is_empty());
}

/// The pieces of a wait among the tokens directly in `tokens`, the
/// argument of a macro such as `assert!`, which is not parsed into
/// calls: a name called (`sleep(…)`, `.recv_timeout(…)`), or
/// `Instant::now`. A token tree inside it is read on its own.
fn in_tokens(tokens: tree_sitter::Node, source: &str) -> Vec<&'static str> {
    let children: Vec<tree_sitter::Node> = (0..tokens.child_count())
        .filter_map(|i| tokens.child(i))
        .collect();
    let text = |n: &tree_sitter::Node| &source[n.byte_range()];
    children
        .windows(3)
        .filter_map(|w| match (text(&w[0]), text(&w[1]), text(&w[2])) {
            ("Instant", "::", "now") => Some(CLOCK),
            _ => None,
        })
        .chain(children.windows(2).filter_map(|w| {
            let called = w[1].kind() == "token_tree" && text(&w[1]).starts_with('(');
            match text(&w[0]) {
                "sleep" if called => Some(SLEEP),
                "recv_timeout" if called => Some(RECEIVE),
                _ => None,
            }
        }))
        .collect()
}
