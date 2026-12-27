//! What a release tag carries beside the code, held to the workspace's
//! manifest: the text of each licence the manifest declares, and a
//! changelog entry for the version it gives. The manifest is the one
//! statement of the licence and the version; the files at the root are
//! held in agreement with it here.

use std::fs;
use std::path::{Path, PathBuf};

/// The repository's root, from the crate this build was made from.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `[workspace.package]` table of the workspace's manifest.
fn package() -> toml::Table {
    let manifest: toml::Table = fs::read_to_string(root().join("Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    manifest["workspace"]["package"].as_table().unwrap().clone()
}

/// The file at the root that holds a licence's text, by the convention
/// for a work under several licences: `LICENSE-` and the licence's
/// identifier up to its version, in capitals (`Apache-2.0` is in
/// `LICENSE-APACHE`).
fn licence_file(id: &str) -> String {
    let family = id.split('-').next().unwrap_or(id);
    format!("LICENSE-{}", family.to_uppercase())
}

#[test]
fn a_licence_s_file_is_named_for_its_identifier_without_the_version() {
    assert_eq!(licence_file("MIT"), "LICENSE-MIT");
    assert_eq!(licence_file("Apache-2.0"), "LICENSE-APACHE");
}

#[test]
fn each_licence_the_workspace_declares_has_its_text_at_the_root() {
    let package = package();
    let declared = package["license"].as_str().unwrap();
    for id in declared.split(" OR ") {
        let file = licence_file(id);
        let text = fs::read_to_string(root().join(&file))
            .unwrap_or_else(|e| panic!("{file}, for the declared licence {id}: {e}"));
        assert!(
            text.contains("the osiris authors"),
            "{file} gives its copyright to the osiris authors"
        );
    }
}

#[test]
fn the_changelog_has_an_entry_for_the_workspace_s_version() {
    let package = package();
    let version = package["version"].as_str().unwrap();
    let changelog = fs::read_to_string(root().join("CHANGELOG.md")).unwrap();
    let heading = format!("## {version}");
    assert!(
        changelog.lines().any(|line| line == heading),
        "CHANGELOG.md has no line `{heading}`"
    );
}
