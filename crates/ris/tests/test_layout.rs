//! Tests live in their own files: no source file in the workspace holds
//! an inline test module, so a source file's diff shows only behaviour.
//! A unit test's module is a file under a `tests` directory beside the
//! source it tests, declared from the source file by a `mod` line.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::common;

/// Workspace source or unit-test files, according to whether the path
/// below the crate's source root passes through a tests directory.
fn files_under(crates: &Path, tests: bool) -> Vec<PathBuf> {
    fs::read_dir(crates)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("src"))
        .filter(|src| src.is_dir())
        .flat_map(|src| {
            common::sources_under(&src, |_| true)
                .into_iter()
                .filter(move |path| {
                    path.strip_prefix(&src)
                        .unwrap()
                        .iter()
                        .any(|part| part == "tests")
                        == tests
                })
        })
        .collect()
}

/// A positive test identifier in the cfg token tree, outside not groups.
fn gates_tests(node: tree_sitter::Node, text: &str) -> bool {
    match node.kind() {
        "identifier" => &text[node.byte_range()] == "test",
        "token_tree" => {
            !node
                .prev_named_sibling()
                .is_some_and(|n| &text[n.byte_range()] == "not")
                && (0..)
                    .map_while(|i| node.named_child(i))
                    .any(|n| gates_tests(n, text))
        }
        _ => false,
    }
}

fn inline_test_modules(text: &str) -> Vec<usize> {
    let tree = common::parse_rust(text);
    common::nodes(tree.root_node())
        .into_iter()
        .filter(|node| {
            node.kind() == "mod_item"
                && node.child_by_field_name("body").is_some()
                && std::iter::successors(node.prev_named_sibling(), |n| n.prev_named_sibling())
                    .take_while(|n| {
                        matches!(
                            n.kind(),
                            "attribute_item" | "line_comment" | "block_comment"
                        )
                    })
                    .filter_map(|n| n.named_child(0))
                    .any(|attr| {
                        attr.kind() == "attribute"
                            && attr
                                .named_child(0)
                                .is_some_and(|name| &text[name.byte_range()] == "cfg")
                            && attr
                                .child_by_field_name("arguments")
                                .is_some_and(|args| gates_tests(args, text))
                    })
        })
        .map(|node| node.start_position().row + 1)
        .collect()
}

#[test]
fn no_source_file_holds_an_inline_test_module() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let files = files_under(&crates, false);
    assert!(
        files.len() >= 20,
        "only {} source files found; is the workspace there?",
        files.len()
    );
    let inline: Vec<_> = files
        .iter()
        .flat_map(|file| {
            let text = fs::read_to_string(file).unwrap();
            let name = file.strip_prefix(&crates).unwrap().display().to_string();
            inline_test_modules(&text)
                .into_iter()
                .map(move |line| format!("{name}:{line}"))
        })
        .collect();
    assert!(
        inline.is_empty(),
        "inline test modules, which belong in a file under tests/ beside the source: {inline:?}"
    );
}

#[test]
fn the_map_leaves_out_every_unit_test_file_by_default() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = files_under(&root.join("crates"), true);
    assert!(
        files.len() >= 20,
        "only {} unit test files found; is the workspace there?",
        files.len()
    );
    let patterns = ris::config::default_map_tests();
    for file in &files {
        // As git names it: relative to the repository root, `/` between segments.
        let rel = file.strip_prefix(&root).unwrap();
        let parts: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
        let path = parts.join("/");
        assert!(
            patterns.iter().any(|p| ris::map::glob(p, &path)),
            "{path} is a unit test file the map's default tests pattern misses"
        );
    }
}

/// The modules of the test program: each `.rs` file beside its root,
/// and each directory there that holds a `mod.rs`, by name.
fn test_modules(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            if path.is_dir() {
                path.join("mod.rs").is_file()
            } else {
                path.extension().is_some_and(|e| e == "rs")
                    && path.file_name().is_some_and(|n| n != "integration.rs")
            }
        })
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect()
}

/// The modules `root` declares, one `mod name;` a line.
fn declared_modules(root: &str) -> BTreeSet<String> {
    root.lines()
        .filter_map(|line| line.strip_prefix("mod ")?.strip_suffix(';'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_test_program_declares_every_file_beside_it() {
    let dir = common::tests_dir();
    let declared = declared_modules(&fs::read_to_string(dir.join("integration.rs")).unwrap());
    let present = test_modules(&dir);
    assert!(
        present.contains("common") && present.len() > 1,
        "the test files are read: {present:?}"
    );
    let undeclared: Vec<_> = present.difference(&declared).collect();
    let missing: Vec<_> = declared.difference(&present).collect();
    assert!(
        undeclared.is_empty() && missing.is_empty(),
        "tests/integration.rs and the files beside it disagree: not declared, so never \
         compiled or run: {undeclared:?}; declared with no file: {missing:?}"
    );
}

#[test]
fn the_scan_finds_an_inline_module_and_passes_a_declared_one() {
    // Assembled from pieces so this file does not itself read as holding one.
    let attr = "#[cfg(test)]";
    let inline = format!("fn a() {{}}\n\n{attr}\nmod tests {{\n    use super::*;\n}}\n");
    assert_eq!(inline_test_modules(&inline), vec![4]);
    let declared = format!("fn a() {{}}\n\n{attr}\n#[path = \"tests/a.rs\"]\nmod tests;\n");
    assert!(inline_test_modules(&declared).is_empty());
    let gated_item = format!("{attr}\nfn only_in_tests() {{}}\n");
    assert!(inline_test_modules(&gated_item).is_empty());

    // Opened on the attribute's own line.
    let one_line = format!("fn a() {{}}\n{attr} mod tests {{\n    use super::*;\n}}\n");
    assert_eq!(inline_test_modules(&one_line), vec![2]);
    let one_line_declared = format!("{attr} mod tests;\nmod other {{}}\n");
    assert!(inline_test_modules(&one_line_declared).is_empty());

    // Under a condition that names test among others, with a
    // visibility, and past a comment and another attribute.
    let cfg = |predicate: &str| format!("#[{}({predicate})]", "cfg");
    let all = format!(
        "{}\nmod tests {{\n}}\n",
        cfg("all(test, feature = \"slow\")")
    );
    assert_eq!(inline_test_modules(&all), vec![2]);
    let any = format!(
        "fn a() {{}}\n{}\n// helpers\n#[allow(dead_code)]\npub(crate) mod support {{\n}}\n",
        cfg("any(test, debug_assertions)")
    );
    assert_eq!(inline_test_modules(&any), vec![5]);
    let all_declared = format!(
        "{}\n#[path = \"tests/a.rs\"]\nmod tests;\n",
        cfg("all(test, unix)")
    );
    assert!(inline_test_modules(&all_declared).is_empty());

    // A condition that does not hold under test is not a test module:
    // the opposite of test, and a feature that is only named so.
    let not = format!("{}\nmod real {{\n}}\n", cfg("not(test)"));
    assert!(inline_test_modules(&not).is_empty());
    let nested_not = format!(
        "{}\nmod real {{\n}}\n",
        cfg("all(unix, not(any(test, windows)))")
    );
    assert!(inline_test_modules(&nested_not).is_empty());
    let feature = format!("{}\nmod extra {{\n}}\n", cfg("feature = \"test\""));
    assert!(inline_test_modules(&feature).is_empty());
    let other = format!("{}\nmod unix_only {{\n}}\n", cfg("unix"));
    assert!(inline_test_modules(&other).is_empty());

    // Two in one file are both found.
    let two = format!("{inline}{one_line}");
    assert_eq!(inline_test_modules(&two), vec![4, 8]);
}
