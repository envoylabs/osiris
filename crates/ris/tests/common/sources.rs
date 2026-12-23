//! The tests' own sources, for the tests that read them for a rule
//! every test keeps.

use std::fs;
use std::path::{Path, PathBuf};

use itertools::Itertools;

/// The directory of the tests.
pub fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Every `.rs` file under the tests, as [`rust_sources`] gives them.
pub fn test_sources() -> Vec<PathBuf> {
    rust_sources(&tests_dir())
}

/// Every `.rs` file under `dir`, sorted, leaving out the fixtures,
/// which are sources of other projects the tests read and never run.
pub fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    sources_under(dir, |path| {
        path.file_name().is_some_and(|n| n != "fixtures")
    })
    .into_iter()
    .sorted()
    .collect()
}

/// Rust files under `dir`, descending into the selected directories.
pub fn sources_under(dir: &Path, descend: fn(&Path) -> bool) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                if descend(&path) {
                    sources_under(&path, descend)
                } else {
                    Vec::new()
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                vec![path]
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// How a call names what it calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Called {
    /// As a method of a value: `child.wait()`.
    Method,
    /// As a function by its path, which is given without the name:
    /// `std::process::Child::wait(&mut child)` has `std::process::Child`.
    Path(String),
    /// By a bare name: `wait()`.
    Bare,
}

/// A call in a source: the line it starts on, the name it calls, how it
/// names it, and how many arguments it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub line: usize,
    pub name: String,
    pub called: Called,
    pub arguments: usize,
}

/// Every call in `source`, in the order they start. Text inside a
/// string or a comment is not code and holds no call.
pub fn calls(source: &str) -> Vec<Call> {
    let tree = parse_rust(source);
    nodes(tree.root_node())
        .into_iter()
        .filter(|node| node.kind() == "call_expression")
        .filter_map(|node| call(node, source))
        .collect()
}

/// `node` and every node under it, in the order they start.
pub fn nodes(node: tree_sitter::Node) -> Vec<tree_sitter::Node> {
    std::iter::once(node)
        .chain(
            (0..node.child_count())
                .filter_map(|i| node.child(i))
                .flat_map(nodes),
        )
        .collect()
}

/// The call the `call_expression` node `node` of `source` is.
fn call(node: tree_sitter::Node, source: &str) -> Option<Call> {
    let text = |n: tree_sitter::Node| source[n.byte_range()].to_owned();
    let function = node.child_by_field_name("function")?;
    let (name, called) = match function.kind() {
        "field_expression" => (function.child_by_field_name("field")?, Called::Method),
        "scoped_identifier" => (
            function.child_by_field_name("name")?,
            Called::Path(function.child_by_field_name("path").map(text)?),
        ),
        "identifier" => (function, Called::Bare),
        _ => return None,
    };
    Some(Call {
        line: node.start_position().row + 1,
        name: text(name),
        called,
        arguments: node.child_by_field_name("arguments")?.named_child_count(),
    })
}

/// `source` parsed as Rust.
pub fn parse_rust(source: &str) -> tree_sitter::Tree {
    // Mutable by interface: `tree_sitter::Parser` is set up and run
    // through `&mut self`, and offers no other way.
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    parser.parse(source, None).unwrap()
}
