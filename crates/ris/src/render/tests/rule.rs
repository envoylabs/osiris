//! The rule of the render module, held over this repository's own
//! source as the map reads it: no function under the module has an
//! effect of its own, and none calls a function that has one.

use std::collections::BTreeMap;
use std::path::Path;

use crate::map::{Graph, Locals, Tree, glob, language_of};

/// The module, as a path from the repository's root.
const MODULE: &str = "crates/ris/src/render/";

/// Read the file at `rel` under `root` into `tree`, or every Rust file
/// and manifest below it when it is a directory. `rel` is the path from
/// the repository's root, as git names it.
fn collect(root: &Path, rel: &str, tree: &mut Tree) {
    let at = root.join(rel);
    if at.is_dir() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            collect(root, &format!("{rel}/{name}"), tree);
        }
    } else if rel.ends_with(".rs") || rel.ends_with("Cargo.toml") {
        tree.insert(rel.to_owned(), std::fs::read_to_string(&at).unwrap());
    }
}

/// This repository's source: each package's manifest and the Rust files
/// under its `src`, with the workspace's manifest.
fn source() -> Tree {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut tree = Tree::new();
    collect(&root, "Cargo.toml", &mut tree);
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        collect(&root, &format!("crates/{name}/Cargo.toml"), &mut tree);
        collect(&root, &format!("crates/{name}/src"), &mut tree);
    }
    tree
}

/// Each function under the render module that breaks its rule in
/// `tree`, tests left out as the map leaves them: one with an effect of
/// its own, and one that calls a function with an effect, each said in
/// a line.
fn offenders(tree: &Tree) -> Vec<String> {
    let config = crate::config::MapConfig::default();
    let files: BTreeMap<String, (&'static str, crate::syntax::Parsed)> = tree
        .iter()
        .filter(|(path, _)| !config.tests.iter().any(|t| glob(t, path)))
        .filter_map(|(path, text)| {
            let language = language_of(path)?;
            let parsed = crate::syntax::parse(language, path, text)?;
            Some((path.clone(), (language, parsed)))
        })
        .collect();
    let graph = Graph::new(&files, &Locals::of(tree, &files), &config);
    let rendering: Vec<(String, crate::syntax::Function)> = files
        .iter()
        .filter(|(path, _)| path.starts_with(MODULE))
        .flat_map(|(path, (_, parsed))| {
            parsed
                .functions
                .iter()
                .map(move |f| (path.clone(), f.clone()))
        })
        .collect();
    let mut found = Vec::new();
    for node in graph
        .around(&rendering, tree, &BTreeMap::new())
        .functions
        .iter()
        .filter(|n| n.direct && n.path.starts_with(MODULE))
    {
        found.push(format!(
            "{} in {} has an effect of its own: {}",
            node.name,
            node.path,
            node.effects.join(", ")
        ));
    }
    for (path, f) in &rendering {
        let (_, steps, _) = graph.reach(path, f);
        for step in steps.iter().filter(|s| s.direction == "triggers") {
            found.push(format!(
                "{} in {path} calls {} in {}, which has an effect: {}",
                f.name,
                step.function,
                step.path,
                step.effects.join(", ")
            ));
        }
    }
    found
}

#[test]
fn nothing_under_the_render_module_has_an_effect_or_calls_a_function_that_has() {
    let tree = source();
    // The module is there to be read, a file for each output.
    for file in ["mod.rs", "report.rs", "summary.rs", "show.rs", "brief.rs"] {
        assert!(
            tree.contains_key(&format!("{MODULE}{file}")),
            "{MODULE}{file} is not in the source read"
        );
    }
    let found = offenders(&tree);
    assert!(
        found.is_empty(),
        "the render module builds text and JSON from loaded state and does nothing else:\n{}",
        found.join("\n")
    );
}

/// The falsifier: the same source with a function that writes a file,
/// and one that calls it, planted under the module. Both are found, and
/// a function beside them that does neither is not.
#[test]
fn an_effect_planted_under_the_render_module_is_found() {
    let mut tree = source();
    let planted = format!("{MODULE}planted.rs");
    tree.insert(
        planted.clone(),
        "pub fn writes_a_file(text: &str) {\n    std::fs::write(\"out.txt\", text).unwrap();\n}\n\n\
         pub fn calls_the_writer(text: &str) {\n    writes_a_file(text);\n}\n\n\
         pub fn only_counts(text: &str) -> usize {\n    text.len()\n}\n"
            .to_owned(),
    );
    let found = offenders(&tree);
    assert_eq!(
        found,
        [
            format!("writes_a_file in {planted} has an effect of its own: filesystem"),
            format!(
                "calls_the_writer in {planted} calls writes_a_file in {planted}, \
                 which has an effect: filesystem"
            ),
        ],
        "{found:#?}"
    );
}
