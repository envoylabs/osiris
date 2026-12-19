//! Values are immutable, and mutation is justified where it stands
//! (docs/project-rules.md, The shape of the code). The workspace's Rust
//! source, tests included, is read for each place that mutates, and
//! each is held to a justification in a comment beside it.
//!
//! What is read is syntax alone, so five things are out of its reach.
//! A cell, a lock or an atomic is known by its name, and a type of the
//! code's own with one of those names is taken for one. What a macro is
//! given is tokens and no tree, where a type cannot be told from an
//! expression: `&mut` there is judged from the tokens after it
//! (`is_a_place_in_tokens` states how), so a reference type written
//! there is passed over where its tokens read as a borrow of a binding
//! (`&mut Vec<u8>`, `&mut dyn Write`), and is otherwise reported as a
//! mutable reference to a value made in place (`&mut [u8]`, `&mut u8`,
//! `&mut std::fmt::Formatter`), which it is not. The test
//! `a_borrow_given_to_a_macro_is_read_from_its_tokens` runs each of
//! these examples. A borrow of a name that is a constant or a unit
//! struct (`&mut NAME`) borrows a value made in place, and is passed
//! over as a name. A method that takes a mutable `self`, called on a
//! value made in place (`Command::new(..).arg(..)`), writes no `mut`
//! and is not seen. A passing test covers neither of those two: the
//! borrow of a constant or a unit struct, and the method called on a
//! value made in place. And whether an interface named in a
//! justification demands what the comment says of it is for a reader to
//! judge.

use crate::common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use itertools::Itertools;

/// The words that open a justification by measured speed. The name of
/// the benchmark follows in backticks, then what it measured.
const SPEED: &str = "Mutable for speed:";

/// The words that open a justification by an interface the code does
/// not own. The name of the interface follows in backticks.
const INTERFACE: &str = "Mutable by interface:";

/// The justifications the rule allows and where one is written, for
/// the message of a failure.
const ALLOWED: &str = "\
A place that mutates carries one of two comments: on its own line, in the
comment lines directly above it, or in those directly above the
declaration it is part of (the `let`, the function, the closure, the
field, the loop or the match arm).
    // Mutable for speed: `<a benchmark, by its path under a benches directory>` <what it measured>
    // Mutable by interface: `<the interface the code does not own>` <why it demands it>";

/// The types of the standard library through which a value is changed
/// behind a shared reference: its cells and its locks. Its atomics are
/// every name that begins with [`ATOMIC`].
const CELLS_AND_LOCKS: &[&str] = &[
    "Cell",
    "RefCell",
    "UnsafeCell",
    "OnceCell",
    "LazyCell",
    "Mutex",
    "RwLock",
    "OnceLock",
    "LazyLock",
];

/// How the name of each atomic of the standard library begins.
const ATOMIC: &str = "Atomic";

/// The kinds of node that declare something, and whose first line a
/// justification may stand above for the places written in them.
const DECLARES: &[&str] = &[
    "let_declaration",
    "let_condition",
    "for_expression",
    "match_arm",
    "closure_expression",
    "function_item",
    "function_signature_item",
    "static_item",
    "const_item",
    "field_declaration",
    "type_item",
];

/// The files not yet brought in line with the rule: each holds a place
/// that mutates with no justification, and is not held to the rule
/// until the item that brings its area in line takes it off. A file
/// named here that holds to the rule fails the test, so the list only
/// shrinks.
const NOT_YET: &[&str] = &[
    "crates/ris-core/src/command.rs",
    "crates/ris-core/src/event.rs",
    "crates/ris-core/src/ids.rs",
    "crates/ris-core/src/primitives.rs",
    "crates/ris-core/src/refusal.rs",
    "crates/ris-core/src/rules.rs",
    "crates/ris-core/src/schema.rs",
    "crates/ris-core/src/state.rs",
    "crates/ris-core/src/store.rs",
    "crates/ris-core/src/tests/command.rs",
    "crates/ris-core/src/tests/event.rs",
    "crates/ris-core/src/tests/ids.rs",
    "crates/ris-core/src/tests/schema.rs",
    "crates/ris-core/src/tests/transitions.rs",
    "crates/ris-core/src/text.rs",
    "crates/ris-store-sqlite/src/lib.rs",
    "crates/ris-store-sqlite/src/tests/lib.rs",
    "crates/ris-window/src/tests/lib.rs",
    "crates/ris/src/adapter.rs",
    "crates/ris/src/adapter/claude.rs",
    "crates/ris/src/adapter/claude/tests/usage.rs",
    "crates/ris/src/adapter/claude/usage.rs",
    "crates/ris/src/adapter/codex.rs",
    "crates/ris/src/adapter/codex/events.rs",
    "crates/ris/src/adapter/codex/tests/events.rs",
    "crates/ris/src/adapter/tests/claude.rs",
    "crates/ris/src/backlog.rs",
    "crates/ris/src/checks.rs",
    "crates/ris/src/cmd/action.rs",
    "crates/ris/src/cmd/audit.rs",
    "crates/ris/src/cmd/check.rs",
    "crates/ris/src/cmd/decision.rs",
    "crates/ris/src/cmd/hook.rs",
    "crates/ris/src/cmd/item.rs",
    "crates/ris/src/cmd/log.rs",
    "crates/ris/src/cmd/logs.rs",
    "crates/ris/src/cmd/map.rs",
    "crates/ris/src/cmd/merge.rs",
    "crates/ris/src/cmd/message.rs",
    "crates/ris/src/cmd/phase.rs",
    "crates/ris/src/cmd/seat.rs",
    "crates/ris/src/cmd/setup.rs",
    "crates/ris/src/cmd/skill.rs",
    "crates/ris/src/cmd/tests/merge.rs",
    "crates/ris/src/cmd/tests/seat.rs",
    "crates/ris/src/cmd/tests/up.rs",
    "crates/ris/src/cmd/ui.rs",
    "crates/ris/src/cmd/up.rs",
    "crates/ris/src/cmd/view.rs",
    "crates/ris/src/colour.rs",
    "crates/ris/src/config.rs",
    "crates/ris/src/connect.rs",
    "crates/ris/src/decide.rs",
    "crates/ris/src/decisions.rs",
    "crates/ris/src/drill.rs",
    "crates/ris/src/exits.rs",
    "crates/ris/src/export.rs",
    "crates/ris/src/graph.rs",
    "crates/ris/src/hook.rs",
    "crates/ris/src/import.rs",
    "crates/ris/src/install.rs",
    "crates/ris/src/log_follower.rs",
    "crates/ris/src/main.rs",
    "crates/ris/src/map.rs",
    "crates/ris/src/map_live.rs",
    "crates/ris/src/merge_lock.rs",
    "crates/ris/src/metrics_view.rs",
    "crates/ris/src/newer.rs",
    "crates/ris/src/onmain.rs",
    "crates/ris/src/preflight.rs",
    "crates/ris/src/progress.rs",
    "crates/ris/src/project.rs",
    "crates/ris/src/push.rs",
    "crates/ris/src/render/backlog.rs",
    "crates/ris/src/render/brief.rs",
    "crates/ris/src/render/decisions.rs",
    "crates/ris/src/render/mod.rs",
    "crates/ris/src/render/progress.rs",
    "crates/ris/src/render/report.rs",
    "crates/ris/src/render/show.rs",
    "crates/ris/src/render/summary.rs",
    "crates/ris/src/render/tests/metrics.rs",
    "crates/ris/src/render/tests/progress_page.rs",
    "crates/ris/src/render/tests/rule.rs",
    "crates/ris/src/render/tests/work_page.rs",
    "crates/ris/src/render/work.rs",
    "crates/ris/src/review.rs",
    "crates/ris/src/rules_file.rs",
    "crates/ris/src/runner.rs",
    "crates/ris/src/schema.rs",
    "crates/ris/src/shell.rs",
    "crates/ris/src/skills.rs",
    "crates/ris/src/status.rs",
    "crates/ris/src/steps.rs",
    "crates/ris/src/style.rs",
    "crates/ris/src/syntax.rs",
    "crates/ris/src/tests/colour.rs",
    "crates/ris/src/tests/decide.rs",
    "crates/ris/src/tests/evidence.rs",
    "crates/ris/src/tests/follow.rs",
    "crates/ris/src/tests/graph.rs",
    "crates/ris/src/tests/hook.rs",
    "crates/ris/src/tests/log_follower.rs",
    "crates/ris/src/tests/log_wait.rs",
    "crates/ris/src/tests/main.rs",
    "crates/ris/src/tests/map.rs",
    "crates/ris/src/tests/map_page.rs",
    "crates/ris/src/tests/map_signal.rs",
    "crates/ris/src/tests/merge_lock.rs",
    "crates/ris/src/tests/page_stand_in.rs",
    "crates/ris/src/tests/preflight.rs",
    "crates/ris/src/tests/progress.rs",
    "crates/ris/src/tests/push.rs",
    "crates/ris/src/tests/rules_file.rs",
    "crates/ris/src/tests/runner.rs",
    "crates/ris/src/tests/schema.rs",
    "crates/ris/src/tests/status.rs",
    "crates/ris/src/tests/steps.rs",
    "crates/ris/src/tests/style.rs",
    "crates/ris/src/tests/syntax.rs",
    "crates/ris/src/tests/wait.rs",
    "crates/ris/src/tests/wake.rs",
    "crates/ris/src/tests/whole.rs",
    "crates/ris/src/tests/work.rs",
    "crates/ris/src/wake.rs",
    "crates/ris/src/work.rs",
    "crates/ris/tests/action.rs",
    "crates/ris/tests/audit_scope.rs",
    "crates/ris/tests/bounded_waits.rs",
    "crates/ris/tests/cold_start.rs",
    "crates/ris/tests/common/first_run.rs",
    "crates/ris/tests/common/mod.rs",
    "crates/ris/tests/common/ris.rs",
    "crates/ris/tests/common/run.rs",
    "crates/ris/tests/decide.rs",
    "crates/ris/tests/decisions.rs",
    "crates/ris/tests/eli5.rs",
    "crates/ris/tests/export.rs",
    "crates/ris/tests/follow_ups.rs",
    "crates/ris/tests/four_steps.rs",
    "crates/ris/tests/graph.rs",
    "crates/ris/tests/in_hand.rs",
    "crates/ris/tests/inbox.rs",
    "crates/ris/tests/install.rs",
    "crates/ris/tests/json_contract.rs",
    "crates/ris/tests/map.rs",
    "crates/ris/tests/map_live.rs",
    "crates/ris/tests/merge_lock_wait.rs",
    "crates/ris/tests/newer_log.rs",
    "crates/ris/tests/one_commit.rs",
    "crates/ris/tests/one_runner.rs",
    "crates/ris/tests/phase_branch.rs",
    "crates/ris/tests/phase_reviews.rs",
    "crates/ris/tests/phase_tag.rs",
    "crates/ris/tests/progress.rs",
    "crates/ris/tests/push.rs",
    "crates/ris/tests/retire.rs",
    "crates/ris/tests/review.rs",
    "crates/ris/tests/rework.rs",
    "crates/ris/tests/runner_codex.rs",
    "crates/ris/tests/schema.rs",
    "crates/ris/tests/scripted_phase.rs",
    "crates/ris/tests/server_merge.rs",
    "crates/ris/tests/skills.rs",
    "crates/ris/tests/summary_scope.rs",
    "crates/ris/tests/test_layout.rs",
    "crates/ris/tests/up.rs",
    "crates/ris/tests/up_after_server_merge.rs",
    "crates/ris/tests/wait_for_work.rs",
    "crates/ris/tests/watch.rs",
    "crates/ris/tests/work_apart.rs",
];

/// A place where the code mutates, or holds what can be mutated.
struct Place {
    /// The row it is written on, counting from 0.
    row: usize,
    /// The first row of the declaration it is part of, where it is part
    /// of one before any block closes over it.
    declared: Option<usize>,
    /// What it is, for the message of a failure.
    what: String,
}

/// Whether the expression at `node` is a place that begins at a
/// binding: a name, a field of one, an index into one or a dereference
/// of one. A call's result, a constructor's and a literal are values
/// made in place.
fn is_a_place(node: tree_sitter::Node) -> bool {
    match node.kind() {
        "identifier" | "self" | "scoped_identifier" => true,
        "field_expression" => node.child_by_field_name("value").is_some_and(is_a_place),
        "index_expression" | "parenthesized_expression" => {
            node.named_child(0).is_some_and(is_a_place)
        }
        "unary_expression" => {
            node.child(0).is_some_and(|sign| sign.kind() == "*")
                && node.named_child(0).is_some_and(is_a_place)
        }
        _ => false,
    }
}

/// Whether the tokens after the `mut` at `node`, in what a macro is
/// given, are a place that begins at a binding ([`is_a_place`]), as far
/// as tokens show it: up to the next comma or semicolon they begin with
/// a name, `self` or a dereference, and hold no path, no macro and no
/// group in round or curly brackets. A name is what the grammar reads
/// as one in a macro's tokens: `dyn` is, and a primitive type such as
/// `u8` is not.
fn is_a_place_in_tokens(node: tree_sitter::Node, source: &str) -> bool {
    let tokens: Vec<tree_sitter::Node> =
        std::iter::successors(node.next_sibling(), |n| n.next_sibling())
            .take_while(|n| !matches!(n.kind(), "," | ";"))
            .collect();
    let makes = |n: &tree_sitter::Node| match n.kind() {
        "token_tree" => !source[n.byte_range()].starts_with('['),
        "::" | "!" => true,
        _ => false,
    };
    tokens
        .first()
        .is_some_and(|first| matches!(first.kind(), "identifier" | "self" | "*"))
        && !tokens.iter().any(makes)
}

/// What the `mut` at `node` declares, or nothing where it borrows a
/// place that begins at a binding: `&mut x` changes nothing by itself,
/// and the binding or the reference it is written of is found where it
/// is declared. A borrow of a value made in place has no such
/// declaration, and is found here.
fn declares(node: tree_sitter::Node, source: &str) -> Option<&'static str> {
    let parent = node.parent()?;
    let borrows = |n: tree_sitter::Node| n.prev_sibling().is_some_and(|p| p.kind() == "&");
    const IN_PLACE: &str = "a mutable reference to a value made in place";
    match parent.kind() {
        "reference_expression" if parent.child_by_field_name("value").is_some_and(is_a_place) => {
            None
        }
        "reference_expression" => Some(IN_PLACE),
        "token_tree" if borrows(node) && is_a_place_in_tokens(node, source) => None,
        "token_tree" if borrows(node) => Some(IN_PLACE),
        "token_tree" => Some("a `mut` in what a macro is given"),
        "reference_type" | "pointer_type" => Some("a mutable reference"),
        "self_parameter" if source[parent.byte_range()].starts_with('&') => {
            Some("a mutable reference")
        }
        "self_parameter" | "parameter" => Some("a parameter declared mutable"),
        _ => Some("a binding declared mutable"),
    }
}

/// Whether the identifier at `node` names a cell, a lock or an atomic,
/// outside a `use` line: bringing a name into scope changes nothing,
/// and each place the name is then written is found by itself.
fn holds_a_cell(node: tree_sitter::Node, name: &str) -> bool {
    let named = CELLS_AND_LOCKS.contains(&name)
        || name
            .strip_prefix(ATOMIC)
            .is_some_and(|rest| !rest.is_empty());
    named
        && std::iter::successors(node.parent(), |n| n.parent())
            .all(|n| n.kind() != "use_declaration")
}

/// The place `node` is, where it is one.
fn place(node: tree_sitter::Node, source: &str) -> Option<Place> {
    let what = match node.kind() {
        "mutable_specifier" => declares(node, source)?.to_owned(),
        "identifier" | "type_identifier" => {
            let name = &source[node.byte_range()];
            holds_a_cell(node, name).then(|| format!("a use of `{name}`"))?
        }
        _ => return None,
    };
    let declared = std::iter::successors(node.parent(), |n| n.parent())
        .take_while(|n| n.kind() != "block")
        .find(|n| DECLARES.contains(&n.kind()))
        .map(|n| n.start_position().row);
    Some(Place {
        row: node.start_position().row,
        declared,
        what,
    })
}

/// A comment's words on one row of a source.
struct Comment {
    /// Whether it is the first thing on its row, with no code before it.
    leads: bool,
    /// Its words, without the marks that make it a comment.
    words: String,
}

/// The words of the comment `text`, without `//`, `///`, `//!`, `/*`,
/// `*/` or the `*` a line of a block comment begins with.
fn words_of(text: &str) -> String {
    text.lines()
        .map(|line| {
            line.trim()
                .trim_end_matches("*/")
                .trim_start_matches(['/', '*', '!'])
        })
        .join(" ")
}

/// Each row of `source` a comment is on, with the comment. A comment of
/// several rows has its words on its first.
fn comments(tree: &tree_sitter::Tree, source: &str) -> BTreeMap<usize, Comment> {
    let lines: Vec<&str> = source.lines().collect();
    common::nodes(tree.root_node())
        .into_iter()
        .filter(|node| matches!(node.kind(), "line_comment" | "block_comment"))
        .flat_map(|node| {
            let start = node.start_position();
            let last = match node.kind() {
                "block_comment" => node.end_position().row,
                _ => start.row,
            };
            let leads = lines
                .get(start.row)
                .and_then(|line| line.get(..start.column))
                .is_some_and(|before| before.trim().is_empty());
            let words = words_of(&source[node.byte_range()]);
            (start.row..=last).map(move |row| {
                let words = if row == start.row {
                    words.clone()
                } else {
                    String::new()
                };
                (row, Comment { leads, words })
            })
        })
        .collect()
}

/// The words beside `row`: those of the comment lines directly above
/// it, and of a comment on the row itself, as one line.
fn beside(comments: &BTreeMap<usize, Comment>, row: usize) -> String {
    let above: Vec<&str> = (0..row)
        .rev()
        .map_while(|r| comments.get(&r).filter(|c| c.leads))
        .map(|c| c.words.as_str())
        .collect();
    above
        .into_iter()
        .rev()
        .chain(comments.get(&row).map(|c| c.words.as_str()))
        .flat_map(str::split_whitespace)
        .join(" ")
}

/// The name in backticks that `rest` begins with, and what follows it.
fn named(rest: &str) -> Option<(&str, &str)> {
    let (name, after) = rest.trim_start().strip_prefix('`')?.split_once('`')?;
    (!name.trim().is_empty()).then_some((name, after))
}

/// Each thing `words` names after `opening`, with what follows it up to
/// the next justification.
fn each_named<'a>(words: &'a str, opening: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    words
        .match_indices(opening)
        .filter_map(move |(at, _)| named(&words[at + opening.len()..]))
        .map(|(name, after)| {
            let end = [SPEED, INTERFACE]
                .iter()
                .filter_map(|next| after.find(next))
                .min()
                .unwrap_or(after.len());
            (name, &after[..end])
        })
}

/// Whether `path` names a benchmark as the repository keeps one: a path
/// from the repository's root, through a `benches` directory.
fn is_a_benchmark(path: &str) -> bool {
    !path.starts_with('/')
        && path.split('/').all(|part| part != "..")
        && path.split('/').any(|part| part == "benches")
}

/// Why each justification in `words` does not hold, or nothing for one
/// that does. A justification by an interface holds as written; one by
/// speed holds where its benchmark is `in_repository` and it says what
/// the benchmark measured.
fn justifications(words: &str, in_repository: &dyn Fn(&str) -> bool) -> Vec<Option<String>> {
    let by_interface = each_named(words, INTERFACE).map(|_| None);
    let by_speed = each_named(words, SPEED).map(|(benchmark, measured)| {
        if !(is_a_benchmark(benchmark) && in_repository(benchmark)) {
            Some(format!(
                "names the benchmark `{benchmark}`, which is no file under a `benches` directory of the repository"
            ))
        } else if !measured.chars().any(char::is_alphanumeric) {
            Some(format!("does not say what `{benchmark}` measured"))
        } else {
            None
        }
    });
    by_interface.chain(by_speed).collect()
}

/// Why `words` do not justify the place they are beside, or nothing
/// where they do: one justification that holds is enough.
fn refused(words: &str, in_repository: &dyn Fn(&str) -> bool) -> Option<String> {
    let found = justifications(words, in_repository);
    match found.first() {
        None => Some("has no justification beside it".to_owned()),
        Some(_) if found.iter().any(Option::is_none) => None,
        Some(first) => first.clone(),
    }
}

/// Each place in `source` that mutates with no justification that
/// holds, as its line, what it is and what is wrong, in the order of
/// the lines. Text inside a string or a comment is not code and holds
/// no place.
fn unjustified(source: &str, in_repository: &dyn Fn(&str) -> bool) -> Vec<String> {
    let tree = common::parse_rust(source);
    let comments = comments(&tree, source);
    common::nodes(tree.root_node())
        .into_iter()
        .filter_map(|node| place(node, source))
        .filter_map(|place| {
            let words = std::iter::once(place.row)
                .chain(place.declared)
                .unique()
                .map(|row| beside(&comments, row))
                .join(" ");
            let reason = refused(&words, in_repository)?;
            Some(format!("{}: {} {reason}", place.row + 1, place.what))
        })
        .unique()
        .collect()
}

/// What is wrong in `files`, path to text, given the list `not_yet` of
/// those not held to the rule: each unjustified place in a file the
/// list does not name, and each name on the list that is no file or is
/// a file with nothing wrong in it.
fn faults(
    files: &BTreeMap<String, String>,
    not_yet: &[&str],
    in_repository: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let listed: BTreeSet<&str> = not_yet.iter().copied().collect();
    let places = files
        .iter()
        .filter(|(path, _)| !listed.contains(path.as_str()))
        .flat_map(|(path, text)| {
            unjustified(text, in_repository)
                .into_iter()
                .map(move |fault| format!("{path}:{fault}"))
        });
    let names = listed.iter().filter_map(|name| match files.get(*name) {
        None => Some(format!(
            "{name}: the list of files not yet in line names it, and it is not a file that is read"
        )),
        Some(text) if unjustified(text, in_repository).is_empty() => Some(format!(
            "{name}: the list of files not yet in line names it, and it holds to the rule: take it off the list"
        )),
        Some(_) => None,
    });
    places.chain(names).collect()
}

/// The workspace's Rust source at `root`, path from the root to text:
/// every `.rs` file of every crate, its tests among them.
fn workspace(root: &Path) -> BTreeMap<String, String> {
    common::rust_sources(&root.join("crates"))
        .into_iter()
        .map(|path| {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .join("/");
            (name, std::fs::read_to_string(&path).unwrap())
        })
        .collect()
}

/// A benchmark that is in the repository, for the planted sources.
fn kept(path: &str) -> bool {
    path == "crates/ris/benches/sorting.rs"
}

/// A mutable binding with nothing beside it fails, and says where.
#[test]
fn a_mutable_binding_with_no_justification_fails() {
    let planted = "\
fn count() -> u8 {
    let mut n = 0;
    n += 1;
    n
}
";
    assert_eq!(
        unjustified(planted, &kept),
        ["2: a binding declared mutable has no justification beside it"]
    );
}

/// Every route the rule names is found: a binding, a parameter, a
/// mutable reference in what the code writes, and a cell, a lock or an
/// atomic, and a borrow of a value made in place. A borrow of a
/// binding, of its field, of its index or through its dereference, a
/// `use` line, a string and a comment are not.
#[test]
fn each_route_of_mutation_is_found() {
    let planted = r#"
use std::sync::Mutex;
static mut COUNT: u8 = 0;
struct Held<'a> {
    count: &'a mut u8,
    cell: Cell<u8>,
}
impl Held<'_> {
    fn change(&mut self) {}
    fn take(mut self) {}
    fn give(&self, mut a: u8) {}
    fn lend(&self, b: &mut u8) {}
    fn back(&self) -> &mut u8 {}
}
fn body(o: Option<u8>) {
    let (mut y, z) = (1, 2);
    let r = &mut y;
    let f = |mut q: u8| q;
    if let Some(mut v) = o {}
    match o {
        Some(ref mut v) => {}
        None => {}
    }
    for mut i in 0..3 {}
    let n = AtomicUsize::new(0);
    let lock = std::sync::Mutex::new(0);
    let all = vec![&mut y];
    given! { let mut inner = 0; }
    // let mut in_a_comment = 0;
    let s = "let mut in_a_string = Mutex::new(0);";
    let o = take(&mut Vec::new());
    let p = take(&mut y.field);
    let q = take(&mut y[0]);
    let d = take(&mut *r);
    given!(&mut make());
    given!(&mut y.field[0], &mut *r);
    given!(&mut Vec::new());
}
"#;
    let found: Vec<String> = unjustified(planted, &kept)
        .into_iter()
        .map(|fault| {
            fault
                .trim_end_matches(" has no justification beside it")
                .to_owned()
        })
        .collect();
    assert_eq!(
        found,
        [
            "3: a binding declared mutable",
            "5: a mutable reference",
            "6: a use of `Cell`",
            "9: a mutable reference",
            "10: a parameter declared mutable",
            "11: a parameter declared mutable",
            "12: a mutable reference",
            "13: a mutable reference",
            "16: a binding declared mutable",
            "18: a parameter declared mutable",
            "19: a binding declared mutable",
            "21: a binding declared mutable",
            "24: a binding declared mutable",
            "25: a use of `AtomicUsize`",
            "26: a use of `Mutex`",
            "28: a `mut` in what a macro is given",
            "31: a mutable reference to a value made in place",
            "35: a mutable reference to a value made in place",
            "37: a mutable reference to a value made in place",
        ]
    );
}

/// A borrow in what a macro is given is read from its tokens, and each
/// example the opening comment gives is read as the comment says: the
/// first list is passed over and the second is found.
#[test]
fn a_borrow_given_to_a_macro_is_read_from_its_tokens() {
    let found = |tokens: &str| {
        !unjustified(&format!("fn f() {{\n    given!({tokens});\n}}\n"), &kept).is_empty()
    };
    let passed_over = [
        "&mut y",
        "&mut y.field[0]",
        "&mut self.field",
        "&mut *r",
        "&mut Vec<u8>",
        "&mut dyn Write",
    ];
    let reported = [
        "&mut make()",
        "&mut Vec::new()",
        "&mut [u8]",
        "&mut u8",
        "&mut std::fmt::Formatter",
        "&mut Point { x: 1 }",
        "&mut vec![0]",
    ];
    let wrongly_found: Vec<&str> = passed_over.into_iter().filter(|t| found(t)).collect();
    let wrongly_passed: Vec<&str> = reported.into_iter().filter(|t| !found(t)).collect();
    assert_eq!(
        (wrongly_found, wrongly_passed),
        (Vec::new(), Vec::new()),
        "found where it should be passed over, and passed over where it should be found"
    );
}

/// A justification by speed passes where its benchmark is in the
/// repository and it says what was measured, and fails where the
/// benchmark is not there, is not under a `benches` directory, or
/// nothing is said of what it measured.
#[test]
fn a_justification_by_speed_names_a_benchmark_that_exists() {
    let with = |comment: &str| format!("fn f() {{\n    // {comment}\n    let mut n = 0;\n}}\n");
    let measured = "Mutable for speed: `crates/ris/benches/sorting.rs` measured \
                    sorting in place at a third of the time of `sorted`.";
    assert_eq!(unjustified(&with(measured), &kept), [""; 0]);
    assert_eq!(
        unjustified(&with(measured), &|_| false),
        [
            "3: a binding declared mutable names the benchmark `crates/ris/benches/sorting.rs`, \
             which is no file under a `benches` directory of the repository"
        ]
    );
    assert_eq!(
        unjustified(
            &with("Mutable for speed: `crates/ris/src/lib.rs` measured it."),
            &|_| true
        ),
        [
            "3: a binding declared mutable names the benchmark `crates/ris/src/lib.rs`, \
             which is no file under a `benches` directory of the repository"
        ]
    );
    assert_eq!(
        unjustified(
            &with("Mutable for speed: `crates/ris/benches/sorting.rs`."),
            &kept
        ),
        [
            "3: a binding declared mutable does not say what `crates/ris/benches/sorting.rs` measured"
        ]
    );
    assert_eq!(
        unjustified(&with("Quicker this way."), &kept),
        ["3: a binding declared mutable has no justification beside it"]
    );
}

/// A justification stands on the place's own line, in the comment lines
/// directly above it, or directly above the declaration it is part of,
/// and may run over several lines. One that is further off, or above a
/// function for a place in its body, justifies nothing.
#[test]
fn a_justification_stands_beside_its_place() {
    let planted = r#"
impl fmt::Display for Name {
    // Mutable by interface: `std::fmt::Display` hands its implementer
    // a mutable formatter.
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        Ok(())
    }
}
fn wait(child: Child) {
    let mut child = child; // Mutable by interface: `std::process::Child` is waited on through `&mut self`.
    /* Mutable by
     * interface: `std::process::Child` again. */
    let mut other = child;
    // Mutable by interface: `std::process::Child`, said too early.
    let between = 0;
    let mut late = other;
}
// Mutable by interface: `std::process::Child`, said of the function.
fn body(child: Child) {
    let mut inside = child;
}
"#;
    assert_eq!(
        unjustified(planted, &kept),
        [
            "19: a binding declared mutable has no justification beside it",
            "23: a binding declared mutable has no justification beside it",
        ]
    );
}

/// The list of files not yet in line only shrinks: a file it names is
/// not held to the rule, and a name on it fails where the file has
/// nothing to justify or is not there. A file it does not name is held.
#[test]
fn the_list_names_only_files_with_something_to_justify() {
    let files: BTreeMap<String, String> = [
        ("crates/a/src/old.rs", "fn f() { let mut n = 0; }\n"),
        ("crates/a/src/new.rs", "fn f() { let mut n = 0; }\n"),
        ("crates/a/src/clean.rs", "fn f() { let n = 0; }\n"),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text.to_owned()))
    .collect();
    assert_eq!(
        faults(&files, &["crates/a/src/old.rs"], &kept),
        ["crates/a/src/new.rs:1: a binding declared mutable has no justification beside it"]
    );
    assert_eq!(
        faults(
            &files,
            &[
                "crates/a/src/old.rs",
                "crates/a/src/new.rs",
                "crates/a/src/clean.rs",
                "crates/a/src/gone.rs",
            ],
            &kept
        ),
        [
            "crates/a/src/clean.rs: the list of files not yet in line names it, \
             and it holds to the rule: take it off the list",
            "crates/a/src/gone.rs: the list of files not yet in line names it, \
             and it is not a file that is read",
        ]
    );
}

/// The workspace's own source holds to the rule, outside the files the
/// list names, and the list names nothing it should not.
#[test]
fn the_workspace_justifies_each_mutation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = workspace(&root);
    let found = faults(&files, NOT_YET, &|path| root.join(path).is_file());
    assert!(
        found.is_empty(),
        "{} places break the rule on mutation (docs/project-rules.md):\n{}\n\n{ALLOWED}",
        found.len(),
        found.join("\n")
    );
}
