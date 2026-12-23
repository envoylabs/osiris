//! How files connect in TypeScript, Go and Clojure, for `ris map`: each
//! a [`Language`] beside Rust's, so a file of these languages has edges
//! to the files it imports and counts the files that import it.
//!
//! Each reads a file's imports from its syntax tree
//! ([`crate::syntax::parse`]) and finds the file they name in the tree:
//!
//! - TypeScript: a relative module specifier (`./store`, `../wire.js`)
//!   is a file beside the importer, with or without its extension, or a
//!   directory's `index` file. A package name is no file of the tree.
//! - Go: an import path under a module that a `go.mod` in the tree
//!   declares is that module's directory, and the edges go to every Go
//!   file in it.
//! - Clojure: a required namespace is every file whose `ns` form
//!   declares it.
//!
//! A file touches the outside when a name it uses, or a module it
//! imports, is one of the language's shipped effect patterns
//! ([`crate::syntax::default_effects`]), as Rust's scan does with its
//! own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use itertools::Itertools;

use crate::map::{Language, Scan, Tree, language_of};
use crate::syntax::{self, Parsed};

/// The parse of every file of `language` in `tree`.
fn parsed<'t>(language: &str, tree: &'t Tree) -> Vec<(&'t String, Parsed)> {
    tree.iter()
        .filter(|(path, _)| language_of(path) == Some(language))
        .filter_map(|(path, text)| Some((path, syntax::parse(language, path, text)?)))
        .collect()
}

/// The kinds of effect `parsed` shows: a name it uses or a module it
/// imports that a pattern covers.
fn external(language: &str, parsed: &Parsed) -> BTreeSet<&'static str> {
    let patterns = syntax::default_effects(language);
    let names = parsed
        .references
        .iter()
        .map(|r| r.name.as_str())
        .chain(parsed.imports.iter().map(String::as_str));
    names
        .flat_map(|name| {
            patterns
                .iter()
                .filter(move |(pattern, _)| syntax::matches(pattern, name))
                .map(|(_, kind)| *kind)
        })
        .collect()
}

/// The directory a path is in; empty at the root.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// `rel` taken from `dir`, with `.` and `..` worked out; `None` when it
/// climbs above the root.
fn resolve(dir: &str, rel: &str) -> Option<String> {
    let parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    let resolved = rel.split('/').try_fold(parts, |parts, seg| match seg {
        "" | "." => Some(parts),
        ".." => parts.split_last().map(|(_, rest)| rest.to_vec()),
        s => Some([parts.as_slice(), &[s]].concat()),
    })?;
    Some(resolved.join("/"))
}

/// TypeScript: relative imports, resolved as a bundler or `tsc` does.
pub struct TypeScript;

/// What a TypeScript module may be written as, after its stem.
const TS_EXTENSIONS: &[&str] = &[".ts", ".tsx", ".d.ts", ".js", ".jsx", ".mjs", ".cjs"];

impl TypeScript {
    /// The file a relative specifier from `file` names, if it is in
    /// `tree`.
    fn target(file: &str, spec: &str, tree: &Tree) -> Option<String> {
        // `.` and `..` alone are a directory, read for its index.
        let relative = matches!(spec, "." | "..");
        if !relative && !spec.starts_with("./") && !spec.starts_with("../") {
            return None;
        }
        let base = resolve(parent(file), spec)?;
        // Written with the extension of what it compiles to (`./wire.js`
        // for `wire.ts`), or of itself.
        let stem = [".js", ".jsx", ".mjs", ".cjs"]
            .iter()
            .find_map(|e| base.strip_suffix(e));
        let compiled = stem
            .into_iter()
            .flat_map(|stem| [".ts", ".tsx", ".mts", ".cts"].map(|e| format!("{stem}{e}")));
        let index = if base.is_empty() {
            "index".to_owned()
        } else {
            format!("{base}/index")
        };
        let written = TS_EXTENSIONS.iter().map(|e| format!("{base}{e}"));
        let indexed = TS_EXTENSIONS.iter().map(|e| format!("{index}{e}"));
        std::iter::once(base.clone())
            .chain(compiled)
            .chain(written)
            .chain(indexed)
            .find(|c| tree.contains_key(c))
    }
}

impl Language for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn scan(&self, tree: &Tree) -> BTreeMap<String, Scan> {
        parsed(self.name(), tree)
            .into_iter()
            .map(|(file, parsed)| {
                let edges = parsed
                    .imports
                    .iter()
                    .filter_map(|spec| Self::target(file, spec, tree))
                    .filter(|to| to != file)
                    .map(|to| (to, "import"))
                    .collect();
                let scan = Scan {
                    external: external(self.name(), &parsed),
                    edges,
                };
                (file.clone(), scan)
            })
            .collect()
    }
}

/// Go: import paths under the tree's own modules.
pub struct Go;

impl Go {
    /// Each `go.mod` in the tree: its directory, and the module path it
    /// declares.
    fn modules(tree: &Tree) -> Vec<(String, String)> {
        tree.iter()
            .filter(|(path, _)| path.rsplit('/').next() == Some("go.mod"))
            .filter_map(|(path, text)| {
                let module = text.lines().find_map(|l| {
                    let rest = l.trim().strip_prefix("module")?;
                    rest.starts_with(char::is_whitespace)
                        .then(|| rest.trim().trim_matches('"').to_owned())
                })?;
                Some((parent(path).to_owned(), module))
            })
            .collect()
    }

    /// The directory in the tree an import path names, if a module of
    /// the tree holds it.
    fn directory(path: &str, modules: &[(String, String)]) -> Option<String> {
        modules.iter().find_map(|(dir, module)| {
            let rest = if path == module {
                ""
            } else {
                path.strip_prefix(module.as_str())?.strip_prefix('/')?
            };
            resolve(dir, rest)
        })
    }
}

impl Language for Go {
    fn name(&self) -> &'static str {
        "go"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &["go.mod"]
    }

    fn scan(&self, tree: &Tree) -> BTreeMap<String, Scan> {
        let modules = Self::modules(tree);
        // The Go files of each directory, a package's files.
        let packages: HashMap<&str, Vec<&String>> = tree
            .keys()
            .filter(|p| language_of(p) == Some("go"))
            .map(|path| (parent(path), path))
            .into_group_map();
        parsed(self.name(), tree)
            .into_iter()
            .map(|(file, parsed)| {
                let edges = parsed
                    .imports
                    .iter()
                    .filter_map(|import| Self::directory(import, &modules))
                    .flat_map(|dir| packages.get(dir.as_str()).cloned().unwrap_or_default())
                    .filter(|to| *to != file)
                    .map(|to| (to.clone(), "import"))
                    .collect();
                let scan = Scan {
                    external: external(self.name(), &parsed),
                    edges,
                };
                (file.clone(), scan)
            })
            .collect()
    }
}

/// Clojure: required namespaces, by the `ns` forms that declare them.
pub struct Clojure;

impl Language for Clojure {
    fn name(&self) -> &'static str {
        "clojure"
    }

    fn scan(&self, tree: &Tree) -> BTreeMap<String, Scan> {
        let files = parsed(self.name(), tree);
        let declared: HashMap<&str, Vec<&String>> = files
            .iter()
            .filter_map(|(file, parsed)| Some((parsed.namespace.as_deref()?, *file)))
            .into_group_map();
        files
            .iter()
            .map(|(file, parsed)| {
                let edges = parsed
                    .imports
                    .iter()
                    .flat_map(|ns| declared.get(ns.as_str()).into_iter().flatten())
                    .filter(|to| **to != *file)
                    .map(|to| ((*to).clone(), "require"))
                    .collect();
                let scan = Scan {
                    external: external(self.name(), parsed),
                    edges,
                };
                ((*file).clone(), scan)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/connect.rs"]
mod tests;
