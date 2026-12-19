//! The tests have one wait and one deadline, stated once: in
//! `crates/ris/src/tests/until.rs`, which the library's unit tests take
//! in as `crate::until` and the integration tests' `common` takes in by
//! its path. A test tree that grows a wait or a deadline of its own fails
//! here, naming where.

use std::path::{Path, PathBuf};

use crate::common;

/// The names the wait and its deadline go by.
const WAIT: [&str; 4] = ["until", "until_some", "until_within", "first_within"];
const THE_DEADLINE: &str = "DEADLINE";

/// The one file that may state them, from the crate's directory.
const ONE: &str = "src/tests/until.rs";

#[test]
fn the_tests_wait_and_its_deadline_are_stated_in_one_file() {
    let krate = Path::new(env!("CARGO_MANIFEST_DIR"));
    let stated: Vec<String> = common::rust_sources(&krate.join("src"))
        .into_iter()
        .chain(common::test_sources())
        .filter(|path| in_a_test_tree(krate, path))
        .flat_map(|path| stated_in(&path))
        .collect();
    let elsewhere: Vec<&String> = stated
        .iter()
        .filter(|place| !place.starts_with(ONE))
        .collect();
    assert!(
        elsewhere.is_empty(),
        "a wait or a deadline stated outside {ONE}, which both test trees share:\n{}",
        elsewhere
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    // And it is stated there: the check reads what it means to.
    for name in WAIT.iter().chain([&THE_DEADLINE]) {
        assert!(
            stated.iter().any(|p| p == &format!("{ONE}: {name}")),
            "{name} is not found in {ONE}: {stated:?}"
        );
    }
}

/// Whether `path` is a test's: under the tests directory, or a unit
/// test's file under a `tests` directory in the source.
fn in_a_test_tree(krate: &Path, path: &Path) -> bool {
    path.strip_prefix(krate)
        .is_ok_and(|rel| rel.components().any(|c| c.as_os_str() == "tests"))
}

/// Each free function named for the wait and each constant named for
/// the deadline that `path` states, as `<path from the crate>: <name>`.
/// A method of that name is a test's own helper on its own value, which
/// waits through the shared wait or under the shared deadline, and is
/// not counted.
fn stated_in(path: &PathBuf) -> Vec<String> {
    let source = std::fs::read_to_string(path).unwrap();
    let tree = common::parse_rust(&source);
    let shown = path
        .strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(path)
        .display()
        .to_string();
    common::nodes(tree.root_node())
        .into_iter()
        .filter_map(|node| {
            let name = node.child_by_field_name("name")?;
            let name = name.utf8_text(source.as_bytes()).ok()?;
            let named = match node.kind() {
                "function_item" => WAIT.contains(&name) && !in_an_impl(node),
                "const_item" => name == THE_DEADLINE,
                _ => false,
            };
            named.then(|| format!("{shown}: {name}"))
        })
        .collect()
}

/// Whether `node` stands in the body of an `impl`.
fn in_an_impl(node: tree_sitter::Node) -> bool {
    node.parent()
        .and_then(|body| body.parent())
        .is_some_and(|item| item.kind() == "impl_item")
}
