//! The rule of the render module, held over this repository's own
//! source as the map reads it: no function under the module has an
//! effect of its own, and none calls a function that has one.

use std::collections::BTreeMap;
use std::path::Path;

use crate::map::{Graph, Locals, Tree, glob, language_of};

/// The module, as a path from the repository's root.
const MODULE: &str = "crates/ris/src/render/";

/// The file at `rel` under `root` with its text, or every Rust file and
/// manifest below it when it is a directory. `rel` is the path from the
/// repository's root, as git names it.
fn collect(root: &Path, rel: &str) -> Vec<(String, String)> {
    let at = root.join(rel);
    if at.is_dir() {
        std::fs::read_dir(&at)
            .unwrap()
            .flat_map(|entry| {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                collect(root, &format!("{rel}/{name}"))
            })
            .collect()
    } else if rel.ends_with(".rs") || rel.ends_with("Cargo.toml") {
        vec![(rel.to_owned(), std::fs::read_to_string(&at).unwrap())]
    } else {
        vec![]
    }
}

/// The source of the workspace at `root`: each package's manifest and
/// the Rust files under its `src`, with the workspace's manifest. A
/// package is a directory under `crates` with a manifest; any other
/// entry there (a tool's directory, a `.DS_Store`) is not git's and is
/// not read, so what a checkout holds beside its packages changes
/// nothing.
fn source_at(root: &Path) -> Tree {
    let packages = std::fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| root.join("crates").join(name).join("Cargo.toml").is_file())
        .flat_map(|name| {
            [
                format!("crates/{name}/Cargo.toml"),
                format!("crates/{name}/src"),
            ]
        });
    std::iter::once("Cargo.toml".to_owned())
        .chain(packages)
        .flat_map(|rel| collect(root, &rel))
        .collect()
}

/// This repository's source, as [`source_at`] reads it.
fn source() -> Tree {
    source_at(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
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
    let around = graph.around(&rendering, tree, &BTreeMap::new());
    let own = around
        .functions
        .iter()
        .filter(|n| n.direct && n.path.starts_with(MODULE))
        .map(|node| {
            format!(
                "{} in {} has an effect of its own: {}",
                node.name,
                node.path,
                node.effects.join(", ")
            )
        });
    let called = rendering.iter().flat_map(|(path, f)| {
        let (_, steps, _) = graph.reach(path, f);
        steps
            .iter()
            .filter(|s| s.direction == "triggers")
            .map(|step| {
                format!(
                    "{} in {path} calls {} in {}, which has an effect: {}",
                    f.name,
                    step.function,
                    step.path,
                    step.effects.join(", ")
                )
            })
            .collect::<Vec<String>>()
    });
    own.chain(called).collect()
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

/// The source read is the packages' alone: a workspace this test makes,
/// with one package and, beside it under `crates`, a directory with no
/// manifest and a file, reads as the package's two files and the
/// workspace's manifest.
#[test]
fn only_a_package_under_crates_is_read() {
    let root = crate::scratch::dir("render-rule-source");
    std::fs::create_dir_all(root.join("crates/one/src")).unwrap();
    std::fs::create_dir_all(root.join("crates/.tool/writes")).unwrap();
    let put = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    put("Cargo.toml", "[workspace]\n");
    put("crates/one/Cargo.toml", "[package]\nname = \"one\"\n");
    put("crates/one/src/lib.rs", "pub fn one() {}\n");
    put("crates/.DS_Store", "");
    let tree = source_at(&root);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        tree.keys().collect::<Vec<_>>(),
        [
            "Cargo.toml",
            "crates/one/Cargo.toml",
            "crates/one/src/lib.rs"
        ],
    );
}

/// The falsifier: the same source with a function that writes a file,
/// and one that calls it, planted under the module. Both are found, and
/// a function beside them that does neither is not.
#[test]
fn an_effect_planted_under_the_render_module_is_found() {
    let planted = format!("{MODULE}planted.rs");
    let text = "pub fn writes_a_file(text: &str) {\n    std::fs::write(\"out.txt\", text).unwrap();\n}\n\n\
         pub fn calls_the_writer(text: &str) {\n    writes_a_file(text);\n}\n\n\
         pub fn only_counts(text: &str) -> usize {\n    text.len()\n}\n";
    let tree: Tree = source()
        .into_iter()
        .chain([(planted.clone(), text.to_owned())])
        .collect();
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
