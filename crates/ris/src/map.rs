//! `ris map`: the phase's change set drawn over the source code, for
//! the person to read at review.
//!
//! The graph document is the contract (`docs/json.md`): its nodes are
//! the repository's source files, each with the lines the phase added
//! and removed, and its edges are how the code connects. A page
//! (`ris map --html`) draws that document and holds nothing the
//! document does not, so any other renderer draws the same thing.
//!
//! Everything is read from git objects at the phase's tip, never from a
//! checkout: the phase branch is checked out nowhere, and the person's
//! own checkout stays on the main line.
//!
//! How code connects is found per language, behind [`Language`]. Rust's
//! `mod` lines, `use` lines and qualified paths are read by scanning the
//! text; TypeScript's, Go's and Clojure's imports from their syntax
//! trees ([`crate::connect`]). A file of a language with no scanner is
//! still a node, with its diff and no edges.
//!
//! Inside a changed file of Rust, TypeScript, Go or Clojure, the
//! functions the phase changed and the lines that touch the outside are
//! read from its syntax tree ([`crate::syntax`]) and its diff, by
//! [`annotate`]; a file of any other language stays at file level.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::project::{CliError, Loaded, Project};
use crate::render::Output;
use itertools::Itertools;
use ris_core::event::Structure;
use ris_core::ids::{Actor, PhaseId};
use ris_core::primitives::{PhaseState, RiskLevel};
use serde::Serialize;

/// File extensions that are source code, and the language each names.
/// A file with none of these is not a node unless a contract pattern
/// names it.
const SOURCE: &[(&str, &str)] = &[
    ("rs", "rust"),
    ("py", "python"),
    ("js", "javascript"),
    ("mjs", "javascript"),
    ("cjs", "javascript"),
    ("jsx", "javascript"),
    ("ts", "typescript"),
    ("tsx", "typescript"),
    ("go", "go"),
    ("java", "java"),
    ("kt", "kotlin"),
    ("swift", "swift"),
    ("c", "c"),
    ("h", "c"),
    ("cc", "cpp"),
    ("cpp", "cpp"),
    ("hpp", "cpp"),
    ("cs", "csharp"),
    ("rb", "ruby"),
    ("php", "php"),
    ("scala", "scala"),
    ("sh", "shell"),
    ("sql", "sql"),
    ("proto", "protobuf"),
    ("clj", "clojure"),
    ("cljs", "clojure"),
    ("cljc", "clojure"),
];

/// The language a path's extension names, if it is source code. A
/// minified build is a vendored artefact, not source.
pub fn language_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.contains(".min.") {
        return None;
    }
    let ext = name.rsplit_once('.')?.1;
    SOURCE.iter().find(|(e, _)| *e == ext).map(|(_, l)| *l)
}

/// The files a scan reads: path to text, as they are at the phase's
/// tip. Holds every source file and every manifest a language asked for.
pub type Tree = BTreeMap<String, String>;

/// What a scan found in one file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// The files this one connects to, each with the kind of line that
    /// says so.
    pub edges: BTreeSet<(String, &'static str)>,
    /// How the file touches the outside: any of `database`,
    /// `filesystem`, `network`, `process`.
    pub external: BTreeSet<&'static str>,
}

/// The seam for a language: given the tree, how its files connect and
/// which touch the outside. Adding a language adds an implementation
/// here and to [`LANGUAGES`]; the document does not change.
pub trait Language {
    /// The name [`language_of`] gives its files.
    fn name(&self) -> &'static str;
    /// File names, beside the source, the scan needs to read.
    fn manifests(&self) -> &'static [&'static str] {
        &[]
    }
    /// Every file of this language in `tree` that has something to say.
    fn scan(&self, tree: &Tree) -> BTreeMap<String, Scan>;
}

/// The languages with a scanner.
pub const LANGUAGES: &[&dyn Language] = &[
    &Rust,
    &crate::connect::TypeScript,
    &crate::connect::Go,
    &crate::connect::Clojure,
];

/// One source file.
#[derive(Clone, Debug, Serialize, PartialEq, schemars::JsonSchema)]
pub struct Node {
    /// Relative to the repository root.
    pub path: String,
    /// The language its extension names; null for a contract file that
    /// is not source code.
    pub language: Option<&'static str>,
    /// `added`, `modified`, `deleted` or `unchanged`, in the phase.
    pub status: &'static str,
    /// Lines the phase added and removed.
    pub added: u64,
    pub removed: u64,
    /// How it touches the outside; empty when it does not.
    pub external: Vec<&'static str>,
    /// Whether a `[map] contracts` pattern names it.
    pub contract: bool,
    /// How much it should draw the eye: grows with the diff's size and
    /// with being external or a contract.
    pub weight: f64,
    /// How many other files on the map have an edge to it.
    pub dependents: usize,
    /// How closely its change should be read; null for a file the phase
    /// did not change.
    pub risk: Option<Risk>,
    /// The functions the phase changed, in the order they start; null
    /// unless the file is changed, still there, has a diff, and is of a
    /// language the map reads inside (`syntax::SUPPORTED`).
    pub functions: Option<Vec<ChangedFunction>>,
    /// The lines that touch the outside, on a line the phase changed or
    /// in a function it changed, by line; null when `functions` is.
    pub marks: Option<Vec<Mark>>,
}

/// One function the phase changed.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct ChangedFunction {
    /// As a reader finds it; a method has its type in front.
    pub name: String,
    /// Its first and last line at the tip, counting from 1.
    pub start: u64,
    pub end: u64,
    /// The lines the phase added in it, and removed from it.
    pub added: u64,
    pub removed: u64,
    /// The kinds of effect on its lines, changed or not; sorted.
    pub effects: Vec<&'static str>,
    /// Whether it holds an effect site itself.
    pub direct: bool,
    /// The functions of the repository it calls, where the text says
    /// which: by a path, by the caller's own file, or for a method by
    /// the type written for the value it is called on. A call the text
    /// leaves open to more than one function names each.
    pub calls: Vec<Callee>,
    /// One step from an effect: each direct function it calls (it
    /// triggers the effect) and each that calls it (it feeds the
    /// effect).
    pub steps: Vec<Step>,
    /// Its level, from the same signals as a file's (its effects and
    /// the size of its change), and one more for being one step from an
    /// effect by a step that is not wide, unless it is wide itself.
    pub risk: Computed,
    /// Whether it is itself a function most of the repository calls or
    /// is called by ([`Step::wide`] says the measure). Its steps do not
    /// count toward its level, and the list says them once.
    pub wide: bool,
}

/// A function of the repository, by file and name.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
pub struct Callee {
    pub path: String,
    pub function: String,
}

/// A changed function one step from an effect.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
pub struct Step {
    /// `triggers`: it calls the direct function; `feeds`: the direct
    /// function calls it.
    pub direction: &'static str,
    /// The direct function, by file and name.
    pub path: String,
    pub function: String,
    /// The kinds of effect that function holds; sorted.
    pub effects: Vec<&'static str>,
    /// Whether that function is one most of the repository calls or is
    /// called by (a command's dispatcher, a helper everything uses):
    /// what it calls, or what calls it, lies in more than half of the
    /// files that hold functions. Such a step does not count toward the
    /// changed function's level, and the list says it once for the file.
    pub wide: bool,
}

/// A line that touches the outside.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct Mark {
    /// At the tip, counting from 1.
    pub line: u64,
    /// `database`, `filesystem`, `network` or `process`.
    pub kind: &'static str,
    /// The innermost function it sits in; null outside any.
    pub function: Option<String>,
    /// That function's level, which is the line's; null outside any
    /// function, where the file's level stands.
    pub risk: Option<RiskLevel>,
}

/// What a file's unified diff changed, in the tip's line numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The lines it added.
    pub added: BTreeSet<u64>,
    /// For each run of removed lines, the tip's line it sat before, and
    /// how many it removed there.
    pub removed: BTreeMap<u64, u64>,
}

/// The lines a unified diff (as `git diff` writes it) added and where
/// it removed lines, read from its hunks.
pub fn changes(diff: &str) -> Changes {
    let lines: Vec<&str> = diff.lines().collect();
    // The tip's line each line of the diff is at, each made from the one
    // before it: none before the first hunk.
    let at = std::iter::successors(Some((0, None)), |(i, now)| {
        lines.get(*i).map(|line| (i + 1, tip_after(*now, line)))
    })
    .map(|(_, now)| now);
    let placed: Vec<(&str, u64)> = lines
        .iter()
        .zip(at)
        .filter(|(line, _)| !line.starts_with("@@ "))
        .filter_map(|(line, now)| Some((*line, now?)))
        .collect();
    let at_each = |sign: char| {
        placed
            .iter()
            .filter(move |(line, _)| line.starts_with(sign))
            .map(|(_, at)| *at)
    };
    Changes {
        added: at_each('+').collect(),
        removed: at_each('-')
            .counts()
            .into_iter()
            .map(|(at, lines)| (at, lines as u64))
            .collect(),
    }
}

/// The tip's line that the line after `line` is at, where `line` is at
/// `now`: a hunk's header says it, an added or unchanged line moves it on
/// by one, and a removed line or git's remark on a file's last newline
/// leaves it.
fn tip_after(now: Option<u64>, line: &str) -> Option<u64> {
    if let Some(rest) = line.strip_prefix("@@ ") {
        // `@@ -old[,n] +new[,n] @@`
        return rest
            .split_whitespace()
            .find_map(|part| part.strip_prefix('+'))
            .and_then(|n| n.split(',').next())
            .and_then(|n| n.parse().ok());
    }
    match line.chars().next() {
        Some('-' | '\\') => now,
        _ => now.map(|at| at + 1),
    }
}

/// For a function of the file: the functions it calls, its steps to an
/// effect, and whether it is wide itself ([`Graph::reach`]).
pub type Reach<'a> = dyn Fn(&crate::syntax::Function) -> (Vec<Callee>, Vec<Step>, bool) + 'a;

/// The functions `parsed` holds that `changes` touched, and the effect
/// sites on a changed line or in a changed function, by the `patterns`
/// of the file's language.
pub fn inside(
    parsed: &crate::syntax::Parsed,
    changes: &Changes,
    patterns: &[(String, &'static str)],
    reach: &Reach<'_>,
) -> (Vec<ChangedFunction>, Vec<Mark>) {
    let sites: BTreeSet<(u64, &'static str)> = parsed
        .references
        .iter()
        .flat_map(|r| {
            patterns
                .iter()
                .filter(|(pattern, _)| crate::syntax::matches(pattern, &r.name))
                .map(|(_, kind)| (r.line, *kind))
        })
        .collect();
    let within = |f: &crate::syntax::Function, line: u64| f.start <= line && line <= f.end;
    let changed = |f: &crate::syntax::Function| {
        let added = changes.added.iter().filter(|l| within(f, **l)).count() as u64;
        let removed: u64 = changes
            .removed
            .iter()
            .filter(|(l, _)| within(f, **l))
            .map(|(_, n)| n)
            .sum();
        if added + removed == 0 {
            return None;
        }
        let effects: Vec<&'static str> = sites
            .iter()
            .filter(|(l, _)| within(f, *l))
            .map(|(_, k)| *k)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let (calls, steps, wide) = reach(f);
        Some(ChangedFunction {
            name: f.name.clone(),
            start: f.start,
            end: f.end,
            added,
            removed,
            direct: !effects.is_empty(),
            risk: function_risk(&effects, added + removed, &steps, wide),
            wide,
            effects,
            calls,
            steps,
        })
    };
    let functions: Vec<ChangedFunction> = parsed.functions.iter().filter_map(changed).collect();
    let marks = sites
        .iter()
        .filter_map(|(line, kind)| {
            // The innermost function holding it: the latest to start.
            let holder = parsed
                .functions
                .iter()
                .filter(|f| within(f, *line))
                .max_by_key(|f| (f.start, std::cmp::Reverse(f.end)));
            let changed = holder.and_then(|h| {
                functions.iter().find(|c| {
                    (c.name.as_str(), c.start, c.end) == (h.name.as_str(), h.start, h.end)
                })
            });
            (changes.added.contains(line) || changed.is_some()).then(|| Mark {
                line: *line,
                kind,
                function: holder.map(|h| h.name.clone()),
                risk: changed.map(|c| c.risk.level),
            })
        })
        .collect();
    (functions, marks)
}

/// `map` with each changed file's `functions` and `marks` filled in,
/// from its text at the tip in `tree` and its diff in the document, and
/// the call graph around them. Every file on the map of a language read
/// inside is parsed, so that calls between functions are known across
/// the repository.
pub fn annotate(
    map: crate::schema::Map,
    tree: &Tree,
    config: &crate::config::MapConfig,
) -> crate::schema::Map {
    let files: BTreeMap<String, (&'static str, crate::syntax::Parsed)> = map
        .nodes
        .iter()
        .filter(|n| n.status != "deleted")
        .filter_map(|node| {
            let language = node.language?;
            let parsed = crate::syntax::parse(language, &node.path, tree.get(&node.path)?)?;
            Some((node.path.clone(), (language, parsed)))
        })
        .collect();
    let graph = Graph::new(&files, &Locals::of(tree, &files), config);
    let read: Vec<Option<Inside>> = map
        .nodes
        .iter()
        .map(|node| read_inside(node, &files, &map.diffs, &graph, config))
        .collect();
    let changed: Vec<(String, crate::syntax::Function)> = read
        .iter()
        .flatten()
        .flat_map(|r| r.changed.iter().cloned())
        .collect();
    let added: BTreeMap<String, BTreeSet<u64>> = map
        .nodes
        .iter()
        .zip(&read)
        .filter_map(|(node, r)| Some((node.path.clone(), r.as_ref()?.added.clone())))
        .collect();
    let call_graph = graph.around(&changed, tree, &added);
    let nodes = map
        .nodes
        .into_iter()
        .zip(read)
        .map(|(node, r)| match r {
            Some(r) => Node {
                functions: Some(r.functions),
                marks: Some(r.marks),
                ..node
            },
            None => node,
        })
        .collect();
    crate::schema::Map {
        nodes,
        call_graph,
        ..map
    }
}

/// What [`annotate`] reads inside one changed file: the functions it
/// changed and its marks for the node, and for the call graph the
/// changed functions as parsed and the lines it added.
struct Inside {
    functions: Vec<ChangedFunction>,
    marks: Vec<Mark>,
    changed: Vec<(String, crate::syntax::Function)>,
    added: BTreeSet<u64>,
}

/// What the map reads inside `node`; `None` for a file unchanged or
/// deleted, not parsed in `files`, or with no diff.
fn read_inside(
    node: &Node,
    files: &BTreeMap<String, (&'static str, crate::syntax::Parsed)>,
    diffs: &BTreeMap<String, String>,
    graph: &Graph,
    config: &crate::config::MapConfig,
) -> Option<Inside> {
    if matches!(node.status, "unchanged" | "deleted") {
        return None;
    }
    let ((language, parsed), diff) = (files.get(&node.path)?, diffs.get(&node.path)?);
    let reach = |f: &crate::syntax::Function| graph.reach(&node.path, f);
    let lines = changes(diff);
    let (functions, marks) = inside(parsed, &lines, &config.effects_for(language), &reach);
    let changed = functions
        .iter()
        .filter_map(|c| {
            parsed
                .functions
                .iter()
                .find(|f| (f.name.as_str(), f.start, f.end) == (c.name.as_str(), c.start, c.end))
                .map(|f| (node.path.clone(), f.clone()))
        })
        .collect();
    Some(Inside {
        functions,
        marks,
        changed,
        added: lines.added,
    })
}

/// What a repository holds that says whether a call's module is its
/// own: its Rust packages, the directories of its Go files, and the
/// namespaces its Clojure files declare. A TypeScript module is the
/// repository's own when imported by a relative path.
#[derive(Debug, Default)]
pub struct Locals {
    pub rust_packages: BTreeSet<String>,
    pub go_dirs: BTreeSet<String>,
    pub clojure_namespaces: BTreeSet<String>,
}

impl Locals {
    pub fn of(
        tree: &Tree,
        files: &BTreeMap<String, (&'static str, crate::syntax::Parsed)>,
    ) -> Self {
        let of_language =
            |language: &'static str| files.iter().filter(move |(_, (l, _))| *l == language);
        Locals {
            // A package's name as code names it, with `_` for `-`.
            rust_packages: Rust::packages(tree)
                .into_keys()
                .map(|n| n.replace('-', "_"))
                .collect(),
            go_dirs: of_language("go")
                .map(|(path, _)| parent(path).to_owned())
                .collect(),
            clojure_namespaces: of_language("clojure")
                .filter_map(|(_, (_, parsed))| parsed.namespace.clone())
                .collect(),
        }
    }

    /// Whether a call from `language` into `module` stays in the
    /// repository. No module is the file's own name, or a method on a
    /// value, which may be any of the repository's.
    pub fn is_local(&self, language: &str, module: Option<&str>) -> bool {
        let Some(module) = module else {
            return true;
        };
        match language {
            "rust" => {
                let root = module.split("::").next().unwrap_or(module);
                matches!(root, "crate" | "self" | "super" | "Self")
                    || self.rust_packages.contains(root)
            }
            "typescript" => {
                module.starts_with('.')
                    || module.starts_with('/')
                    || module.starts_with("@/")
                    || module.starts_with("~/")
            }
            "go" => self
                .go_dirs
                .iter()
                .any(|d| !d.is_empty() && (module == d || module.ends_with(&format!("/{d}")))),
            "clojure" => self.clojure_namespaces.contains(module),
            _ => false,
        }
    }
}

/// An effect site in a function: its line and kind.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
pub struct Site {
    pub line: u64,
    pub kind: &'static str,
}

/// The calls around the phase's changed functions, for a view of one
/// function: every changed function and every function one call from
/// one, in full; the functions one call further, by name only.
#[derive(Clone, Debug, Default, Serialize, schemars::JsonSchema)]
pub struct CallGraph {
    /// By path, then first line.
    pub functions: Vec<CallNode>,
}

/// One function of the call graph.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct CallNode {
    /// `path:start`, which `calls` and `callers` name it by.
    pub id: String,
    pub path: String,
    pub name: String,
    pub start: u64,
    pub end: u64,
    /// Whether it holds an effect site itself, and their kinds, sorted.
    pub direct: bool,
    pub effects: Vec<&'static str>,
    /// Its effect sites; empty for a function given by name only.
    pub sites: Vec<Site>,
    /// The lines of it the phase added.
    pub changed: Vec<u64>,
    /// Its text at the tip, one entry a line from `start`; null for a
    /// function given by name only.
    pub lines: Option<Vec<String>>,
    /// The functions it calls and those that call it, by id; empty for
    /// a function given by name only.
    pub calls: Vec<String>,
    pub callers: Vec<String>,
}

/// One function of the repository, for the call graph.
struct Known {
    path: String,
    language: &'static str,
    function: crate::syntax::Function,
    effects: Vec<&'static str>,
    /// Its effect sites, by line.
    sites: Vec<Site>,
}

/// Which function of the repository calls which, as far as the text
/// says.
pub struct Graph {
    known: Vec<Known>,
    /// By caller, the functions it calls; by callee, those that call it.
    calls: BTreeMap<usize, BTreeSet<usize>>,
    callers: BTreeMap<usize, BTreeSet<usize>>,
    /// The functions most of the repository calls or is called by.
    wide: BTreeSet<usize>,
}

/// A function is wide when the functions it calls, or those that call
/// it, lie in more than half of the files that hold functions, and in
/// at least this many: a command's dispatcher, or a helper everything
/// uses. Being one step from such a function says little about any one
/// function, so the step is marked ([`Step::wide`]), does not count
/// toward a function's level, and is said once for a file. The floor
/// keeps a repository of a few files, where half is two or three, from
/// having every function wide.
const WIDE_AT_LEAST: usize = 8;

/// Which of the functions a call's name names it means, as indexes into
/// `candidates`, the files of the functions so named. The call is in
/// the file at `from`.
///
/// A call that names a module means the functions of that module's
/// files: the file or directory named as the module's last segment is.
/// A module that ends at the package itself (`crate`, the package's
/// name) names no file, so every candidate stands; `self` is the
/// caller's file and `super` the caller's directory or the one above.
/// A call that names no module and has a type in front means that
/// type's method wherever it is written. One with neither is the
/// caller's own file's, or in Go, where a package is a directory,
/// failing that its directory's. Anything else is left unresolved.
fn meant(
    language: &str,
    call: &crate::syntax::Call,
    from: &str,
    candidates: &[&str],
    locals: &Locals,
) -> Vec<usize> {
    let keep = |fits: &dyn Fn(&str) -> bool| -> Vec<usize> {
        (0..candidates.len())
            .filter(|i| fits(candidates[*i]))
            .collect()
    };
    let stem = |path: &str| {
        let file = path.rsplit('/').next().unwrap_or(path);
        file.split('.').next().unwrap_or(file).replace('-', "_")
    };
    let dir_name = |path: &str| {
        let dir = parent(path);
        dir.rsplit('/').next().unwrap_or(dir).replace('-', "_")
    };
    let Some(module) = call.module.as_deref() else {
        if call
            .name
            .contains(crate::syntax::method_separator(language))
        {
            return keep(&|_| true);
        }
        let own = keep(&|path| path == from);
        // A Go package is its directory. Elsewhere a name the file does
        // not define is a local value, a glob import or the language's
        // own, never another file's function.
        return if own.is_empty() && language == "go" {
            keep(&|path| parent(path) == parent(from))
        } else {
            own
        };
    };
    let separator = match language {
        "rust" => "::",
        "clojure" => ".",
        _ => "/",
    };
    let last = module.rsplit(separator).next().unwrap_or(module);
    if language == "rust" {
        match last {
            "self" | "Self" => return keep(&|path| path == from),
            "super" => {
                return keep(&|path| {
                    parent(path) == parent(from) || parent(path) == parent(parent(from))
                });
            }
            "crate" => return keep(&|_| true),
            _ if locals.rust_packages.contains(last) => return keep(&|_| true),
            _ => {}
        }
    }
    // `./store.js` is the file `store`.
    let last = last.split('.').next().unwrap_or(last).replace('-', "_");
    if last.is_empty() {
        // `.` or `..`: a directory's index, which names no file here.
        return keep(&|_| true);
    }
    keep(&|path| stem(path) == last || dir_name(path) == last)
}

impl Graph {
    /// The graph over `files`, each call resolved to the functions its
    /// text says it means ([`meant`]): by its whole name, a method's
    /// with its type in front, and by the module or the file it is in.
    /// A call into a module that is not the repository's own (`locals`)
    /// is left out.
    pub fn new(
        files: &BTreeMap<String, (&'static str, crate::syntax::Parsed)>,
        locals: &Locals,
        config: &crate::config::MapConfig,
    ) -> Self {
        let known: Vec<Known> = files
            .iter()
            .flat_map(|(path, (language, parsed))| {
                let patterns = config.effects_for(language);
                parsed
                    .functions
                    .iter()
                    .map(|f| {
                        let sites: BTreeSet<Site> = parsed
                            .references
                            .iter()
                            .filter(|r| f.start <= r.line && r.line <= f.end)
                            .flat_map(|r| {
                                patterns
                                    .iter()
                                    .filter(|(p, _)| crate::syntax::matches(p, &r.name))
                                    .map(|(_, kind)| Site { line: r.line, kind })
                            })
                            .collect();
                        let effects: BTreeSet<&'static str> =
                            sites.iter().map(|s| s.kind).collect();
                        Known {
                            path: path.clone(),
                            language,
                            function: f.clone(),
                            effects: effects.into_iter().collect(),
                            sites: sites.into_iter().collect(),
                        }
                    })
                    .collect_vec()
            })
            .collect();
        // Each function under its whole name: a method under its type
        // and name, never under its name alone.
        let by_name: BTreeMap<(&str, &str), Vec<usize>> = known
            .iter()
            .enumerate()
            .map(|(i, k)| ((k.language, k.function.name.as_str()), i))
            .into_group_map()
            .into_iter()
            .collect();
        let in_file: BTreeMap<&str, Vec<usize>> = known
            .iter()
            .enumerate()
            .map(|(i, k)| (k.path.as_str(), i))
            .into_group_map()
            .into_iter()
            .collect();
        // Each call the text resolves, from the function it is in to a
        // function it means.
        let resolved = |path: &str, language: &'static str, call: &crate::syntax::Call| {
            let here = in_file.get(path).map_or(&[][..], Vec::as_slice);
            // The innermost function the call is in.
            let from = here
                .iter()
                .copied()
                .filter(|i| {
                    let f = &known[*i].function;
                    f.start <= call.line && call.line <= f.end
                })
                .max_by_key(|i| {
                    let f = &known[*i].function;
                    (f.start, std::cmp::Reverse(f.end))
                })?;
            let named = by_name
                .get(&(language, call.name.as_str()))
                .map_or(&[][..], Vec::as_slice);
            let paths: Vec<&str> = named.iter().map(|i| known[*i].path.as_str()).collect();
            let to = meant(language, call, path, &paths, locals)
                .into_iter()
                .map(|at| named[at])
                .filter(|to| *to != from)
                .map(|to| (from, to))
                .collect_vec();
            Some(to)
        };
        let edges: Vec<(usize, usize)> = files
            .iter()
            .flat_map(|(path, (language, parsed))| {
                parsed
                    .calls
                    .iter()
                    .filter(|call| locals.is_local(language, call.module.as_deref()))
                    .filter_map(|call| resolved(path, language, call))
                    .flatten()
                    .collect_vec()
            })
            .collect();
        let calls: BTreeMap<usize, BTreeSet<usize>> = edges
            .iter()
            .copied()
            .into_grouping_map()
            .collect::<BTreeSet<usize>>()
            .into_iter()
            .collect();
        let callers: BTreeMap<usize, BTreeSet<usize>> = edges
            .iter()
            .map(|(from, to)| (*to, *from))
            .into_grouping_map()
            .collect::<BTreeSet<usize>>()
            .into_iter()
            .collect();
        // A function is wide when what it calls, or what calls it, lies
        // in most of the files that hold functions.
        let files_with_functions = in_file.len();
        let spans = |of: Option<&BTreeSet<usize>>| {
            let files: BTreeSet<&str> = of
                .into_iter()
                .flatten()
                .map(|j| known[*j].path.as_str())
                .collect();
            files.len() >= WIDE_AT_LEAST && files.len() * 2 > files_with_functions
        };
        let wide = (0..known.len())
            .filter(|i| spans(calls.get(i)) || spans(callers.get(i)))
            .collect();
        Graph {
            known,
            calls,
            callers,
            wide,
        }
    }

    /// Where the function `f` of the file at `path` is in the graph.
    fn index_of(&self, path: &str, f: &crate::syntax::Function) -> Option<usize> {
        self.known
            .iter()
            .position(|k| k.path == path && k.function == *f)
    }

    /// The call graph around `changed` (functions by path), in full one
    /// call out and by name one call further: the text of each from
    /// `tree`, and the lines of it the phase added from `added` (by
    /// path).
    pub fn around(
        &self,
        changed: &[(String, crate::syntax::Function)],
        tree: &Tree,
        added: &BTreeMap<String, BTreeSet<u64>>,
    ) -> CallGraph {
        let id = |i: usize| {
            let k = &self.known[i];
            format!("{}:{}", k.path, k.function.start)
        };
        let neighbours = |i: usize| {
            self.calls
                .get(&i)
                .into_iter()
                .flatten()
                .chain(self.callers.get(&i).into_iter().flatten())
                .copied()
                .collect::<Vec<usize>>()
        };
        let centre: BTreeSet<usize> = changed
            .iter()
            .filter_map(|(path, f)| self.index_of(path, f))
            .collect();
        let full: BTreeSet<usize> = centre
            .iter()
            .flat_map(|i| std::iter::once(*i).chain(neighbours(*i)))
            .collect();
        let named: BTreeSet<usize> = full
            .iter()
            .flat_map(|i| neighbours(*i))
            .filter(|i| !full.contains(i))
            .collect();
        let functions: Vec<CallNode> = full
            .iter()
            .chain(&named)
            .map(|i| {
                let k = &self.known[*i];
                let f = &k.function;
                let whole = full.contains(i);
                let ids = |of: Option<&BTreeSet<usize>>| -> Vec<String> {
                    if whole {
                        of.into_iter().flatten().map(|j| id(*j)).collect()
                    } else {
                        Vec::new()
                    }
                };
                CallNode {
                    id: id(*i),
                    path: k.path.clone(),
                    name: f.name.clone(),
                    start: f.start,
                    end: f.end,
                    direct: !k.effects.is_empty(),
                    effects: k.effects.clone(),
                    sites: if whole { k.sites.clone() } else { Vec::new() },
                    changed: added
                        .get(&k.path)
                        .into_iter()
                        .flatten()
                        .copied()
                        .filter(|l| f.start <= *l && *l <= f.end)
                        .collect(),
                    lines: whole.then(|| tree.get(&k.path)).flatten().map(|text| {
                        text.lines()
                            .skip(f.start.saturating_sub(1) as usize)
                            .take((f.end + 1).saturating_sub(f.start) as usize)
                            .map(str::to_owned)
                            .collect()
                    }),
                    calls: ids(self.calls.get(i)),
                    callers: ids(self.callers.get(i)),
                }
            })
            .sorted_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)))
            .collect();
        CallGraph { functions }
    }

    /// For the function `f` of the file at `path`: the functions it
    /// calls, its steps to an effect, and whether it is wide itself.
    pub fn reach(&self, path: &str, f: &crate::syntax::Function) -> (Vec<Callee>, Vec<Step>, bool) {
        let Some(at) = self.index_of(path, f) else {
            return (Vec::new(), Vec::new(), false);
        };
        let callee = |i: &usize| Callee {
            path: self.known[*i].path.clone(),
            function: self.known[*i].function.name.clone(),
        };
        let step = |direction: &'static str, i: &usize| {
            let k = &self.known[*i];
            (!k.effects.is_empty()).then(|| Step {
                direction,
                path: k.path.clone(),
                function: k.function.name.clone(),
                effects: k.effects.clone(),
                wide: self.wide.contains(i),
            })
        };
        let calls: BTreeSet<Callee> = self
            .calls
            .get(&at)
            .into_iter()
            .flatten()
            .map(callee)
            .collect();
        let steps: BTreeSet<Step> = self
            .calls
            .get(&at)
            .into_iter()
            .flatten()
            .filter_map(|i| step("triggers", i))
            .chain(
                self.callers
                    .get(&at)
                    .into_iter()
                    .flatten()
                    .filter_map(|i| step("feeds", i)),
            )
            .collect();
        (
            calls.into_iter().collect(),
            steps.into_iter().collect(),
            self.wide.contains(&at),
        )
    }
}

/// How closely one changed file should be read: where to look first.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct Risk {
    /// The level that stands: the judgement's where one is recorded,
    /// and the computed one otherwise.
    pub level: RiskLevel,
    /// What `ris` works out from the file's signals, with no model.
    pub computed: Computed,
    /// What an auditor recorded for the file in this phase, the latest
    /// if more than one; null when none has.
    pub judged: Option<Judged>,
}

/// The level the signals give, and the signals that gave it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct Computed {
    pub level: RiskLevel,
    /// The signals that count toward the level, in a fixed order; empty
    /// when none does.
    pub signals: Vec<Signal>,
}

/// One signal that counts toward a computed level.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct Signal {
    /// `outside`, `contract`, `diff` or `dependents`; for a function,
    /// also `reach`.
    pub signal: &'static str,
    /// The signal in words, with its numbers.
    pub reason: String,
}

/// An auditor's judgement of one file's change.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct Judged {
    pub level: RiskLevel,
    /// One line of why.
    pub why: String,
    /// The auditor seat that recorded it.
    pub seat: String,
}

/// A diff of this many lines, added plus removed, counts toward the
/// level, and one of [`LARGE_DIFF`] counts twice.
const SIZEABLE_DIFF: u64 = 50;
const LARGE_DIFF: u64 = 200;
/// This many dependents count toward the level, and [`MANY_DEPENDENTS`]
/// count twice.
const SOME_DEPENDENTS: usize = 3;
const MANY_DEPENDENTS: usize = 8;

/// The level a changed file's signals give. Each signal adds points:
/// one for touching the outside, two for being a contract, one or two
/// for the size of the diff, one or two for how many files depend on
/// it. Two points are medium and four are high, so one mild signal
/// alone (touching the outside, as most files of a command-line tool
/// do) stays low, a contract or a large change is at least medium, and
/// high takes signals together.
pub fn computed_risk(
    external: &[&'static str],
    contract: bool,
    lines: u64,
    dependents: usize,
) -> Computed {
    let (points, signals) = tally(external, contract, lines, dependents);
    Computed {
        level: level_of(points),
        signals,
    }
}

/// A changed function's level: the signals a file's would have from its
/// effects and its change, and one point more for being one step from
/// an effect (`steps`), as a call that triggers one or feeds one. A
/// step to a wide function does not count, since most functions are one
/// step from it; nor does any step of a function that is `wide` itself,
/// which is one step from most.
pub fn function_risk(effects: &[&'static str], lines: u64, steps: &[Step], wide: bool) -> Computed {
    let (points, signals) = tally(effects, false, lines, 0);
    let reach = (!wide && steps.iter().any(|s| !s.wide)).then(|| {
        let said: Vec<String> = steps
            .iter()
            .filter(|s| !s.wide)
            .map(|s| {
                format!(
                    "{} {} via {}",
                    s.direction,
                    s.effects.join(", "),
                    s.function
                )
            })
            .collect();
        Signal {
            signal: "reach",
            reason: format!("one step from an effect: {}", said.join("; ")),
        }
    });
    Computed {
        level: level_of(points + u32::from(reach.is_some())),
        signals: signals.into_iter().chain(reach).collect(),
    }
}

/// Two points are medium and four are high.
fn level_of(points: u32) -> RiskLevel {
    match points {
        0 | 1 => RiskLevel::Low,
        2 | 3 => RiskLevel::Medium,
        _ => RiskLevel::High,
    }
}

/// The points the signals add up to, and the signals that counted.
fn tally(
    external: &[&'static str],
    contract: bool,
    lines: u64,
    dependents: usize,
) -> (u32, Vec<Signal>) {
    // A signal that counts, with its points.
    let counted = |n: u32, signal: &'static str, reason: String| (n, Signal { signal, reason });
    let outside = (!external.is_empty()).then(|| {
        counted(
            1,
            "outside",
            format!("touches the outside: {}", external.join(", ")),
        )
    });
    let contract = contract.then(|| counted(2, "contract", "a contract or format".to_owned()));
    let diff = if lines >= LARGE_DIFF {
        Some(counted(2, "diff", format!("a large change: {lines} lines")))
    } else if lines >= SIZEABLE_DIFF {
        Some(counted(
            1,
            "diff",
            format!("a sizeable change: {lines} lines"),
        ))
    } else {
        None
    };
    let depended_on = |n: u32| {
        counted(
            n,
            "dependents",
            format!("{dependents} other files depend on it"),
        )
    };
    let dependents = if dependents >= MANY_DEPENDENTS {
        Some(depended_on(2))
    } else if dependents >= SOME_DEPENDENTS {
        Some(depended_on(1))
    } else {
        None
    };
    let (points, signals): (Vec<u32>, Vec<Signal>) = [outside, contract, diff, dependents]
        .into_iter()
        .flatten()
        .unzip();
    (points.into_iter().sum(), signals)
}

/// A level as the document and the text spell it.
pub fn level_word(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Low => "low",
        RiskLevel::Medium => "medium",
        RiskLevel::High => "high",
    }
}

/// One connection, from the file that names the other.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
pub struct Edge {
    pub from: String,
    pub to: String,
    /// The kind of line that makes it: `mod` or `use` for Rust,
    /// `import` for TypeScript and Go, `require` for Clojure.
    pub kind: &'static str,
}

/// What is compared: a phase's tip against where it left the main line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub phase: Option<PhaseId>,
    /// The commit the phase started from; `None` when it is not known,
    /// and then no file carries a diff.
    pub base: Option<String>,
    /// The commit whose files are the nodes.
    pub tip: String,
    /// What `tip` was named by: a branch, or how the commit was found.
    pub tip_ref: String,
}

/// A node's weight: one for being there, the diff's size on a log
/// scale so a large change does not swamp the picture, and two for
/// touching the outside or being a contract.
pub fn weight(added: u64, removed: u64, outside: bool) -> f64 {
    let w = 1.0 + ((1 + added + removed) as f64).ln() + if outside { 2.0 } else { 0.0 };
    (w * 100.0).round() / 100.0
}

/// Whether `path` matches `pattern`: `/` separates segments, `*`
/// matches within a segment and `**` matches any number of segments.
pub fn glob(pattern: &str, path: &str) -> bool {
    fn segment(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => segment(&p[1..], s) || (!s.is_empty() && segment(p, &s[1..])),
            (Some(a), Some(b)) if a == b => segment(&p[1..], &s[1..]),
            _ => false,
        }
    }
    fn segments(p: &[&str], s: &[&str]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(&"**"), _) => segments(&p[1..], s) || (!s.is_empty() && segments(p, &s[1..])),
            (Some(a), Some(b)) if segment(a.as_bytes(), b.as_bytes()) => segments(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    segments(&p, &s)
}

/// The graph document from its parts. `tree` is the tip's files,
/// `diff` each changed path's status and line counts, `config` the
/// configured patterns. Pure, so a test builds it without git.
///
/// A test file (a `tests` pattern names it, and no `contracts` one) is
/// left out: no node and no edge, only a count in the totals.
///
/// `judged` is what auditors recorded for the phase, by path; one for
/// a file the phase did not change is not carried.
pub fn document(
    range: &Range,
    paths: &[String],
    tree: &Tree,
    diff: &BTreeMap<String, (&'static str, u64, u64)>,
    config: &crate::config::MapConfig,
    judged: &BTreeMap<String, Judged>,
) -> crate::schema::Map {
    let is_contract = |path: &str| config.contracts.iter().any(|c| glob(c, path));
    let is_test = |path: &str| !is_contract(path) && config.tests.iter().any(|t| glob(t, path));
    let on_map = |path: &str| language_of(path).is_some() || is_contract(path);
    let is_node = |path: &str| on_map(path) && !is_test(path);
    let scans: BTreeMap<String, Scan> = LANGUAGES
        .iter()
        .flat_map(|language| language.scan(tree))
        .collect();
    // The tip's files, then what the phase deleted.
    let names: BTreeSet<&str> = paths
        .iter()
        .map(String::as_str)
        .chain(diff.keys().map(String::as_str))
        .collect();
    let test_files: Vec<&str> = names
        .iter()
        .copied()
        .filter(|p| on_map(p) && is_test(p))
        .collect();
    let test_changes: Vec<&(&'static str, u64, u64)> =
        test_files.iter().filter_map(|p| diff.get(*p)).collect();
    let tests = crate::schema::MapTests {
        files: test_files.len(),
        changed: test_changes.len(),
        added: test_changes.iter().map(|(_, added, _)| added).sum(),
        removed: test_changes.iter().map(|(_, _, removed)| removed).sum(),
    };
    let known: BTreeSet<&str> = names.iter().copied().filter(|p| is_node(p)).collect();
    let edges: BTreeSet<Edge> = scans
        .iter()
        .filter(|(from, _)| known.contains(from.as_str()))
        .flat_map(|(from, scan)| {
            scan.edges
                .iter()
                .filter(move |(to, _)| from != to)
                .map(move |(to, kind)| Edge {
                    from: from.clone(),
                    to: to.clone(),
                    kind,
                })
        })
        .filter(|edge| known.contains(edge.to.as_str()))
        .collect();
    // A file's dependents are the files with an edge to it, each once
    // however many kinds of line name it.
    let dependents: BTreeMap<&str, usize> = edges
        .iter()
        .map(|e| (e.to.as_str(), e.from.as_str()))
        .into_grouping_map()
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .map(|(to, from)| (to, from.len()))
        .collect();
    let nodes: Vec<Node> = known
        .iter()
        .map(|path| {
            let (status, added, removed) = diff.get(*path).copied().unwrap_or(("unchanged", 0, 0));
            let external: Vec<&'static str> = scans
                .get(*path)
                .map(|s| s.external.iter().copied().collect())
                .unwrap_or_default();
            let contract = is_contract(path);
            let dependents = dependents.get(path).copied().unwrap_or(0);
            let risk = (status != "unchanged").then(|| {
                let computed = computed_risk(&external, contract, added + removed, dependents);
                let judged = judged.get(*path).cloned();
                Risk {
                    level: judged.as_ref().map_or(computed.level, |j| j.level),
                    computed,
                    judged,
                }
            });
            Node {
                path: (*path).to_owned(),
                language: language_of(path),
                status,
                added,
                removed,
                weight: weight(added, removed, contract || !external.is_empty()),
                external,
                contract,
                dependents,
                risk,
                functions: None,
                marks: None,
            }
        })
        .collect();
    let changed: Vec<&Node> = nodes.iter().filter(|n| n.status != "unchanged").collect();
    let ranked = ranked(&nodes);
    crate::schema::Map {
        phase: range.phase,
        base: range.base.clone(),
        tip: range.tip.clone(),
        tip_ref: range.tip_ref.clone(),
        totals: crate::schema::MapTotals {
            files: nodes.len(),
            changed: changed.len(),
            added: changed.iter().map(|n| n.added).sum(),
            removed: changed.iter().map(|n| n.removed).sum(),
            outside: nodes
                .iter()
                .filter(|n| n.contract || !n.external.is_empty())
                .count(),
            tests,
        },
        nodes,
        ranked,
        edges: edges.into_iter().collect(),
        diffs: BTreeMap::new(),
        call_graph: CallGraph::default(),
        colours: BTreeMap::new(),
    }
}

/// The changed files' paths in the order to read them, where to look
/// first: the highest risk level that stands, then the heaviest, then
/// by path.
pub fn ranked(nodes: &[Node]) -> Vec<String> {
    let level = |n: &Node| n.risk.as_ref().map(|r| r.level);
    nodes
        .iter()
        .filter(|n| n.status != "unchanged")
        .sorted_by(|a, b| {
            level(b)
                .cmp(&level(a))
                .then(b.weight.total_cmp(&a.weight))
                .then(a.path.cmp(&b.path))
        })
        .map(|n| n.path.clone())
        .collect()
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// What `git` with `args` prints in `dir`, trimmed.
pub(crate) fn git_line(dir: &Path, args: &[&str]) -> Result<String, String> {
    git(dir, args).map(|b| String::from_utf8_lossy(&b).trim().to_owned())
}

/// The subject `ris phase close` gives the closing merge of `phase`,
/// up to the goal: how a closed phase's merge is found on the main
/// line.
pub fn closing_subject(phase: PhaseId) -> String {
    format!("chore: close {phase}: ")
}

/// The closing merge `ris phase close` made of `phase` on the main line
/// `main`, found by its title, where there is one.
pub(crate) fn closing_merge(dir: &Path, main: &str, phase: PhaseId) -> Option<String> {
    let subject = closing_subject(phase);
    git_line(
        dir,
        &["log", "--first-parent", "--merges", "--format=%H %s", main],
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|line| line.split_once(' '))
    .find(|(_, s)| s.starts_with(&subject))
    .map(|(sha, _)| sha.to_owned())
}

/// What to compare for `phase`, or for the open phase, or with none
/// open for the last one closed.
///
/// While the phase's branch exists, it against where it left the main
/// line. An open phase with no branch of its own (phase branches off)
/// is the caller's checkout against the main line. A closed phase whose
/// branch is gone is its closing merge against the main line before it.
/// A phase closed on a merge made elsewhere is the commits recorded at
/// its close: the last of its work on the main line against the main
/// line before the first.
pub fn range(p: &Project, l: &Loaded, phase: Option<PhaseId>) -> Result<Range, CliError> {
    let dir = &p.work;
    if git(dir, &["rev-parse", "--git-dir"]).is_err() {
        return Err(CliError::Other(
            "ris map reads the files and the diff from git, and this project is not a git repository"
                .into(),
        ));
    }
    let phase = match phase {
        Some(id) => Some(l.state.phases.get(&id).ok_or_else(|| {
            CliError::Other(format!(
                "no phase {id}\n  next: `ris report` names the phases"
            ))
        })?),
        None => l
            .state
            .open_phase()
            .or_else(|| l.state.phases.values().next_back()),
    };
    let main = &p.config.main_line;
    let head = |name: &str| git_line(dir, &["rev-parse", "--verify", "--quiet", name]);
    let fork = |tip: &str| git_line(dir, &["merge-base", main, tip]).ok();
    let here = || {
        head("HEAD^{commit}").map_err(|_| {
            CliError::Other(
                "the repository has no commit yet, so there are no files to map\n  \
                 next: commit, then `ris map`"
                    .into(),
            )
        })
    };
    let Some(phase) = phase else {
        return Ok(Range {
            phase: None,
            base: None,
            tip: here()?,
            tip_ref: "HEAD".to_owned(),
        });
    };
    // Closed with its work found on the main line, where a merge made
    // elsewhere put it: the commits recorded then, whatever that merge
    // is titled and whether or not the branch is still here.
    if let Some(on) = l.state.on_main.get(&phase.id)
        && let Ok(tip) = head(&format!("{}^{{commit}}", on.last.0))
    {
        return Ok(Range {
            phase: Some(phase.id),
            base: head(&format!("{}^1", on.first.0)).ok(),
            tip,
            tip_ref: format!("the work of {} on {main}", phase.id),
        });
    }
    let branch = l.phase_branch(phase);
    if let Ok(tip) = head(&format!("refs/heads/{branch}^{{commit}}")) {
        return Ok(Range {
            phase: Some(phase.id),
            base: fork(&tip),
            tip,
            tip_ref: branch,
        });
    }
    if matches!(phase.state, PhaseState::Open) {
        let tip = here()?;
        return Ok(Range {
            phase: Some(phase.id),
            base: fork(&tip),
            tip,
            tip_ref: "HEAD".to_owned(),
        });
    }
    // Closed, and its branch merged and deleted: the closing merge.
    match closing_merge(dir, main, phase.id) {
        Some(tip) => Ok(Range {
            phase: Some(phase.id),
            base: head(&format!("{tip}^1")).ok(),
            tip,
            tip_ref: format!("the closing merge of {} on {main}", phase.id),
        }),
        None => Err(CliError::Other(format!(
            "{} is closed and neither its branch {branch} nor its closing merge on {main} is in this repository, \
             so its change set cannot be read",
            phase.id
        ))),
    }
}

/// What `ris map A..B` compares: the files at `B` against `A`, as `git
/// diff A..B` does; `A...B` compares against where the two met, as
/// `git diff A...B` does. Either end left out is `HEAD`. No phase is
/// named, so no auditor's judgement is carried.
pub fn git_range(dir: &Path, spec: &str) -> Result<Range, CliError> {
    if git(dir, &["rev-parse", "--git-dir"]).is_err() {
        return Err(CliError::Other(
            "ris map reads the files and the diff from git, and this is not a git repository"
                .into(),
        ));
    }
    let (from, to, met) = match spec.split_once("...") {
        Some((a, b)) => (a, b, true),
        None => match spec.split_once("..") {
            Some((a, b)) => (a, b, false),
            None => {
                return Err(CliError::Other(format!(
                    "`{spec}` is not a range
  next: give it as A..B or A...B"
                )));
            }
        },
    };
    let commit = |name: &str| {
        let name = if name.is_empty() { "HEAD" } else { name };
        git_line(
            dir,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )
        .map_err(|_| {
            CliError::Other(format!(
                "`{name}` is not a commit in this repository
  next: name a branch, a tag or a commit"
            ))
        })
    };
    let (from, tip) = (commit(from)?, commit(to)?);
    let base = if met {
        git_line(dir, &["merge-base", &from, &tip]).map_err(|_| {
            CliError::Other(format!(
                "the two ends of `{spec}` share no history, so there is no point where they met"
            ))
        })?
    } else {
        from
    };
    Ok(Range {
        phase: None,
        base: Some(base),
        tip,
        tip_ref: spec.to_owned(),
    })
}

/// The contents of `paths` at `commit`, through one `git cat-file`.
/// A path that is not a blob there, or is not UTF-8, is left out.
fn read_blobs(dir: &Path, commit: &str, paths: &[&str]) -> Result<Tree, CliError> {
    if paths.is_empty() {
        return Ok(Tree::new());
    }
    // Mutable by interface: `std::process::Child` gives up its pipes and
    // is waited on through `&mut`.
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Mutable by interface: `std::io::Write::write_all` takes the pipe
    // it writes to through `&mut self`.
    let mut stdin = child.stdin.take().expect("piped");
    let request: String = paths.iter().map(|p| format!("{commit}:{p}\n")).collect();
    // Written from its own thread: git answers as it reads, and both
    // pipes would fill otherwise.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(request.as_bytes());
    });
    // Mutable by interface: `std::io::Read::read_to_end` fills the
    // buffer it is handed through `&mut`.
    let mut out = Vec::new();
    child.stdout.take().expect("piped").read_to_end(&mut out)?;
    let _ = writer.join();
    child.wait()?;
    Ok(blobs(&out, paths))
}

/// The answer of `git cat-file --batch` at the head of `rest`: the
/// text of the blob it holds, where it holds one that is UTF-8, and
/// what follows the answer. `None` where `rest` holds no whole answer.
fn answer(rest: &[u8]) -> Option<(Option<&str>, &[u8])> {
    let end = rest.iter().position(|b| *b == b'\n')?;
    let header = String::from_utf8_lossy(&rest[..end]);
    let after = &rest[end + 1..];
    // `<sha> <type> <size>`, or `<name> missing`.
    let parts: Vec<&str> = header.rsplitn(3, ' ').collect();
    let Some(size) = parts.first().and_then(|s| s.parse::<usize>().ok()) else {
        return Some((None, after));
    };
    if after.len() < size + 1 {
        return None;
    }
    let text = std::str::from_utf8(&after[..size])
        .ok()
        .filter(|_| parts.get(1) == Some(&"blob"));
    Some((text, &after[size + 1..]))
}

/// The contents of `paths` from what `git cat-file --batch` answered
/// when asked for them in that order.
fn blobs(out: &[u8], paths: &[&str]) -> Tree {
    let answers = std::iter::successors(answer(out), |(_, rest)| answer(rest));
    paths
        .iter()
        .zip(answers)
        .filter_map(|(path, (text, _))| Some(((*path).to_owned(), text?.to_owned())))
        .collect()
}

/// What auditors recorded for `phase`, by path: the latest judgement of
/// each file. One whose text has been removed is left out, since the
/// file it was about is in that text.
pub fn judgements(l: &Loaded, phase: Option<PhaseId>) -> BTreeMap<String, Judged> {
    let seqs = phase.and_then(|id| l.state.risks.get(&id));
    seqs.into_iter()
        .flatten()
        .filter_map(|seq| {
            let Some(Structure::RiskJudged { seat, level, .. }) =
                l.event(*seq).map(|e| &e.structure)
            else {
                return None;
            };
            let (path, why) = (l.log_text(*seq, "path")?, l.log_text(*seq, "why")?);
            let judged = Judged {
                level: *level,
                why: why.to_owned(),
                seat: seat.0.clone(),
            };
            Some((path.to_owned(), judged))
        })
        .collect()
}

/// The graph document for `range`, read from git, with each changed
/// file's diff, its code coloured by `syntaxes`. The definitions are
/// slow to load, so what builds a map loads them once
/// ([`crate::colour::Syntaxes::load`]) and hands them to each build.
pub fn build(
    p: &Project,
    l: &Loaded,
    range: &Range,
    syntaxes: &crate::colour::Syntaxes,
) -> Result<crate::schema::Map, CliError> {
    build_in(
        &p.work,
        &p.config.map,
        &judgements(l, range.phase),
        range,
        syntaxes,
    )
}

/// The graph document for a git range ([`git_range`]) of the
/// repository at `dir`: no phase, so nothing judged.
pub fn build_range(
    dir: &Path,
    config: &crate::config::MapConfig,
    range: &Range,
    syntaxes: &crate::colour::Syntaxes,
) -> Result<crate::schema::Map, CliError> {
    build_in(dir, config, &BTreeMap::new(), range, syntaxes)
}

/// [`build`] over the repository at `dir`, given what was `judged`:
/// all of it is read from git, and none from the store.
fn build_in(
    dir: &Path,
    config: &crate::config::MapConfig,
    judged: &BTreeMap<String, Judged>,
    range: &Range,
    syntaxes: &crate::colour::Syntaxes,
) -> Result<crate::schema::Map, CliError> {
    let (map, tree) = read(dir, config, judged, range)?;
    let diffs = match &range.base {
        Some(base) => map
            .nodes
            .iter()
            .filter(|n| n.status != "unchanged")
            .map(|node| {
                let diff = unified_diff(dir, base, &range.tip, &node.path)?;
                Ok((node.path.clone(), diff))
            })
            .collect::<Result<BTreeMap<String, String>, CliError>>()?,
        None => BTreeMap::new(),
    };
    let map = annotate(crate::schema::Map { diffs, ..map }, &tree, config);
    let colours = colours(dir, range, &map, syntaxes)?;
    Ok(crate::schema::Map { colours, ..map })
}

/// The colours of the code the page draws of `map`
/// ([`crate::colour`]). A token is known only from the whole file, so
/// each file with a diff, or with a function the calls view shows in
/// full, is read whole from git at each end of the range: the removed
/// lines are the base's, every other line the tip's. Only files whose
/// names a syntax definition is found for are read.
fn colours(
    dir: &Path,
    range: &Range,
    map: &crate::schema::Map,
    syntaxes: &crate::colour::Syntaxes,
) -> Result<BTreeMap<String, crate::colour::LineColours>, CliError> {
    let Some(base) = &range.base else {
        return Ok(BTreeMap::new());
    };
    let shown = map
        .call_graph
        .functions
        .iter()
        .filter(|f| f.lines.is_some());
    let paths: BTreeSet<&str> = map
        .diffs
        .keys()
        .map(String::as_str)
        .chain(shown.map(|f| f.path.as_str()))
        .filter(|path| syntaxes.known(path))
        .collect();
    let paths: Vec<&str> = paths.into_iter().collect();
    let old = read_blobs(dir, base, &paths)?;
    let new = read_blobs(dir, &range.tip, &paths)?;
    Ok(syntaxes.of_map(map, &old, &new))
}

/// The graph document for `range` without its diffs: the nodes, the
/// edges and the totals.
pub fn survey(p: &Project, l: &Loaded, range: &Range) -> Result<crate::schema::Map, CliError> {
    Ok(read(&p.work, &p.config.map, &judgements(l, range.phase), range)?.0)
}

/// [`survey`], with the files it read at the tip.
pub(crate) fn read(
    dir: &Path,
    config: &crate::config::MapConfig,
    judged: &BTreeMap<String, Judged>,
    range: &Range,
) -> Result<(crate::schema::Map, Tree), CliError> {
    let listed =
        git(dir, &["ls-tree", "-r", "-z", "--name-only", &range.tip]).map_err(CliError::Other)?;
    let paths: Vec<String> = listed
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        // A path with a newline cannot be asked of cat-file by line.
        .filter(|s| !s.contains('\n'))
        .collect();
    let manifests: BTreeSet<&str> = LANGUAGES
        .iter()
        .flat_map(|l| l.manifests())
        .copied()
        .collect();
    let wanted: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .filter(|path| {
            language_of(path).is_some()
                || manifests.contains(path.rsplit('/').next().unwrap_or(path))
        })
        .collect();
    let tree = read_blobs(dir, &range.tip, &wanted)?;
    let diff = match &range.base {
        Some(base) => {
            let records = |args: &[&str]| -> Result<Vec<String>, CliError> {
                let all: Vec<&str> = ["diff", "--no-renames", "-z"]
                    .into_iter()
                    .chain(args.iter().copied())
                    .chain([base.as_str(), range.tip.as_str()])
                    .collect();
                Ok(git(dir, &all)
                    .map_err(CliError::Other)?
                    .split(|b| *b == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .collect())
            };
            let statuses = records(&["--name-status"])?;
            changed_files(&statuses, &records(&["--numstat"])?)
        }
        None => BTreeMap::new(),
    };
    let map = document(range, &paths, &tree, &diff, config, judged);
    Ok((map, tree))
}

/// Each changed path's status and the lines it added and removed, from
/// the records of `git diff -z --name-status` and of `git diff -z
/// --numstat` over one range.
fn changed_files(
    statuses: &[String],
    counts: &[String],
) -> BTreeMap<String, (&'static str, u64, u64)> {
    // `<added>\t<removed>\t<path>`; a binary file's counts are `-`.
    let counted: BTreeMap<&str, (u64, u64)> = counts
        .iter()
        .filter_map(|record| {
            let parts: Vec<&str> = record.splitn(3, '\t').collect();
            let count = |at: usize| parts.get(at).and_then(|n| n.parse().ok()).unwrap_or(0);
            Some((*parts.get(2)?, (count(0), count(1))))
        })
        .collect();
    // `<status>`, then the path, each its own record.
    statuses
        .chunks(2)
        .filter_map(|pair| match pair {
            [status, path] => {
                let status = match status.as_str() {
                    "A" => "added",
                    "D" => "deleted",
                    _ => "modified",
                };
                let (added, removed) = counted.get(path.as_str()).copied().unwrap_or((0, 0));
                Some((path.clone(), (status, added, removed)))
            }
            _ => None,
        })
        .collect()
}

/// One file's unified diff between two commits, as git writes it: the
/// file header, then each hunk. The flags fix its form whatever the
/// reader's git configuration says, so the same range gives the same
/// text everywhere. Bytes that are not UTF-8 are replaced.
fn unified_diff(dir: &Path, base: &str, tip: &str, path: &str) -> Result<String, CliError> {
    let out = git(
        dir,
        &[
            "--literal-pathspecs",
            "diff",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--unified=3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            tip,
            "--",
            path,
        ],
    )
    .map_err(CliError::Other)?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// The page's template: the vendored d3 build goes in at `/*D3*/` and
/// the document at `/*DATA*/`.
pub(crate) const PAGE: &str = include_str!("../assets/map.html");
/// d3's minified build, vendored so the page opens with no network.
pub(crate) const D3: &str = include_str!("../assets/d3/d3.v7.9.0.min.js");

/// One self-contained page drawing `doc`. The document is embedded
/// whole, as JSON in a script element a renderer reads back; `<` is
/// written as its escape so no text in it can end the element.
pub fn page(doc: &serde_json::Value) -> String {
    let data = doc.to_string().replace('<', "\\u003c");
    PAGE.replacen("/*D3*/", D3, 1)
        .replacen("/*DATA*/", &data, 1)
}

/// The one line that says what the map left out as tests; the page
/// writes the same words.
pub fn tests_line(t: &crate::schema::MapTests) -> String {
    format!(
        "{} test file(s) left off the map: {} changed (+{} -{})",
        t.files, t.changed, t.added, t.removed
    )
}

/// The page's fixed file inside the `.osiris` directory, which git
/// ignores: where `ris map` with no flags writes it, replacing the
/// last one.
pub const PAGE_FILE: &str = "map.html";

/// What `ris map` does with the page.
pub enum Show<'a> {
    /// Nothing: the text form alone.
    Text,
    /// Nothing, and the text lists each changed file with its reasons
    /// and its marked lines (`--list`). Its functions one step from an
    /// effect are a count, or with `steps` each on a line (`--steps`).
    List { steps: bool },
    /// Write it to the file named (`--html`).
    Write(&'a Path),
    /// Write it to `file`, which is said as `shown`, and open it with
    /// `opener`: in a window of its own, or in the browser.
    Open {
        file: &'a Path,
        shown: &'a str,
        opener: &'a Opener,
    },
    /// Nothing is written: the map is shown in the window on the work,
    /// and this is the line that says how that went.
    Window(&'a str),
}

/// Whether `ris map` writes the page to its fixed file and opens it:
/// only when the person runs it at a terminal and asks for neither
/// JSON nor a file of their own. A seat never opens anything on the
/// person's screen, and output that is piped or captured is being read
/// by a program, not by someone who wants a browser window.
pub fn opens_page(actor: &Actor, json: bool, html: bool, terminal: bool) -> bool {
    matches!(actor, Actor::Person) && !json && !html && terminal
}

/// Which output a `ris map` gives, without its page or file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The page, written to the file `--html` names.
    Write,
    /// The page, written to its fixed file and opened, in a window of
    /// its own or in the browser.
    Open,
    /// The window on the work (`ris ui`), on its Map view, where the
    /// open phase's map is kept current: opened, or said to be open.
    Window,
    /// The ranked list with each file's reasons (`--list`).
    List,
    /// The text form.
    Text,
}

/// What `ris map` gives: `--html` writes the page there; otherwise the
/// page is opened only where [`opens_page`] says, which is never with
/// `--list`; `--list` prints the list; and anything else is the text.
///
/// `live` says the map asked for is the open phase's and this `ris` has
/// a window: that map is shown in the window on the work, which keeps
/// it current, and not as a page of its own that would go stale. The
/// map of a range or of an earlier phase is fixed, and is opened as a
/// page of its own.
pub fn form(actor: &Actor, json: bool, html: bool, list: bool, terminal: bool, live: bool) -> Form {
    if html {
        Form::Write
    } else if !list && opens_page(actor, json, false, terminal) {
        if live { Form::Window } else { Form::Open }
    } else if list {
        Form::List
    } else {
        Form::Text
    }
}

/// How the page's file is opened: a program, and the arguments that go
/// before the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opener {
    pub program: String,
    pub args: Vec<String>,
    /// Whether the program is the window itself, which stays for as
    /// long as the page is shown, and not a program that hands the file
    /// to a browser and ends. A window is not waited for: it says it is
    /// showing the page with [`SHOWN`] as the first line of its
    /// output, or says there why it is not.
    pub stays: bool,
}

/// The first line of output of a window that is showing the page.
pub const SHOWN: &str = "shown";

/// The command of `ris` that holds the page's window.
pub const WINDOW_COMMAND: &str = "window";

impl Opener {
    /// A window of the page's own, held by `ris` run again as
    /// [`WINDOW_COMMAND`], which serves the page from the file.
    pub fn window(ris: &Path) -> Self {
        Self {
            program: ris.to_string_lossy().into_owned(),
            args: vec![WINDOW_COMMAND.to_owned()],
            stays: true,
        }
    }

    /// Where the page is opened, as the output says it.
    pub fn place(&self) -> &'static str {
        if self.stays {
            "a window of its own"
        } else {
            "the browser"
        }
    }

    /// The platform's own way to open a file with whatever handles it,
    /// which for a page is the person's browser.
    pub fn platform() -> Self {
        let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
            ("open", &[])
        } else if cfg!(windows) {
            // `start` takes a quoted first argument as a window title.
            ("cmd", &["/C", "start", ""])
        } else {
            ("xdg-open", &[])
        };
        Self {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            stays: false,
        }
    }

    /// Open `file`, or say in a few words why it did not open: the
    /// program could not be started, or it reported a failure. A window
    /// is left running once it says the page is shown.
    pub fn open(&self, file: &Path) -> Result<(), String> {
        self.start(Some(file))
    }

    /// Start the program, with `file` after its arguments when there is
    /// one, or say in a few words why it did not start or what it
    /// reported. A program that stays is left running once it says the
    /// page is shown.
    pub fn start(&self, file: Option<&Path>) -> Result<(), String> {
        let started =
            |e: std::io::Error| format!("`{}` could not be started: {}", self.program, e.kind());
        // The program started, with what it prints going to `stdout`.
        let spawned = |stdout: Stdio| {
            Command::new(&self.program)
                .args(&self.args)
                .args(file)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(stdout)
                .spawn()
                .map_err(started)
        };
        if !self.stays {
            let ended = spawned(Stdio::null())?
                .wait_with_output()
                .map_err(started)?;
            return if ended.status.success() {
                Ok(())
            } else {
                Err(format!("`{}` reported a failure", self.program))
            };
        }
        // Its first line, or the end of its output when it ends with
        // none: a wait for the window, never for its closing.
        let line = spawned(Stdio::piped())?
            .stdout
            .and_then(|out| std::io::BufRead::lines(std::io::BufReader::new(out)).next())
            .and_then(Result::ok)
            .unwrap_or_default();
        match line.trim() {
            SHOWN => Ok(()),
            "" => Err(format!("`{}` ended with the page not shown", self.program)),
            why => Err(why.to_owned()),
        }
    }
}

/// A map's text, worked out from its document `doc` alone, with nothing
/// written or opened: its totals, what was left out as `tests`, and
/// the changed files, each with its risk level, the highest risk first
/// and within a level the heaviest. `listing` is `--list`, which puts
/// each file's reasons and marked lines under it, and holds whether
/// `--steps` names each function one step from an effect. Returns the
/// text, and whether any file's such functions were folded under a
/// count.
fn listed(
    doc: &serde_json::Value,
    tests: &crate::schema::MapTests,
    listing: Option<bool>,
) -> (String, bool) {
    let t = &doc["totals"];
    let totals = format!(
        "{}: {} of {} source file(s) changed (+{} -{}), {} touch the outside or are contracts\n",
        doc["phase"]
            .as_str()
            .or(doc["tip_ref"].as_str())
            .unwrap_or("no phase"),
        t["changed"],
        t["files"],
        t["added"],
        t["removed"],
        t["outside"],
    );
    let no_base = if doc["base"].is_null() {
        "where the work left the main line is not known, so no file carries a diff\n"
    } else {
        ""
    };
    // Where to look first, in the document's own order.
    let by_path: BTreeMap<&str, &serde_json::Value> = doc["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| Some((n["path"].as_str()?, n)))
        .collect();
    let changed = doc["ranked"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| by_path.get(p.as_str()?).copied());
    // Each file's lines, and whether its functions one step from an
    // effect were folded under a count.
    let files: Vec<(String, bool)> = changed
        .map(|n| {
            let own = file_line(n);
            let judged = &n["risk"]["judged"];
            let computed = &n["risk"]["computed"];
            match listing {
                Some(steps) => {
                    let said = one_step(&n["functions"], steps);
                    let under =
                        format!("{}{}", reasons(judged, computed), marked_lines(&n["marks"]));
                    let folded = !steps && !said.is_empty();
                    (format!("{own}{under}{said}"), folded)
                }
                None if !judged.is_null() => {
                    let judgement = format!(
                        "         judged {} by {}: {} (computed: {})\n",
                        judged["level"].as_str().unwrap_or(""),
                        judged["seat"].as_str().unwrap_or(""),
                        judged["why"].as_str().unwrap_or(""),
                        computed["level"].as_str().unwrap_or(""),
                    );
                    (format!("{own}{judgement}"), false)
                }
                None => (own, false),
            }
        })
        .collect();
    let text = format!(
        "{totals}{}\n{no_base}{}",
        tests_line(tests),
        files.iter().map(|(lines, _)| lines.as_str()).join("")
    );
    (text, files.iter().any(|(_, folded)| *folded))
}

/// A changed file's own line in the text: its level, its lines added
/// and removed, its path, its status when that is not `modified`, and
/// what it touches outside or that it is a contract.
fn file_line(n: &serde_json::Value) -> String {
    let marks: Vec<&str> = n["external"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str())
        .chain((n["contract"] == true).then_some("contract"))
        .collect();
    format!(
        "  {:<6} {:>6} {:<6} {}{}{}\n",
        n["risk"]["level"].as_str().unwrap_or(""),
        format!("+{}", n["added"]),
        format!("-{}", n["removed"]),
        n["path"].as_str().unwrap_or(""),
        if n["status"] == "modified" {
            String::new()
        } else {
            format!(" ({})", n["status"].as_str().unwrap_or(""))
        },
        if marks.is_empty() {
            String::new()
        } else {
            format!("  [{}]", marks.join(", "))
        },
    )
}

/// `ris map`: the document, and in text its totals and the changed
/// files ([`listed`]). `show` says what becomes of the page. A window
/// or a browser that does not open is said, with the file to open by
/// hand, and is not an error: the page is written either way.
pub fn output(map: crate::schema::Map, show: Show) -> Result<Output, CliError> {
    let doc = serde_json::to_value(&map).expect("the map serialises");
    let listing = match show {
        Show::List { steps } => Some(steps),
        _ => None,
    };
    let (text, folded) = listed(&doc, &map.totals.tests, listing);
    // What is said after the list, once the page is written and opened
    // where `show` asks for that.
    let after = match show {
        Show::List { .. } => {
            let steps = if folded {
                "  next: `ris map --list --steps` names each one step from an effect\n"
            } else {
                ""
            };
            format!(
                "{steps}  next: `ris map` draws the same files as a graph beside this list, \
                 each with its diff"
            )
        }
        Show::Write(path) => {
            std::fs::write(path, page(&doc))?;
            format!(
                "wrote {}\n  next: open it in a browser; it needs no network",
                path.display()
            )
        }
        Show::Open {
            file,
            shown,
            opener,
        } => {
            std::fs::write(file, page(&doc))?;
            let place = opener.place();
            match opener.open(file) {
                Ok(()) => format!("wrote {shown} and opened it in {place}"),
                Err(why) => format!(
                    "wrote {shown}; it did not open in {place}: {why}\n  \
                     next: open that file in a browser yourself; it needs no network"
                ),
            }
        }
        Show::Window(said) => said.to_owned(),
        Show::Text => "  next: `ris map --html map.html` draws it as a page; \
                       the person's `ris map` at a terminal opens it"
            .to_owned(),
    };
    Ok(Output::of(format!("{text}{after}"), &map))
}

/// A changed file's marked lines, indented under its reasons: each line
/// that touches the outside, the function it sits in and that
/// function's level, which is the line's.
fn marked_lines(marks: &serde_json::Value) -> String {
    marks
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let function = m["function"]
                .as_str()
                .map(|f| format!(" in {f}"))
                .unwrap_or_default();
            let level = m["risk"]
                .as_str()
                .map(|level| format!(" ({level})"))
                .unwrap_or_default();
            format!(
                "         line {}: {}{function}{level}\n",
                m["line"],
                m["kind"].as_str().unwrap_or("")
            )
        })
        .collect()
}

/// A changed file's functions one step from an effect, indented under
/// its marked lines, which are the direct marks and come first.
///
/// Folded (`each` false), one line with their count. Otherwise each on
/// a line with its direction, the effect and the function it reaches,
/// and that function's file. A wide function is said once for the file
/// in either form, and counts once: one of the file's own with how many
/// functions it is one step from, and one the file's functions are one
/// step from with how many of them are.
fn one_step(functions: &serde_json::Value, each: bool) -> String {
    use serde_json::Value;
    let all = || functions.as_array().into_iter().flatten();
    let is_wide = |of: &Value| of["wide"] == true;
    fn name(f: &Value) -> &str {
        f["name"].as_str().unwrap_or("")
    }
    // The file's own wide functions, each with how many steps it has.
    let own: Vec<(&str, usize)> = all()
        .filter(|f| is_wide(f))
        .map(|f| (name(f), f["steps"].as_array().map_or(0, Vec::len)))
        .filter(|(_, steps)| *steps > 0)
        .collect();
    // Each step of a function that is not wide, with the function's name.
    let steps: Vec<(&str, &Value)> = all()
        .filter(|f| !is_wide(f))
        .flat_map(|f| {
            f["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |s| (name(f), s))
        })
        .collect();
    let word = |s: &Value, key: &str| s[key].as_str().unwrap_or("").to_owned();
    let effects = |s: &Value| {
        s["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e.as_str())
            .join(", ")
    };
    // By wide function reached: the direction, and how many functions.
    let wide: BTreeMap<(String, String, String, String), usize> = steps
        .iter()
        .filter(|(_, s)| is_wide(s))
        .map(|(_, s)| {
            (
                word(s, "path"),
                word(s, "function"),
                word(s, "direction"),
                effects(s),
            )
        })
        .counts()
        .into_iter()
        .collect();
    let narrow: Vec<&(&str, &Value)> = steps.iter().filter(|(_, s)| !is_wide(s)).collect();
    if !each {
        let marks = narrow.len() + wide.len() + own.len();
        return if marks == 0 {
            String::new()
        } else {
            format!("         {marks} one step from an effect\n")
        };
    }
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let each_narrow = narrow.iter().map(|(function, s)| {
        format!(
            "         {function} {} {} via {} ({})\n",
            word(s, "direction"),
            effects(s),
            word(s, "function"),
            word(s, "path"),
        )
    });
    let each_own = own.iter().map(|(name, n)| {
        format!(
            "         {name}, which most of the repository calls or is called by, \
             is one step from {n} function{} with an effect\n",
            plural(*n),
        )
    });
    let each_wide = wide
        .iter()
        .map(|((path, function, direction, effects), n)| {
            // `triggers` and `feeds`, said of several functions at once.
            let verb = match (direction.as_str(), n) {
                ("triggers", 1) => "triggers",
                ("triggers", _) => "trigger",
                (_, 1) => "feeds",
                _ => "feed",
            };
            format!(
                "         {n} function{} {verb} {effects} via {function} ({path}), \
             which most of the repository calls or is called by\n",
                plural(*n),
            )
        });
    each_narrow.chain(each_own).chain(each_wide).collect()
}

/// A changed file's reasons, indented under its row: the judgement and
/// its why where one is recorded, then the computed level with the
/// signals that gave it, as the page's pane says them.
fn reasons(judged: &serde_json::Value, computed: &serde_json::Value) -> String {
    let judgement = if judged.is_null() {
        String::new()
    } else {
        format!(
            "         judged {} by {}: {}\n",
            judged["level"].as_str().unwrap_or(""),
            judged["seat"].as_str().unwrap_or(""),
            judged["why"].as_str().unwrap_or(""),
        )
    };
    let signals: Vec<&str> = computed["signals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["reason"].as_str())
        .collect();
    format!(
        "{judgement}         computed {}: {}\n",
        computed["level"].as_str().unwrap_or(""),
        if signals.is_empty() {
            "no signal counts".to_owned()
        } else {
            signals.join("; ")
        }
    )
}

/// Rust: `mod` lines, `use` lines and qualified paths, by scanning.
pub struct Rust;

/// Paths that mean a Rust file touches the outside only when they are
/// the whole path: the process module imported as itself. A longer
/// path through it may only read the process's own id or end it.
const RUST_OUTSIDE_WHOLE: &[(&[&str], &str)] = &[
    (&["std", "process"], "process"),
    (&["tokio", "process"], "process"),
];

/// Path prefixes that mean a Rust file touches the outside; joined by
/// `::`, the shipped effect patterns for Rust inside a file.
pub(crate) const RUST_OUTSIDE: &[(&[&str], &str)] = &[
    (&["std", "process", "Command"], "process"),
    (&["std", "process", "Child"], "process"),
    (&["std", "process", "Stdio"], "process"),
    (&["tokio", "process", "Command"], "process"),
    (&["tokio", "process", "Child"], "process"),
    (&["std", "fs"], "filesystem"),
    (&["tokio", "fs"], "filesystem"),
    (&["fs_err"], "filesystem"),
    (&["tempfile"], "filesystem"),
    (&["walkdir"], "filesystem"),
    (&["std", "net"], "network"),
    (&["tokio", "net"], "network"),
    (&["reqwest"], "network"),
    (&["hyper"], "network"),
    (&["ureq"], "network"),
    (&["tonic"], "network"),
    (&["axum"], "network"),
    (&["tungstenite"], "network"),
    (&["rusqlite"], "database"),
    (&["sqlx"], "database"),
    (&["diesel"], "database"),
    (&["postgres"], "database"),
    (&["tokio_postgres"], "database"),
    (&["redis"], "database"),
    (&["rocksdb"], "database"),
    (&["sled"], "database"),
    (&["mongodb"], "database"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    /// `::`
    Sep,
    Punct(char),
}

/// Rust source as identifiers and punctuation, with comments, strings
/// and character literals dropped.
fn tokens(text: &str) -> Vec<Tok> {
    let c: Vec<char> = text.chars().collect();
    // What is at each place the reading comes to, each place given by
    // what was read before it.
    std::iter::successors(Some((None, 0)), |(_, i)| {
        (*i < c.len()).then(|| token_at(&c, *i))
    })
    .filter_map(|(token, _)| token)
    .collect()
}

/// The first index from `from` on at which `c` holds a character that
/// `ends` says ends a run, or the length of `c` where none does.
fn run_end(c: &[char], from: usize, ends: impl Fn(char) -> bool) -> usize {
    (from..c.len())
        .find(|i| ends(c[*i]))
        .unwrap_or(c.len().max(from))
}

/// The index after the block comment whose text begins at `from`, just
/// inside its `/*`: block comments nest.
fn after_block_comment(c: &[char], from: usize) -> usize {
    let within = std::iter::successors(Some((from, 1usize)), |&(i, depth)| {
        if i >= c.len() || depth == 0 {
            return None;
        }
        let two = (c[i], c.get(i + 1).copied());
        Some(match two {
            ('/', Some('*')) => (i + 2, depth + 1),
            ('*', Some('/')) => (i + 2, depth - 1),
            _ => (i + 1, depth),
        })
    });
    within.last().map_or(from, |(i, _)| i)
}

/// The index after the string whose body begins at `from`, just after
/// its opening quote: a backslash takes the character after it.
fn after_string(c: &[char], from: usize) -> usize {
    let body = std::iter::successors(Some(from), |&i| {
        (i < c.len() && c[i] != '"').then(|| i + if c[i] == '\\' { 2 } else { 1 })
    });
    body.last().unwrap_or(from) + 1
}

/// The token of Rust source at `c[i]`, where what is there is one, and
/// the index the reading goes on from: a comment, a string, a character
/// literal and white space are passed over and give none.
fn token_at(c: &[char], i: usize) -> (Option<Tok>, usize) {
    let ch = c[i];
    let next = c.get(i + 1).copied();
    match (ch, next) {
        ('/', Some('/')) => (None, run_end(c, i, |ch| ch == '\n')),
        ('/', Some('*')) => (None, after_block_comment(c, i + 2)),
        ('"', _) => (None, after_string(c, i + 1)),
        // A character literal, or a lifetime's tick. For an escape: the
        // tick, the backslash and what it escapes, then on to the
        // closing tick ('\u{1F}' is longer).
        ('\'', Some('\\')) => (None, run_end(c, i + 3, |ch| ch == '\'') + 1),
        ('\'', _) if c.get(i + 2) == Some(&'\'') => (None, i + 3),
        ('\'', _) => (None, i + 1),
        _ if ch.is_alphabetic() || ch == '_' => word_at(c, i),
        (':', Some(':')) => (Some(Tok::Sep), i + 2),
        _ => ((!ch.is_whitespace()).then_some(Tok::Punct(ch)), i + 1),
    }
}

/// [`token_at`] for the word that begins at `c[i]`: an identifier,
/// unless the word opens a raw string (`r".."`, `r#".."#`, `br#".."#`),
/// which is passed over, or a raw identifier (`r#name`), whose name
/// follows as a word of its own.
fn word_at(c: &[char], i: usize) -> (Option<Tok>, usize) {
    let end = run_end(c, i, |ch| !(ch.is_alphanumeric() || ch == '_'));
    let word: String = c[i..end].iter().collect();
    if word != "r" && word != "br" {
        return (Some(Tok::Ident(word)), end);
    }
    let hashes = run_end(c, end, |ch| ch != '#') - end;
    if c.get(end + hashes) == Some(&'"') {
        let body = end + hashes + 1;
        let closes =
            |at: &usize| c[*at] == '"' && (1..=hashes).all(|h| c.get(at + h) == Some(&'#'));
        let close = (body..c.len()).find(closes).unwrap_or(c.len().max(body));
        return (None, close + hashes + 1);
    }
    if word == "r" && hashes == 1 {
        return (None, end + 1);
    }
    (Some(Tok::Ident(word)), end)
}

/// What a Rust file names: its `mod` lines, and every path of two or
/// more segments, each with how many inline modules enclose it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Names {
    mods: Vec<String>,
    paths: Vec<(Vec<String>, usize)>,
}

/// The leaves of one `use` tree from `t[i]`, each under `prefix`, and
/// the index after the tree. Stops before the `,`, `}` or `;` that ends
/// it.
fn use_tree(t: &[Tok], i: usize, prefix: Vec<String>) -> (Vec<Vec<String>>, usize) {
    match t.get(i) {
        Some(Tok::Ident(word)) if word == "as" => use_tree(t, i + 2, prefix),
        Some(Tok::Ident(word)) => {
            let longer = prefix.into_iter().chain([word.clone()]).collect();
            use_tree(t, i + 1, longer)
        }
        Some(Tok::Sep) => use_tree(t, i + 1, prefix),
        Some(Tok::Punct('{')) => use_list(t, i + 1, &prefix),
        Some(Tok::Punct('*')) => (vec![prefix], i + 1),
        _ => (vec![prefix], i),
    }
}

/// The leaves of the trees of a `use` list from `t[i]`, just inside its
/// `{`, each under `prefix`, and the index after the list's `}`.
fn use_list(t: &[Tok], i: usize, prefix: &[String]) -> (Vec<Vec<String>>, usize) {
    // The leaves of what the list holds at `at`, and the index after
    // it; nothing where the list ends there.
    let held_at = |at: usize| match t.get(at) {
        Some(Tok::Punct('}')) | None => None,
        Some(Tok::Punct(',')) => Some((Vec::new(), at + 1)),
        _ => {
            let (leaves, after) = use_tree(t, at, prefix.to_vec());
            // A token no tree takes: step over it.
            Some((leaves, if after == at { at + 1 } else { after }))
        }
    };
    let held: Vec<(Vec<Vec<String>>, usize)> =
        std::iter::successors(held_at(i), |(_, at)| held_at(*at)).collect();
    let end = held.last().map_or(i, |(_, at)| *at);
    let closed = t.get(end) == Some(&Tok::Punct('}'));
    let leaves = held.into_iter().flat_map(|(leaves, _)| leaves).collect();
    (leaves, end + usize::from(closed))
}

/// One thing a Rust file names.
enum Named {
    /// A `mod` line outside any inline module.
    Mod(String),
    /// A path, with how many inline modules enclose it.
    Path(Vec<String>, usize),
}

/// Where the reading of a file's tokens stands.
struct Place {
    /// The token it is at.
    i: usize,
    /// How many braces are open.
    depth: usize,
    /// The brace depths at which an inline module opened.
    inline: Vec<usize>,
}

/// What the tokens `t` name at `place`, and the place the reading goes
/// on from.
fn named_at(t: &[Tok], place: &Place) -> (Vec<Named>, Place) {
    let Place { i, depth, inline } = place;
    let (i, depth) = (*i, *depth);
    let on_at = |i: usize| Place {
        i,
        depth,
        inline: inline.clone(),
    };
    match &t[i] {
        Tok::Punct('{') => (
            Vec::new(),
            Place {
                depth: depth + 1,
                ..on_at(i + 1)
            },
        ),
        Tok::Punct('}') => {
            let closes = inline.last() == Some(&depth);
            let on = Place {
                i: i + 1,
                depth: depth.saturating_sub(1),
                inline: inline[..inline.len() - usize::from(closes)].to_vec(),
            };
            (Vec::new(), on)
        }
        Tok::Ident(word) if word == "mod" => match (t.get(i + 1), t.get(i + 2)) {
            (Some(Tok::Ident(name)), Some(Tok::Punct(';'))) => {
                let named = inline.is_empty().then(|| Named::Mod(name.clone()));
                (named.into_iter().collect(), on_at(i + 3))
            }
            (Some(Tok::Ident(_)), Some(Tok::Punct('{'))) => {
                let on = Place {
                    i: i + 3,
                    depth: depth + 1,
                    inline: inline.iter().copied().chain([depth + 1]).collect(),
                };
                (Vec::new(), on)
            }
            _ => (Vec::new(), on_at(i + 1)),
        },
        // `use<..>` is a capture list in a type, not an import.
        Tok::Ident(word) if word == "use" && t.get(i + 1) != Some(&Tok::Punct('<')) => {
            let (leaves, after) = use_tree(t, i + 1, Vec::new());
            let paths = leaves
                .into_iter()
                .filter(|p| !p.is_empty())
                .map(|p| Named::Path(p, inline.len()));
            (paths.collect(), on_at(after))
        }
        Tok::Ident(first) => {
            // The identifiers that follow it, each after a `::`.
            let rest: Vec<String> = (i + 1..)
                .step_by(2)
                .map_while(|j| match (t.get(j), t.get(j + 1)) {
                    (Some(Tok::Sep), Some(Tok::Ident(next))) => Some(next.clone()),
                    _ => None,
                })
                .collect();
            let after = i + 1 + 2 * rest.len();
            let path: Vec<String> = std::iter::once(first.clone()).chain(rest).collect();
            let named = (path.len() > 1).then_some(Named::Path(path, inline.len()));
            (named.into_iter().collect(), on_at(after))
        }
        _ => (Vec::new(), on_at(i + 1)),
    }
}

fn names(text: &str) -> Names {
    let t = tokens(text);
    let start = Place {
        i: 0,
        depth: 0,
        inline: Vec::new(),
    };
    // What is named at each place the reading comes to, each place
    // given by what was read before it.
    let (mods, paths) = std::iter::successors(Some((Vec::new(), start)), |(_, place)| {
        (place.i < t.len()).then(|| named_at(&t, place))
    })
    .flat_map(|(named, _)| named)
    .partition_map(|named| match named {
        Named::Mod(name) => itertools::Either::Left(name),
        Named::Path(path, inline) => itertools::Either::Right((path, inline)),
    });
    Names { mods, paths }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// A Rust package in the tree.
struct Package {
    /// Its directory; empty at the repository root.
    dir: String,
    /// The file `its_name::` reaches: the library's root, or the
    /// binary's when it has no library.
    root: Option<String>,
}

impl Rust {
    /// Package names (as code spells them, `_` for `-`) to packages.
    fn packages(tree: &Tree) -> BTreeMap<String, Package> {
        tree.iter()
            .filter(|(path, _)| path.rsplit('/').next() == Some("Cargo.toml"))
            .filter_map(|(path, text)| {
                let manifest = text.parse::<toml::Table>().ok()?;
                let name = manifest
                    .get("package")
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())?;
                let lib = manifest.get("lib");
                let name = lib
                    .and_then(|l| l.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or(name)
                    .replace('-', "_");
                let dir = parent(path).to_owned();
                let root = lib
                    .and_then(|l| l.get("path"))
                    .and_then(|p| p.as_str())
                    .map(|p| join(&dir, p))
                    .into_iter()
                    .chain([join(&dir, "src/lib.rs"), join(&dir, "src/main.rs")])
                    .find(|f| tree.contains_key(f));
                Some((name, Package { dir, root }))
            })
            .collect()
    }

    /// The directory a file's child modules live in. A crate root, a
    /// `mod.rs` and any file outside a package's `src` keep them beside
    /// itself; `a/b.rs` keeps them in `a/b`.
    fn child_dir(file: &str, src: Option<&str>) -> String {
        let dir = parent(file);
        let name = file.rsplit('/').next().unwrap_or(file);
        let beside = matches!(name, "mod.rs" | "lib.rs" | "main.rs")
            || src.is_none_or(|src| {
                !file.starts_with(&format!("{src}/")) || file.starts_with(&format!("{src}/bin/"))
            });
        if beside {
            dir.to_owned()
        } else {
            join(dir, name.trim_end_matches(".rs"))
        }
    }

    /// The file that is the module whose children live in `dir`.
    fn module_file(dir: &str, tree: &Tree) -> Option<String> {
        [
            format!("{dir}.rs"),
            join(dir, "mod.rs"),
            join(dir, "lib.rs"),
            join(dir, "main.rs"),
        ]
        .into_iter()
        .find(|f| tree.contains_key(f))
    }

    /// Walk `segments` down from `dir` as far as files go: the deepest
    /// module file reached, if any.
    fn descend(dir: &str, segments: &[String], tree: &Tree) -> Option<String> {
        segments
            .iter()
            .enumerate()
            .map_while(|(at, s)| {
                // The directory the segments before this one lead to.
                let dir = segments[..at]
                    .iter()
                    .fold(dir.to_owned(), |dir, s| join(&dir, s));
                [
                    join(&dir, &format!("{s}.rs")),
                    join(&dir, &format!("{s}/mod.rs")),
                ]
                .into_iter()
                .find(|file| tree.contains_key(file))
            })
            .last()
    }
}

impl Language for Rust {
    fn name(&self) -> &'static str {
        "rust"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &["Cargo.toml"]
    }

    fn scan(&self, tree: &Tree) -> BTreeMap<String, Scan> {
        let packages = Self::packages(tree);
        tree.iter()
            .filter(|(file, _)| language_of(file) == Some(self.name()))
            .map(|(file, text)| (file.clone(), Self::scan_file(file, text, tree, &packages)))
            .collect()
    }
}

impl Rust {
    /// What the Rust file `file`, whose text is `text`, connects to in
    /// `tree` and touches outside, `packages` being the tree's.
    fn scan_file(
        file: &str,
        text: &str,
        tree: &Tree,
        packages: &BTreeMap<String, Package>,
    ) -> Scan {
        // The package whose directory holds the file, the deepest.
        let package = packages
            .values()
            .filter(|p| p.dir.is_empty() || file.starts_with(&format!("{}/", p.dir)))
            .max_by_key(|p| p.dir.len());
        let src = package.map(|p| join(&p.dir, "src"));
        let here = Self::child_dir(file, src.as_deref());
        // `crate::` is the package's source for a file in it, and the
        // file itself for one that is its own crate (a test, an example,
        // a build script).
        let crate_dir = match &src {
            Some(src)
                if file.starts_with(&format!("{src}/"))
                    && !file.starts_with(&format!("{src}/bin/")) =>
            {
                src.clone()
            }
            _ => here.clone(),
        };
        let found = names(text);
        let mods = found
            .mods
            .iter()
            .filter_map(|name| Self::descend(&here, std::slice::from_ref(name), tree))
            .map(|to| (to, "mod"));
        // The file a path leads to, where it leads to one.
        let used = |path: &[String], inline: usize| -> Option<String> {
            let supers = path.iter().take_while(|s| *s == "super").count();
            match path[0].as_str() {
                // Inside an inline module `self` is that module, which
                // is no file.
                "self" if inline == 0 => Self::descend(&here, &path[1..], tree),
                "self" => None,
                // Each `super` first leaves an inline module, then
                // climbs a directory.
                "super" if supers < inline => None,
                "super" => {
                    let dir = (inline..supers).fold(here.clone(), |dir, _| parent(&dir).to_owned());
                    Self::descend(&dir, &path[supers..], tree).or_else(|| {
                        (supers > inline)
                            .then(|| Self::module_file(&dir, tree))
                            .flatten()
                    })
                }
                "crate" => Self::descend(&crate_dir, &path[1..], tree)
                    .or_else(|| Self::module_file(&crate_dir, tree)),
                name => packages.get(name).and_then(|p| {
                    Self::descend(&join(&p.dir, "src"), &path[1..], tree).or_else(|| p.root.clone())
                }),
            }
        };
        let uses = found
            .paths
            .iter()
            .filter_map(|(path, inline)| used(path, *inline))
            .filter(|to| to != file)
            .map(|to| (to, "use"));
        // The kinds of effect a path means: by a prefix of it, or by
        // the whole of it.
        let outside = |path: &[String]| {
            let by_prefix = RUST_OUTSIDE
                .iter()
                .filter(|(prefix, _)| {
                    path.len() >= prefix.len() && path.iter().zip(*prefix).all(|(a, b)| a == b)
                })
                .map(|(_, kind)| *kind);
            let by_whole = RUST_OUTSIDE_WHOLE
                .iter()
                .filter(|(whole, _)| path.iter().map(String::as_str).eq(whole.iter().copied()))
                .map(|(_, kind)| *kind);
            by_prefix.chain(by_whole).collect_vec()
        };
        Scan {
            edges: mods.chain(uses).collect(),
            external: found
                .paths
                .iter()
                .flat_map(|(path, _)| outside(path))
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "tests/map.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/map_page.rs"]
mod page_tests;

#[cfg(test)]
#[path = "tests/map_fixture.rs"]
mod fixture_tests;

#[cfg(test)]
#[path = "tests/map_history.rs"]
mod history;

#[cfg(test)]
#[path = "tests/map_signal.rs"]
mod signal_tests;
