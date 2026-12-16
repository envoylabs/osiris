//! The tests' own sources, for the tests that read them for a rule
//! every test keeps.

use std::fs;
use std::path::{Path, PathBuf};

/// The directory of the tests.
pub fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Every `.rs` file under the tests, sorted, leaving out the fixtures,
/// which are sources of other projects the tests read and never run.
pub fn test_sources() -> Vec<PathBuf> {
    let mut found = sources(&tests_dir());
    found.sort();
    found
}

fn sources(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "fixtures") {
                    sources(&path)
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

/// `source` parsed as Rust.
pub fn parse_rust(source: &str) -> tree_sitter::Tree {
    // The parser is set up and run through `&mut self`: tree-sitter
    // offers no other way.
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    parser.parse(source, None).unwrap()
}
