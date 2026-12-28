//! The tests' own sources, for the tests that read them for a rule
//! every test keeps.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};

use itertools::{Either, Itertools};

/// This crate's directory.
fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The directory of the tests.
pub fn tests_dir() -> PathBuf {
    crate_dir().join("tests")
}

/// Every `.rs` file under the tests, as [`rust_sources`] gives them.
pub fn test_sources() -> Vec<PathBuf> {
    rust_sources(&tests_dir())
}

/// The test sources, read, each by its name from this crate's
/// directory: `tests/common/run.rs`.
pub fn read_test_sources() -> BTreeMap<String, String> {
    read_from(crate_dir(), &test_sources())
}

/// Every `.rs` file under `dir`, sorted, leaving out the fixtures,
/// which are sources of other projects the tests read and never run.
pub fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "fixtures") {
                    rust_sources(&path)
                } else {
                    Vec::new()
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                vec![path]
            } else {
                Vec::new()
            }
        })
        .sorted()
        .collect()
}

/// `path` as git gives it from `root`: relative to it, with `/` between
/// its parts.
pub fn named_from(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .iter()
        .map(|part| part.to_string_lossy())
        .join("/")
}

/// Each of `files`, read, by its name from `root` ([`named_from`]).
pub fn read_from(root: &Path, files: &[PathBuf]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|path| (named_from(root, path), fs::read_to_string(path).unwrap()))
        .collect()
}

/// What `detect` finds in the text of each of `sources`, a name and a
/// text, beside the name of the source it is found in, in the order of
/// the sources and then of what `detect` gives.
pub fn found_in<N, S, T>(
    sources: impl IntoIterator<Item = (N, S)>,
    detect: impl Fn(&str) -> Vec<T>,
) -> Vec<(String, T)>
where
    N: AsRef<str>,
    S: AsRef<str>,
{
    sources
        .into_iter()
        .flat_map(|(name, text)| {
            let name = name.as_ref().to_owned();
            detect(text.as_ref())
                .into_iter()
                .map(move |found| (name.clone(), found))
        })
        .collect()
}

/// What `detect` finds in each of `sources`, as [`found_in`] gives it,
/// each written `{name}:{what}`: with a line, the place a fault is
/// reported at.
pub fn places<N, S, T>(
    sources: impl IntoIterator<Item = (N, S)>,
    detect: impl Fn(&str) -> Vec<T>,
) -> Vec<String>
where
    N: AsRef<str>,
    S: AsRef<str>,
    T: Display,
{
    found_in(sources, detect)
        .into_iter()
        .map(|(name, found)| format!("{name}:{found}"))
        .collect()
}

/// The workspace's root, two above this crate's directory, in its
/// canonical form.
pub fn workspace_root() -> PathBuf {
    crate_dir().join("../..").canonicalize().unwrap()
}

/// The workspace's crates, each by its directory: the members the
/// workspace's `Cargo.toml` lists, which give each crate by its path and
/// use no pattern.
pub fn workspace_crates() -> Vec<PathBuf> {
    let root = workspace_root();
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    manifest["workspace"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| root.join(member.as_str().unwrap()))
        .collect()
}

/// The `.rs` files of the workspace crates' sources, each crate's `src`
/// as [`rust_sources`] gives it, parted by what each file holds.
pub struct CrateSources {
    /// The files of behaviour.
    pub behaviour: Vec<PathBuf>,
    /// The unit tests' files: those under a `tests` directory below `src`.
    pub unit_tests: Vec<PathBuf>,
}

/// The `.rs` files of the workspace crates' sources ([`CrateSources`]).
pub fn crate_sources() -> CrateSources {
    let (unit_tests, behaviour) = workspace_crates()
        .into_iter()
        .map(|krate| krate.join("src"))
        .flat_map(|src| {
            rust_sources(&src).into_iter().map(move |path| {
                if path
                    .strip_prefix(&src)
                    .unwrap()
                    .iter()
                    .any(|p| p == "tests")
                {
                    Either::Left(path)
                } else {
                    Either::Right(path)
                }
            })
        })
        .partition_map(|path| path);
    CrateSources {
        behaviour,
        unit_tests,
    }
}

/// How a call refers to what it calls.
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
/// refers to it, and how many arguments it gives.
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
