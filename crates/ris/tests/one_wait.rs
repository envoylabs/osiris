//! The tests have one wait and one deadline, stated once: in
//! `crates/ris/src/tests/until.rs`, which every test tree of the
//! workspace takes in (the library's unit tests as `crate::until`, the
//! integration tests' `common` and the store's tests by its path). A
//! test that waits by itself, by name or not, fails here: what is read
//! is what a wait is made of, wherever in a test tree it stands outside
//! that file:
//!
//! - a sleep (`sleep`);
//! - a read of the clock (`Instant::now`, `SystemTime::now`);
//! - a wait with a bound of its own: a receive (`recv_timeout`,
//!   `recv_deadline`), a condition variable's (`wait_timeout`,
//!   `wait_timeout_while`, `wait_timeout_ms`), a thread's park
//!   (`park_timeout`);
//! - a length of time held in a `const`, a `static` or a `let` typed
//!   `Duration`.
//!
//! Each is read as code, in a function and in a macro's arguments, and
//! never in a string or a comment. Left out, since no wait can be made of
//! them alone: a `Duration` made and handed straight to a call, which the
//! tests do to give the code under test a length (a lock's wait, a
//! check's limit). A wait of the test's own made with one still needs one
//! of the pieces above.
//!
//! The few pieces that stay are listed in [`KEPT`], each by the function
//! it stands in, with why its length is not the shared deadline's to
//! give; a piece moved to another function is found anew.

use std::path::{Path, PathBuf};

use itertools::Itertools;

use crate::common;

/// The one file a wait is made in, from the workspace's root.
const ONE: &str = "crates/ris/src/tests/until.rs";

/// What a wait is made of, as this check names each.
const SLEEP: &str = "a sleep";
const CLOCK: &str = "a read of the clock";
const BOUNDED: &str = "a wait with a bound of its own";
const LENGTH: &str = "a length of time held in a name";

/// The names of a wait with a bound of its own.
const BOUNDED_WAITS: [&str; 6] = [
    "recv_timeout",
    "recv_deadline",
    "wait_timeout",
    "wait_timeout_while",
    "wait_timeout_ms",
    "park_timeout",
];

/// Each piece of a wait that stays outside [`ONE`], once for each place
/// it stands: by file, the function it stands in (empty outside one),
/// and kind, with why.
const KEPT: &[(&str, &str, &str, &str)] = &[
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "append_path_has_headroom",
        CLOCK,
        "a measure of the append path's speed, which the rules do not allow a test: I-491",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "append_path_has_headroom",
        CLOCK,
        "a measure of the load's speed, reported and not checked: I-491",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "the_merge_lock_is_let_go_when_its_holder_dies",
        BOUNDED,
        "300 ms in which the lock must not be taken, whose length is what is checked",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "the_merge_lock_is_let_go_when_its_holder_dies",
        BOUNDED,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "the_merge_lock_is_waited_for_while_it_is_held",
        SLEEP,
        "300 ms, thirty turns of the merge lock's wait, whose length is what is checked",
    ),
    (
        "crates/ris-store-sqlite/src/tests/lib.rs",
        "the_merge_lock_is_waited_for_while_it_is_held",
        BOUNDED,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris/src/tests/checks.rs",
        "a_command_stopped_at_its_limit_takes_what_it_started_with_it",
        SLEEP,
        "proves an absence, that nothing a killed check started writes once its time \
         has passed; the length is what is checked, and no condition can be waited for",
    ),
    (
        "crates/ris/src/tests/log_wait.rs",
        "a_deadline_passed_with_nothing_written_ends_the_wait",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/src/tests/log_wait.rs",
        "a_head_already_past_the_point_returns_at_once",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/src/tests/progress.rs",
        "a_moment_is_as_late_as_either_clock_says",
        CLOCK,
        "a reading of the clock the code under test is given; nothing waits",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        "a_deadline_already_passed_is_said_so",
        CLOCK,
        "a deadline already passed, given to the wait under test; nothing waits",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        "noticed",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/src/tests/wake.rs",
        "with_nothing_changing_a_wait_ends_at_its_deadline",
        CLOCK,
        "a deadline of 300 ms given to the wait under test, whose length is what is checked",
    ),
    (
        "crates/ris/tests/action.rs",
        "a_check_that_runs_past_its_limit_does_not_pass_and_is_stopped",
        SLEEP,
        "proves an absence, that nothing a killed check started writes once its time \
         has passed; the length is what is checked, and no condition can be waited for",
    ),
    (
        "crates/ris/tests/bounded_waits.rs",
        "a_child_that_never_ends_fails_its_test_at_the_deadline_and_is_stopped",
        CLOCK,
        "a test of the bound of the wait on a child, whose length is what is checked",
    ),
    (
        "crates/ris/tests/common/first_run.rs",
        "run_once",
        CLOCK,
        "measures how long a program's first run took, which is kept as its outcome",
    ),
    (
        "crates/ris/tests/common/ris.rs",
        "",
        LENGTH,
        "FIRST_RUN, the bound on the operating system's hold on a program's first run, \
         measured and said beside it, which no test is about",
    ),
    (
        "crates/ris/tests/common/run.rs",
        "",
        LENGTH,
        "READ_REST, how long a test that has already failed gathers a hung child's \
         output to show; no test waits on it",
    ),
    (
        "crates/ris/tests/decisions.rs",
        "decided_and_removed",
        CLOCK,
        "a time stamped on an event the test writes; nothing waits",
    ),
    (
        "crates/ris/tests/merge_lock_wait.rs",
        "a_merge_waiting_for_the_lock_names_the_holder_while_it_waits",
        BOUNDED,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
    (
        "crates/ris/tests/up.rs",
        "a_wait_ends_as_soon_as_its_condition_holds",
        CLOCK,
        "a test of the one wait itself: that it ends as soon as its condition holds",
    ),
    (
        "crates/ris/tests/wake.rs",
        "another_process_writing_the_log_wakes_the_wait",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/tests/wake.rs",
        "another_process_writing_the_log_wakes_the_wait",
        CLOCK,
        "the shared DEADLINE, given to the wait under test as its deadline",
    ),
    (
        "crates/ris/tests/watch.rs",
        "a_watcher_sees_what_another_process_appends",
        BOUNDED,
        "a channel's receive, bounded by the shared DEADLINE",
    ),
];

/// A piece of a wait as found: the file from the workspace's root, the
/// function it stands in, and its kind.
type Piece = (String, String, String);

#[test]
fn every_wait_of_the_tests_is_made_through_the_one_wait() {
    let found: Vec<Piece> = found().into_iter().sorted().collect();
    let kept: Vec<Piece> = KEPT
        .iter()
        .map(|(file, function, kind, _)| {
            (
                (*file).to_owned(),
                (*function).to_owned(),
                (*kind).to_owned(),
            )
        })
        .sorted()
        .collect();
    assert_eq!(
        found,
        kept,
        "every wait of the tests is made through {ONE}; a piece of one found \
         elsewhere is either made through it, or listed in KEPT with why its \
         length is not the shared deadline's. Found:\n{}",
        found
            .iter()
            .map(|(file, function, kind)| format!("(\"{file}\", \"{function}\", {kind}),"))
            .join("\n")
    );
}

/// Each piece of a wait in a test tree of the workspace outside [`ONE`].
fn found() -> Vec<Piece> {
    let root = workspace();
    test_files(&root)
        .into_iter()
        .filter(|path| !path.ends_with(ONE))
        .flat_map(|path| {
            let shown = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            pieces(&std::fs::read_to_string(&path).unwrap())
                .into_iter()
                .map(move |(function, kind)| (shown.clone(), function, kind.to_owned()))
        })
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

/// The pieces of a wait in `source`, each with the function it stands
/// in (empty outside one) and its kind.
fn pieces(source: &str) -> Vec<(String, &'static str)> {
    let tree = common::parse_rust(source);
    common::nodes(tree.root_node())
        .into_iter()
        .flat_map(|node| {
            kinds_at(node, source)
                .into_iter()
                .map(move |kind| (function_of(node, source), kind))
        })
        .collect()
}

/// The pieces of a wait that `node` is itself: a call, a name holding a
/// length of time, or the tokens of a macro's arguments.
fn kinds_at(node: tree_sitter::Node, source: &str) -> Vec<&'static str> {
    let text = |n: tree_sitter::Node| &source[n.byte_range()];
    match node.kind() {
        "call_expression" => node
            .child_by_field_name("function")
            .and_then(|function| called(function, source))
            .into_iter()
            .collect(),
        "const_item" | "static_item" | "let_declaration" => node
            .child_by_field_name("type")
            .filter(|t| text(*t).ends_with("Duration"))
            .map(|_| LENGTH)
            .into_iter()
            .collect(),
        "token_tree" => in_tokens(node, source),
        _ => Vec::new(),
    }
}

/// The kind of piece a call of `function` is, where it is one.
fn called(function: tree_sitter::Node, source: &str) -> Option<&'static str> {
    let text = |n: tree_sitter::Node| &source[n.byte_range()];
    let (name, path) = match function.kind() {
        "field_expression" => (text(function.child_by_field_name("field")?), ""),
        "scoped_identifier" => (
            text(function.child_by_field_name("name")?),
            function.child_by_field_name("path").map_or("", text),
        ),
        "identifier" => (text(function), ""),
        _ => return None,
    };
    named(name, path)
}

/// The kind of piece a call of `name`, by the path `path`, is.
fn named(name: &str, path: &str) -> Option<&'static str> {
    match name {
        "sleep" => Some(SLEEP),
        "now" if path.ends_with("Instant") || path.ends_with("SystemTime") => Some(CLOCK),
        _ if BOUNDED_WAITS.contains(&name) => Some(BOUNDED),
        _ => None,
    }
}

/// The pieces of a wait among the tokens directly in `tokens`, the
/// argument of a macro such as `assert!`, which is not parsed into
/// calls: a name called (`sleep(…)`, `.recv_timeout(…)`), or a clock's
/// `now`. A token tree inside it is read on its own.
fn in_tokens(tokens: tree_sitter::Node, source: &str) -> Vec<&'static str> {
    let children: Vec<tree_sitter::Node> = (0..tokens.child_count())
        .filter_map(|i| tokens.child(i))
        .collect();
    let text = |n: &tree_sitter::Node| &source[n.byte_range()];
    let clocks =
        children
            .windows(3)
            .filter_map(|w| match (text(&w[0]), text(&w[1]), text(&w[2])) {
                (clock, "::", "now") => named("now", clock),
                _ => None,
            });
    let calls = children.windows(2).filter_map(|w| {
        let is_call = w[1].kind() == "token_tree" && text(&w[1]).starts_with('(');
        is_call
            .then(|| named(text(&w[0]), ""))
            .flatten()
            .filter(|kind| *kind != CLOCK)
    });
    clocks.chain(calls).collect()
}

/// The name of the function `node` stands in, the innermost; empty where
/// it stands in none.
fn function_of(node: tree_sitter::Node, source: &str) -> String {
    std::iter::successors(node.parent(), |n| n.parent())
        .find(|n| n.kind() == "function_item")
        .and_then(|f| f.child_by_field_name("name"))
        .map_or_else(String::new, |name| source[name.byte_range()].to_owned())
}

/// A wait planted in a test is found whatever it is called and wherever
/// it stands, in a function or in a macro's arguments, each by the
/// function it stands in, and text in a string or a comment is none.
#[test]
fn a_wait_planted_in_a_test_is_found_by_what_it_is() {
    let planted = r#"
const SOON: Duration = Duration::from_millis(5);
static LATER: Duration = Duration::from_secs(5);
fn wait_a_bit() {
    let start = Instant::now();
    let length: Duration = SOON;
    while start.elapsed() < length {
        std::thread::sleep(SOON);
    }
    let _ = rx.recv_timeout(SOON);
}
fn wait_otherwise() {
    let stamp = std::time::SystemTime::now();
    let _ = cvar.wait_timeout(guard, SOON);
    std::thread::park_timeout(SOON);
    let _ = rx.recv_deadline(deadline);
}
#[test]
fn t() {
    assert!(rx.recv_timeout(SOON).is_err());
    assert!(Instant::now() > earlier);
    // std::thread::sleep(SOON) in a comment is not a wait.
    let s = "Instant::now() and sleep(SOON) in a string are not either";
}
"#;
    let found: Vec<(String, &str)> = pieces(planted).into_iter().sorted().collect();
    let expected: Vec<(String, &str)> = [
        ("", LENGTH),
        ("", LENGTH),
        ("wait_a_bit", CLOCK),
        ("wait_a_bit", LENGTH),
        ("wait_a_bit", SLEEP),
        ("wait_a_bit", BOUNDED),
        ("wait_otherwise", CLOCK),
        ("wait_otherwise", BOUNDED),
        ("wait_otherwise", BOUNDED),
        ("wait_otherwise", BOUNDED),
        ("t", BOUNDED),
        ("t", CLOCK),
    ]
    .into_iter()
    .map(|(function, kind)| (function.to_owned(), kind))
    .sorted()
    .collect();
    assert_eq!(found, expected);
    assert!(pieces("fn quiet() { let x = 1; }").is_empty());
}

/// A kept piece is kept where it stands: moved to another function of
/// the same file, it is found as a new one.
#[test]
fn a_kept_piece_moved_to_another_function_is_found_anew() {
    let before = pieces("fn kept() { std::thread::sleep(SOON); }\nfn other() {}");
    let after = pieces("fn kept() {}\nfn other() { std::thread::sleep(SOON); }");
    assert_eq!(before, [("kept".to_owned(), SLEEP)]);
    assert_eq!(after, [("other".to_owned(), SLEEP)]);
    assert_ne!(before, after);
}
