//! Functions, and the names code uses, read from a syntax tree: the
//! map's view inside a file, for Rust, TypeScript, Go and Clojure.
//!
//! Each language is parsed with tree-sitter. A file gives its functions
//! (a name and a line range) and its references: each qualified name
//! the code uses, at the line it is used, with the file's imports and
//! aliases resolved, so `fs::read` after `use std::fs;` is
//! `std::fs::read`, and `io/file` after `[clojure.java.io :as io]` is
//! `clojure.java.io/file`. Whether a reference touches the outside is
//! decided by patterns ([`default_effects`], extended per project), so
//! the parse itself knows nothing of effects.
//!
//! What is read is what the text says, not what the program does: a
//! method called on a value (`conn.execute(..)`) names no module and is
//! not a reference, since which type it belongs to takes a type checker.

use std::collections::BTreeMap;

use itertools::{Either, Itertools};
use tree_sitter::{Node, Parser};

/// One function: its name as a reader finds it (a method with its type
/// in front: `Store::save`, `Store.Save`), and its first and last line,
/// counting from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub start: u64,
    pub end: u64,
}

/// A qualified name the code uses, and the line it is on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub line: u64,
    pub name: String,
}

/// A call, as far as the text says what it calls: the callee's own
/// name (`load`, or with its type in front where the call names one:
/// `Store::new`), and the module the file's imports say it comes from
/// (`crate::store`, `./store`, a Go import path, a Clojure namespace),
/// or `None` when they say nothing: a name of the file's own.
///
/// A method called on a value is a call only where the text says the
/// value's type: the type the method is written in (`self`, `this`, a
/// Go method's receiver), or a parameter or a `let` with its type. It
/// is then named with that type in front, as a call that names the type
/// is. A method on any other value is not a call here: its bare name
/// could mean any type's method of that name, in the repository or not.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Call {
    pub line: u64,
    pub name: String,
    pub module: Option<String>,
}

/// What a file's parse gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// In the order they start.
    pub functions: Vec<Function>,
    /// By line, then name, each once.
    pub references: Vec<Reference>,
    /// By line, each once.
    pub calls: Vec<Call>,
    /// The namespace a Clojure file declares in its `ns` form.
    pub namespace: Option<String>,
    /// What the file imports, as it names it: a TypeScript module
    /// specifier (`./store`, `fs`), a Go import path, a Clojure
    /// namespace it requires. Sorted, each once.
    pub imports: Vec<String>,
}

/// The separator between a type and its method in `language`'s names.
pub fn method_separator(language: &str) -> &'static str {
    if language == "rust" { "::" } else { "." }
}

/// The languages read inside their files; any other stays at file
/// level.
pub const SUPPORTED: &[&str] = &["rust", "typescript", "go", "clojure"];

/// The kinds of effect a pattern may name.
pub const KINDS: &[&str] = &["database", "filesystem", "network", "process"];

/// `file`'s functions and references, or `None` when its language is
/// not read inside files. `path` tells TSX from TypeScript.
pub fn parse(language: &str, path: &str, text: &str) -> Option<Parsed> {
    let grammar: tree_sitter::Language = match language {
        "rust" => tree_sitter_rust::LANGUAGE.into(),
        "typescript" if path.ends_with(".tsx") => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "typescript" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "clojure" => tree_sitter_clojure_orchard::LANGUAGE.into(),
        _ => return None,
    };
    // Mutable by interface: `tree_sitter::Parser::set_language` and
    // `tree_sitter::Parser::parse` take the parser through `&mut`.
    let mut parser = Parser::new();
    parser.set_language(&grammar).ok()?;
    let tree = parser.parse(text, None)?;
    let src = text.as_bytes();
    let root = tree.root_node();
    Some(Parsed::of(match language {
        "rust" => rust(root, src),
        "typescript" => typescript(root, src),
        "go" => go(root, src),
        _ => clojure(root, src),
    }))
}

/// One thing a file's parse finds.
enum Found {
    Function(Function),
    Reference(Reference),
    Call(Call),
    Import(String),
    /// The namespace a Clojure `ns` form declares, where it names one.
    Namespace(Option<String>),
}

impl Parsed {
    /// What was found, each kind in the order [`Parsed`] gives it.
    fn of(found: Vec<Found>) -> Self {
        let each = |pick: fn(&Found) -> Option<&String>| -> Vec<String> {
            found
                .iter()
                .filter_map(pick)
                .cloned()
                .sorted()
                .dedup()
                .collect()
        };
        Self {
            functions: found
                .iter()
                .filter_map(|f| match f {
                    Found::Function(function) => Some(function.clone()),
                    _ => None,
                })
                .sorted_by(|a, b| (a.start, a.end, &a.name).cmp(&(b.start, b.end, &b.name)))
                .collect(),
            references: found
                .iter()
                .filter_map(|f| match f {
                    Found::Reference(reference) => Some(reference.clone()),
                    _ => None,
                })
                .sorted()
                .dedup()
                .collect(),
            calls: found
                .iter()
                .filter_map(|f| match f {
                    Found::Call(call) => Some(call.clone()),
                    _ => None,
                })
                .sorted()
                .dedup()
                .collect(),
            // The last `ns` form's, where a file has more than one.
            namespace: found
                .iter()
                .rev()
                .find_map(|f| match f {
                    Found::Namespace(namespace) => Some(namespace.clone()),
                    _ => None,
                })
                .flatten(),
            imports: each(|f| match f {
                Found::Import(import) => Some(import),
                _ => None,
            }),
        }
    }
}

/// Whether a name starts as a type does: with a capital letter.
fn is_type(segment: &str) -> bool {
    segment.chars().next().is_some_and(char::is_uppercase)
}

/// Whether `name` is `pattern` or lies under it: the pattern followed by
/// a separator (`::`, `.` or `/`), so `std::fs` covers `std::fs::read`
/// and not `std::fsx`.
pub fn matches(pattern: &str, name: &str) -> bool {
    name == pattern
        || name
            .strip_prefix(pattern)
            .is_some_and(|rest| rest.starts_with([':', '.', '/']))
}

/// The patterns shipped for `language`, each with the kind of effect it
/// means. A project adds its own in `[map.effects.<language>]`.
pub fn default_effects(language: &str) -> Vec<(String, &'static str)> {
    let listed: &[(&str, &str)] = match language {
        "typescript" => TYPESCRIPT_EFFECTS,
        "go" => GO_EFFECTS,
        "clojure" => CLOJURE_EFFECTS,
        "rust" => {
            return crate::map::RUST_OUTSIDE
                .iter()
                .map(|(path, kind)| (path.join("::"), *kind))
                .collect();
        }
        _ => &[],
    };
    listed.iter().map(|(p, k)| ((*p).to_owned(), *k)).collect()
}

/// Modules and globals: a reference is the module, then `.` and the
/// member, with a `node:` prefix dropped.
const TYPESCRIPT_EFFECTS: &[(&str, &str)] = &[
    ("fs", "filesystem"),
    ("fs-extra", "filesystem"),
    ("child_process", "process"),
    ("execa", "process"),
    ("http", "network"),
    ("https", "network"),
    ("http2", "network"),
    ("net", "network"),
    ("dgram", "network"),
    ("tls", "network"),
    ("fetch", "network"),
    ("XMLHttpRequest", "network"),
    ("WebSocket", "network"),
    ("axios", "network"),
    ("node-fetch", "network"),
    ("ws", "network"),
    ("pg", "database"),
    ("mysql", "database"),
    ("mysql2", "database"),
    ("sqlite3", "database"),
    ("better-sqlite3", "database"),
    ("mongodb", "database"),
    ("mongoose", "database"),
    ("redis", "database"),
    ("ioredis", "database"),
    ("@prisma/client", "database"),
    ("knex", "database"),
];

/// Packages by import path, then `.` and the member.
const GO_EFFECTS: &[(&str, &str)] = &[
    ("os.Open", "filesystem"),
    ("os.OpenFile", "filesystem"),
    ("os.Create", "filesystem"),
    ("os.CreateTemp", "filesystem"),
    ("os.ReadFile", "filesystem"),
    ("os.WriteFile", "filesystem"),
    ("os.ReadDir", "filesystem"),
    ("os.Remove", "filesystem"),
    ("os.RemoveAll", "filesystem"),
    ("os.Rename", "filesystem"),
    ("os.Mkdir", "filesystem"),
    ("os.MkdirAll", "filesystem"),
    ("os.MkdirTemp", "filesystem"),
    ("os.Truncate", "filesystem"),
    ("os.Chmod", "filesystem"),
    ("io/ioutil", "filesystem"),
    ("path/filepath.Walk", "filesystem"),
    ("path/filepath.WalkDir", "filesystem"),
    ("os/exec", "process"),
    ("os.StartProcess", "process"),
    ("syscall.Exec", "process"),
    ("net.Dial", "network"),
    ("net.DialTCP", "network"),
    ("net.DialUDP", "network"),
    ("net.DialTimeout", "network"),
    ("net.Listen", "network"),
    ("net.ListenTCP", "network"),
    ("net.ListenUDP", "network"),
    ("net.ListenPacket", "network"),
    ("net/http", "network"),
    ("net/rpc", "network"),
    ("net/smtp", "network"),
    ("google.golang.org/grpc", "network"),
    ("database/sql", "database"),
    ("github.com/jackc/pgx", "database"),
    ("github.com/lib/pq", "database"),
    ("github.com/mattn/go-sqlite3", "database"),
    ("gorm.io/gorm", "database"),
    ("go.mongodb.org/mongo-driver", "database"),
    ("github.com/redis/go-redis", "database"),
    ("github.com/go-redis/redis", "database"),
];

/// Namespaces, then `/` and the name; an unqualified call is
/// `clojure.core`'s.
const CLOJURE_EFFECTS: &[(&str, &str)] = &[
    ("clojure.core/slurp", "filesystem"),
    ("clojure.core/spit", "filesystem"),
    ("clojure.core/file-seq", "filesystem"),
    ("clojure.java.io", "filesystem"),
    ("babashka.fs", "filesystem"),
    ("me.raynes.fs", "filesystem"),
    ("clojure.java.shell", "process"),
    ("babashka.process", "process"),
    ("clj-http.client", "network"),
    ("org.httpkit.client", "network"),
    ("org.httpkit.server", "network"),
    ("aleph.http", "network"),
    ("hato.client", "network"),
    ("ring.adapter.jetty", "network"),
    ("next.jdbc", "database"),
    ("clojure.java.jdbc", "database"),
    ("datomic.api", "database"),
    ("datomic.client.api", "database"),
    ("monger.core", "database"),
    ("monger.collection", "database"),
    ("taoensso.carmine", "database"),
];

// ---- reading a tree ----

fn text<'a>(n: Node, src: &'a [u8]) -> &'a str {
    n.utf8_text(src).unwrap_or("")
}

fn first_line(n: Node) -> u64 {
    n.start_position().row as u64 + 1
}

fn last_line(n: Node) -> u64 {
    n.end_position().row as u64 + 1
}

/// What `node` holds directly, in order.
fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    // Mutable by interface: `tree_sitter::Node::children` takes the
    // cursor it steps with through `&mut`.
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

/// What `node` holds directly that the grammar names, in order.
fn named_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    // Mutable by interface: `tree_sitter::Node::named_children` takes
    // the cursor it steps with through `&mut`.
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// What `node` holds directly in its field `field`, in order.
fn children_in<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    // Mutable by interface: `tree_sitter::Node::children_by_field_name`
    // takes the cursor it steps with through `&mut`.
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).collect()
}

/// What `visit` finds at `node` and, where it says to go into the node,
/// in what the node holds, in the order written. `visit` gives what it
/// finds at a node, and whether to go into it.
fn found_in<'t, T>(node: Node<'t>, visit: &dyn Fn(Node<'t>) -> (Vec<T>, bool)) -> Vec<T> {
    let (found, enter) = visit(node);
    if !enter {
        return found;
    }
    let within = children(node)
        .into_iter()
        .flat_map(|child| found_in(child, visit));
    found.into_iter().chain(within).collect()
}

/// The nearest enclosing node of one of `kinds`, if any.
fn enclosing<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    std::iter::successors(node.parent(), |n| n.parent()).find(|n| kinds.contains(&n.kind()))
}

/// The outermost enclosing node of one of `kinds`, if any.
fn outermost<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    std::iter::successors(node.parent(), |n| n.parent())
        .filter(|n| kinds.contains(&n.kind()))
        .last()
}

/// Where Rust binds a name: each kind of node that does, and the field
/// of it that holds the pattern. An empty field is every child that is
/// not a `parameter`, which is listed itself.
const RUST_BINDERS: &[(&str, &str)] = &[
    ("parameter", "pattern"),
    ("closure_parameters", ""),
    ("let_declaration", "pattern"),
    ("let_condition", "pattern"),
    ("for_expression", "pattern"),
    ("match_arm", "pattern"),
];
/// Where Go binds a name.
const GO_BINDERS: &[(&str, &str)] = &[
    ("parameter_declaration", "name"),
    ("short_var_declaration", "left"),
    ("var_spec", "name"),
    ("range_clause", "left"),
    ("type_switch_statement", "alias"),
];
/// Where TypeScript binds a name.
const TYPESCRIPT_BINDERS: &[(&str, &str)] = &[
    ("required_parameter", "pattern"),
    ("optional_parameter", "pattern"),
    ("variable_declarator", "name"),
    ("catch_clause", "parameter"),
    ("for_in_statement", "left"),
];

/// How many times `scope` binds `name`, by the `binders` of its
/// language: once is a name with one meaning throughout; more is a name
/// shadowed or bound again, whose meaning at a line takes the scopes.
fn bindings(scope: Node, name: &str, src: &[u8], binders: &[(&str, &str)]) -> usize {
    // How many times a pattern names it.
    let named = |pattern: Node| -> usize {
        found_in(pattern, &|c| {
            let names = c.kind().contains("identifier") && text(c, src) == name;
            (vec![usize::from(names)], true)
        })
        .into_iter()
        .sum()
    };
    // The patterns a node binds by.
    let patterns = |n: Node| -> Vec<usize> {
        binders
            .iter()
            .filter(|(kind, _)| n.kind() == *kind)
            .flat_map(|(_, field)| {
                if field.is_empty() {
                    named_children(n)
                        .into_iter()
                        .filter(|c| c.kind() != "parameter")
                        .collect()
                } else {
                    children_in(n, field)
                }
            })
            .map(named)
            .collect()
    };
    found_in(scope, &|n| (patterns(n), true)).into_iter().sum()
}

/// A type as a name: no generics, no pointer or reference marks.
fn bare_type(t: &str) -> String {
    t.split('<')
        .next()
        .unwrap_or(t)
        .split('[')
        .next()
        .unwrap_or(t)
        .trim_start_matches(['*', '&'])
        .trim()
        .to_owned()
}

/// `name` with its first segment replaced by what an alias says it
/// stands for, the segments joined by `sep`.
fn resolve(name: &str, sep: &str, aliases: &BTreeMap<String, String>) -> String {
    let (head, rest) = match name.split_once(sep) {
        Some((h, r)) => (h, Some(r)),
        None => (name, None),
    };
    match (aliases.get(head), rest) {
        (Some(full), Some(rest)) => format!("{full}{sep}{rest}"),
        (Some(full), None) => full.clone(),
        (None, _) => name.to_owned(),
    }
}

// ---- Rust ----

fn rust(root: Node, src: &[u8]) -> Vec<Found> {
    let aliases: BTreeMap<String, String> = found_in(root, &|n| {
        if n.kind() != "use_declaration" {
            return (Vec::new(), true);
        }
        let named = n
            .child_by_field_name("argument")
            .map_or_else(Vec::new, |arg| rust_use(arg, "", src));
        (named, false)
    })
    .into_iter()
    .collect();
    found_in(root, &|n| rust_found(n, src, &aliases))
}

/// What a Rust file's parse finds at `n`, and whether to go into it.
fn rust_found(n: Node, src: &[u8], aliases: &BTreeMap<String, String>) -> (Vec<Found>, bool) {
    match n.kind() {
        "use_declaration" | "mod_item" if n.child_by_field_name("body").is_none() => {
            (Vec::new(), false)
        }
        "function_item" => {
            let function = n.child_by_field_name("name").map(|name| {
                let name = text(name, src);
                Found::Function(Function {
                    name: match rust_owner(n) {
                        Some(o) => format!("{}::{name}", bare_type(text(o, src))),
                        None => name.to_owned(),
                    },
                    start: first_line(n),
                    end: last_line(n),
                })
            });
            (function.into_iter().collect(), true)
        }
        "call_expression" => {
            let call = n
                .child_by_field_name("function")
                .map(|callee| {
                    // `f::<T>(..)` calls `f`.
                    Some(callee)
                        .filter(|c| c.kind() == "generic_function")
                        .and_then(|c| c.child_by_field_name("function"))
                        .unwrap_or(callee)
                })
                .and_then(|callee| rust_call(callee, src, aliases))
                .map(Found::Call);
            (call.into_iter().collect(), true)
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            // The whole path once; the shorter paths inside it are not
            // visited.
            let name: String = text(n, src).split_whitespace().collect();
            let reference = Found::Reference(Reference {
                line: first_line(n),
                name: resolve(&name, "::", aliases),
            });
            (vec![reference], false)
        }
        "token_tree" => (rust_token_paths(n, src, aliases), true),
        "identifier" => {
            // A function called by a name a `use` line brought in.
            let called = n.parent().is_some_and(|p| {
                p.kind() == "call_expression" && p.child_by_field_name("function") == Some(n)
            });
            let reference = aliases.get(text(n, src)).filter(|_| called).map(|full| {
                Found::Reference(Reference {
                    line: first_line(n),
                    name: full.clone(),
                })
            });
            (reference.into_iter().collect(), true)
        }
        _ => (Vec::new(), true),
    }
}

/// The paths among a macro's arguments, which are tokens and not
/// expressions: a path in them is identifiers joined by `::` tokens. A
/// run of them is one path, an identifier alone is none.
fn rust_token_paths(tree: Node, src: &[u8], aliases: &BTreeMap<String, String>) -> Vec<Found> {
    let tokens = children(tree);
    // Whether the token at `i` goes on a path: an identifier after `::`
    // after an identifier that is itself on the path or begins it.
    let joins = |i: usize| {
        i >= 2
            && tokens[i].kind() == "identifier"
            && tokens[i - 1].kind() == "::"
            && tokens[i - 2].kind() == "identifier"
    };
    // A path begins at an identifier that goes on no path before it, and
    // runs for as long as the tokens two on from it go on.
    (0..tokens.len())
        .filter(|i| tokens[*i].kind() == "identifier" && !joins(*i))
        .filter_map(|i| {
            let rest = (i + 2..tokens.len())
                .step_by(2)
                .take_while(|j| joins(*j))
                .map(|j| text(tokens[j], src));
            let path: Vec<&str> = std::iter::once(text(tokens[i], src)).chain(rest).collect();
            (path.len() > 1).then(|| {
                Found::Reference(Reference {
                    line: first_line(tokens[i]),
                    name: resolve(&path.join("::"), "::", aliases),
                })
            })
        })
        .collect()
}

/// The module a `use` line says `name` comes from, when one brought it
/// in.
fn rust_module(name: &str, aliases: &BTreeMap<String, String>) -> Option<String> {
    aliases
        .get(name)
        .and_then(|full| full.rsplit_once("::"))
        .map(|(m, _)| m.to_owned())
}

/// What a Rust call's callee says it calls.
fn rust_call(callee: Node, src: &[u8], aliases: &BTreeMap<String, String>) -> Option<Call> {
    let line = first_line(callee);
    match callee.kind() {
        // `load(..)`, perhaps brought in by a `use` line.
        "identifier" => {
            let name = text(callee, src);
            let module = rust_module(name, aliases);
            Some(Call {
                line,
                name: name.to_owned(),
                module,
            })
        }
        // `x.save(..)`: a method on a value, where the text says the
        // value's type.
        "field_expression" => {
            let ty = rust_receiver(callee.child_by_field_name("value")?, src)?;
            let method = text(callee.child_by_field_name("field")?, src);
            // The type's module, when a `use` line brought the type in.
            let module = rust_module(&ty, aliases);
            Some(Call {
                line,
                name: format!("{ty}::{method}"),
                module,
            })
        }
        // `crate::store::load(..)`, `Store::new(..)`.
        "scoped_identifier" => {
            let path: String = text(callee, src).split_whitespace().collect();
            let resolved = resolve(&path, "::", aliases);
            // `Self` is the type of the `impl` it is written in.
            let own = resolved.strip_prefix("Self::").and_then(|rest| {
                let ty = enclosing(callee, &["impl_item"])?.child_by_field_name("type")?;
                Some(format!("{}::{rest}", bare_type(text(ty, src))))
            });
            let full = own.unwrap_or(resolved);
            let segments: Vec<&str> = full.split("::").collect();
            let (name, module) = match segments.as_slice() {
                [.., ty, f] if is_type(ty) => {
                    (format!("{ty}::{f}"), &segments[..segments.len() - 2])
                }
                [.., f] => ((*f).to_owned(), &segments[..segments.len() - 1]),
                [] => return None,
            };
            Some(Call {
                line,
                name,
                module: (!module.is_empty()).then(|| module.join("::")),
            })
        }
        _ => None,
    }
}

/// The type an `impl` or a trait gives the functions written in it.
fn rust_owner<'t>(n: Node<'t>) -> Option<Node<'t>> {
    enclosing(n, &["impl_item", "trait_item"]).and_then(|o| {
        o.child_by_field_name(if o.kind() == "impl_item" {
            "type"
        } else {
            "name"
        })
    })
}

/// A written type as the name its methods carry: `&mut Store` and
/// `store::Store` are `Store`, `Self` is the type of the `impl` it is
/// written in. `None` for a type with no one name (a tuple, a closure,
/// `impl Trait`).
fn rust_type(t: Node, src: &[u8]) -> Option<String> {
    match t.kind() {
        "type_identifier" if text(t, src) == "Self" => {
            rust_owner(t).map(|o| bare_type(text(o, src)))
        }
        "type_identifier" => Some(text(t, src).to_owned()),
        "reference_type" | "generic_type" => rust_type(t.child_by_field_name("type")?, src),
        "scoped_type_identifier" => Some(text(t.child_by_field_name("name")?, src).to_owned()),
        _ => None,
    }
}

/// The name a pattern binds, when it binds one: `x` and `mut x`.
fn rust_binding<'a>(pattern: Node, src: &'a [u8]) -> Option<&'a str> {
    match pattern.kind() {
        "identifier" => Some(text(pattern, src)),
        "mut_pattern" => pattern
            .named_child(0)
            .filter(|c| c.kind() == "identifier")
            .map(|c| text(c, src)),
        _ => None,
    }
}

/// The type a `let` gives its name by what it is set to, where the text
/// says it: a struct written out (`Store { .. }`), or `Store::new(..)`
/// and `Store::default()`, which return their own type by convention.
fn rust_value_type(value: Node, src: &[u8]) -> Option<String> {
    match value.kind() {
        "struct_expression" => rust_type(value.child_by_field_name("name")?, src),
        "call_expression" => {
            let f = value.child_by_field_name("function")?;
            if f.kind() != "scoped_identifier" {
                return None;
            }
            let made = text(f.child_by_field_name("name")?, src);
            let ty = f.child_by_field_name("path")?;
            if !matches!(made, "new" | "default") {
                return None;
            }
            match ty.kind() {
                "identifier" if text(ty, src) == "Self" => {
                    rust_owner(ty).map(|o| bare_type(text(o, src)))
                }
                "identifier" if is_type(text(ty, src)) => Some(text(ty, src).to_owned()),
                "scoped_identifier" => ty
                    .child_by_field_name("name")
                    .map(|n| text(n, src).to_owned())
                    .filter(|n| is_type(n)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The type of the value a method is called on, where the text of the
/// function it is in says it: `self`, a parameter with its type, or a
/// name a `let` above gave a type ([`rust_value_type`], or one written
/// after the name). `None` for anything else (a field, the result of a
/// call, a name bound by a pattern), whose type takes a type checker,
/// and for a name the function binds more than once or binds in a block
/// the call is not in, whose meaning at the call takes the scopes.
fn rust_receiver(value: Node, src: &[u8]) -> Option<String> {
    if value.kind() == "self" {
        return rust_owner(value).map(|o| bare_type(text(o, src)));
    }
    if value.kind() != "identifier" {
        return None;
    }
    let name = text(value, src);
    // A name the function binds more than once is shadowed somewhere,
    // and which binding the call sees takes the scopes: it says nothing.
    let outermost = outermost(value, &["function_item"])?;
    if bindings(outermost, name, src, RUST_BINDERS) != 1 {
        return None;
    }
    // The nearest closure or function that takes the name says its type;
    // a closure's parameter with no type written says nothing.
    // What the call is written in, from the nearest out to the function.
    let around_call: Vec<Node> = std::iter::successors(value.parent(), |n| n.parent())
        .take_while_inclusive(|n| n.kind() != "function_item")
        .collect();
    let binds = |p: &Node| {
        let pattern = if p.kind() == "parameter" {
            p.child_by_field_name("pattern")
        } else {
            Some(*p)
        };
        pattern.and_then(|b| rust_binding(b, src)) == Some(name)
    };
    let parameter = around_call
        .iter()
        .filter(|n| matches!(n.kind(), "closure_expression" | "function_item"))
        .filter_map(|n| n.child_by_field_name("parameters"))
        .flat_map(named_children)
        .find(binds);
    if let Some(p) = parameter {
        return rust_type(p.child_by_field_name("type")?, src);
    }
    let function = *around_call.last().filter(|n| n.kind() == "function_item")?;
    // The `let` of the name above the call, in a block the call is in.
    let around = |n: Node| {
        n.parent().is_some_and(|b| {
            b.start_byte() <= value.start_byte() && value.end_byte() <= b.end_byte()
        })
    };
    // The type each such `let` gives the name, in the order written: the
    // last one above the call is the one the call sees.
    let typed = found_in(function, &|n| {
        if n.start_byte() >= value.start_byte() {
            return (Vec::new(), false);
        }
        let is_the_let = n.kind() == "let_declaration"
            && n.end_byte() <= value.start_byte()
            && around(n)
            && n.child_by_field_name("pattern")
                .and_then(|b| rust_binding(b, src))
                == Some(name);
        let ty = is_the_let.then(|| match n.child_by_field_name("type") {
            Some(t) => rust_type(t, src),
            None => n
                .child_by_field_name("value")
                .and_then(|v| rust_value_type(v, src)),
        });
        (ty.into_iter().collect(), true)
    });
    typed.into_iter().last().flatten()
}

fn join_rust(prefix: &str, s: &str) -> String {
    if prefix.is_empty() {
        s.to_owned()
    } else {
        format!("{prefix}::{s}")
    }
}

/// A `use` tree's names: the last segment of each path (or its `as`
/// name) to the whole path.
/// Each is a name and the path it stands for, in the order written.
fn rust_use(n: Node, prefix: &str, src: &[u8]) -> Vec<(String, String)> {
    match n.kind() {
        "scoped_identifier" | "identifier" | "crate" | "super" => {
            let full = join_rust(prefix, &text(n, src).split_whitespace().collect::<String>());
            let last = full.rsplit("::").next().unwrap_or(&full).to_owned();
            vec![(last, full)]
        }
        // `self` in a list names the list's own path.
        "self" if !prefix.is_empty() => {
            let last = prefix.rsplit("::").next().unwrap_or(prefix).to_owned();
            vec![(last, prefix.to_owned())]
        }
        "use_as_clause" => n
            .child_by_field_name("path")
            .zip(n.child_by_field_name("alias"))
            .map(|(path, alias)| {
                let path: String = text(path, src).split_whitespace().collect();
                let full = if path == "self" {
                    prefix.to_owned()
                } else {
                    join_rust(prefix, &path)
                };
                (text(alias, src).to_owned(), full)
            })
            .into_iter()
            .collect(),
        "scoped_use_list" => {
            let inner = match n.child_by_field_name("path") {
                Some(p) => join_rust(prefix, &text(p, src).split_whitespace().collect::<String>()),
                None => prefix.to_owned(),
            };
            n.child_by_field_name("list")
                .map_or_else(Vec::new, |list| rust_use(list, &inner, src))
        }
        "use_list" => named_children(n)
            .into_iter()
            .flat_map(|child| rust_use(child, prefix, src))
            .collect(),
        _ => Vec::new(),
    }
}

// ---- TypeScript ----

/// A module as a reference names it: no quotes, no `node:` prefix.
fn module_name(literal: &str) -> String {
    let m = literal.trim_matches(['"', '\'', '`']);
    m.strip_prefix("node:").unwrap_or(m).to_owned()
}

/// The identifiers of a member chain (`fs.promises.readFile`), or
/// `None` when it holds anything else (a call, `this`, an index).
fn member_chain(n: Node, src: &[u8]) -> Option<Vec<String>> {
    match n.kind() {
        "identifier" | "property_identifier" => Some(vec![text(n, src).to_owned()]),
        "member_expression" => {
            let object = member_chain(n.child_by_field_name("object")?, src)?;
            let property = text(n.child_by_field_name("property")?, src).to_owned();
            Some(object.into_iter().chain([property]).collect())
        }
        _ => None,
    }
}

/// The type written for the parameter `name` names, in the nearest
/// function that takes one of that name; `None` when none does, or its
/// type is not one name.
fn typescript_parameter(name: Node, src: &[u8]) -> Option<String> {
    let wanted = text(name, src);
    // A name bound again in the function (a `const` over a parameter,
    // say) says nothing.
    let functions = [
        "function_declaration",
        "generator_function_declaration",
        "method_definition",
        "arrow_function",
        "function_expression",
    ];
    if bindings(
        outermost(name, &functions)?,
        wanted,
        src,
        TYPESCRIPT_BINDERS,
    ) != 1
    {
        return None;
    }
    let parameter = std::iter::successors(name.parent(), |n| n.parent())
        .filter_map(|n| n.child_by_field_name("parameters"))
        .flat_map(named_children)
        .find(|p| p.child_by_field_name("pattern").map(|b| text(b, src)) == Some(wanted))?;
    let ty = parameter.child_by_field_name("type")?.named_child(0)?;
    (ty.kind() == "type_identifier").then(|| text(ty, src).to_owned())
}

/// The name of the class `n` is written in, when it is in one that has
/// a name.
fn typescript_class<'a>(n: Node, src: &'a [u8]) -> Option<&'a str> {
    enclosing(
        n,
        &["class_declaration", "abstract_class_declaration", "class"],
    )
    .and_then(|c| c.child_by_field_name("name"))
    .map(|c| text(c, src))
}

/// What a file's imports give: a module the file imports, as it names
/// it, or a name the file then uses, with what the import says of it.
enum Imported<T> {
    Module(String),
    Name(String, T),
}

/// What `found` gives: the modules as the imports of a file's parse,
/// and what each name stands for. A name given twice stands for what it
/// was given last.
fn imported<T>(found: Vec<Imported<T>>) -> (Vec<Found>, BTreeMap<String, T>) {
    let (modules, names): (Vec<_>, Vec<_>) = found.into_iter().partition_map(|i| match i {
        Imported::Module(module) => Either::Left(Found::Import(module)),
        Imported::Name(name, means) => Either::Right((name, means)),
    });
    (modules, names.into_iter().collect())
}

/// The string a call is given first, where its first argument is one.
fn first_string<'t>(call: Node<'t>) -> Option<Node<'t>> {
    call.child_by_field_name("arguments")?
        .named_child(0)
        .filter(|first| first.kind() == "string")
}

/// An imported name's module, and the member it names: none for a
/// default or namespace import, or a `require`.
type TypescriptImport = (String, Option<String>);

/// The names an `import` of `module` brings in, where `c` is a part of
/// it that names any.
fn typescript_import_names(c: Node, module: &str, src: &[u8]) -> Vec<Imported<TypescriptImport>> {
    match c.kind() {
        // `import fs from "fs"`: the default export.
        // `import * as fs from "fs"`.
        "import_clause" | "namespace_import" => named_children(c)
            .into_iter()
            .filter(|d| d.kind() == "identifier")
            .map(|d| Imported::Name(text(d, src).to_owned(), (module.to_owned(), None)))
            .collect(),
        // `import { readFile as read } from "fs"`.
        "import_specifier" => c
            .child_by_field_name("name")
            .map(|name| {
                let local = c.child_by_field_name("alias").unwrap_or(name);
                let member = Some(text(name, src).to_owned());
                Imported::Name(text(local, src).to_owned(), (module.to_owned(), member))
            })
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// What a TypeScript file imports at `n`, and whether to go into it.
fn typescript_imported(n: Node, src: &[u8]) -> (Vec<Imported<TypescriptImport>>, bool) {
    match n.kind() {
        "import_statement" => {
            let Some(source) = n.child_by_field_name("source") else {
                return (Vec::new(), false);
            };
            let module = module_name(text(source, src));
            let names = found_in(n, &|c| (typescript_import_names(c, &module, src), true));
            let all = std::iter::once(Imported::Module(module.clone())).chain(names);
            (all.collect(), false)
        }
        // `const fs = require("fs")`.
        "variable_declarator" => {
            let required = n
                .child_by_field_name("name")
                .zip(n.child_by_field_name("value"))
                .filter(|(name, value)| {
                    name.kind() == "identifier"
                        && value.kind() == "call_expression"
                        && value
                            .child_by_field_name("function")
                            .is_some_and(|f| text(f, src) == "require")
                })
                .and_then(|(name, value)| {
                    let module = module_name(text(first_string(value)?, src));
                    Some(Imported::Name(text(name, src).to_owned(), (module, None)))
                });
            (required.into_iter().collect(), true)
        }
        // `export { save } from "./store"`.
        "export_statement" => {
            let from = n
                .child_by_field_name("source")
                .map(|source| Imported::Module(module_name(text(source, src))));
            (from.into_iter().collect(), true)
        }
        // `require("./store")` wherever it is, and `import("./store")`.
        "call_expression" => {
            let loaded = n
                .child_by_field_name("function")
                .filter(|f| matches!(text(*f, src), "require" | "import"))
                .and_then(|_| first_string(n))
                .map(|first| Imported::Module(module_name(text(first, src))));
            (loaded.into_iter().collect(), true)
        }
        _ => (Vec::new(), true),
    }
}

fn typescript(root: Node, src: &[u8]) -> Vec<Found> {
    // Each imported name: the module, and the member it names.
    let (modules, imports) = imported(found_in(root, &|n| typescript_imported(n, src)));
    // What each imported name stands for, as a reference names it.
    let aliases: BTreeMap<String, String> = imports
        .iter()
        .map(|(local, (module, member))| {
            let full = match member {
                Some(m) => format!("{module}.{m}"),
                None => module.clone(),
            };
            (local.clone(), full)
        })
        .collect();
    let found = found_in(root, &|n| typescript_found(n, src, &imports, &aliases));
    modules.into_iter().chain(found).collect()
}

/// What a TypeScript call says it calls, as its name and its module.
fn typescript_call(
    n: Node,
    src: &[u8],
    imports: &BTreeMap<String, TypescriptImport>,
) -> Option<(String, Option<String>)> {
    let callee = n.child_by_field_name("function")?;
    match callee.kind() {
        // `load(..)`: the file's own, or imported.
        "identifier" => {
            let local = text(callee, src);
            Some(match imports.get(local) {
                Some((module, member)) => (
                    member.clone().unwrap_or_else(|| local.to_owned()),
                    Some(module.clone()),
                ),
                None => (local.to_owned(), None),
            })
        }
        // `store.save(..)` on an imported name: that module's function.
        // `this.save(..)`, and a method on a parameter with its type:
        // that type's method. A method on any other value is not a call
        // here.
        "member_expression" => {
            let method = text(callee.child_by_field_name("property")?, src);
            let object = callee.child_by_field_name("object")?;
            match object.kind() {
                "this" => {
                    typescript_class(object, src).map(|class| (format!("{class}.{method}"), None))
                }
                "identifier" => match imports.get(text(object, src)) {
                    Some((module, _)) => Some((method.to_owned(), Some(module.clone()))),
                    None => typescript_parameter(object, src).map(|ty| {
                        let module = imports.get(&ty).map(|(m, _)| m.clone());
                        (format!("{ty}.{method}"), module)
                    }),
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// What a TypeScript file's parse finds at `n`, and whether to go into
/// it.
fn typescript_found(
    n: Node,
    src: &[u8],
    imports: &BTreeMap<String, TypescriptImport>,
    aliases: &BTreeMap<String, String>,
) -> (Vec<Found>, bool) {
    let function = |name: String| {
        Found::Function(Function {
            name,
            start: first_line(n),
            end: last_line(n),
        })
    };
    match n.kind() {
        "import_statement" => (Vec::new(), false),
        "function_declaration" | "generator_function_declaration" => {
            let name = n
                .child_by_field_name("name")
                .map_or("default", |m| text(m, src));
            (vec![function(name.to_owned())], true)
        }
        "method_definition" => {
            let method = n.child_by_field_name("name").map(|name| {
                let name = text(name, src);
                function(
                    typescript_class(n, src).map_or(name.to_owned(), |c| format!("{c}.{name}")),
                )
            });
            (method.into_iter().collect(), true)
        }
        "variable_declarator" => {
            let named = n
                .child_by_field_name("name")
                .zip(n.child_by_field_name("value"))
                .filter(|(_, value)| {
                    matches!(value.kind(), "arrow_function" | "function_expression")
                })
                .map(|(name, _)| function(text(name, src).to_owned()));
            (named.into_iter().collect(), true)
        }
        "call_expression" => {
            let call = typescript_call(n, src, imports).map(|(name, module)| {
                Found::Call(Call {
                    line: first_line(n),
                    name,
                    module,
                })
            });
            (call.into_iter().collect(), true)
        }
        "member_expression" => {
            // The whole chain once, resolved through an import.
            let inside = n.parent().is_some_and(|p| {
                p.kind() == "member_expression" && p.child_by_field_name("object") == Some(n)
            });
            if inside {
                return (Vec::new(), false);
            }
            let reference = member_chain(n, src).and_then(|chain| {
                let module = aliases.get(&chain[0])?;
                Some(Found::Reference(Reference {
                    line: first_line(n),
                    name: format!("{module}.{}", chain[1..].join(".")),
                }))
            });
            (reference.into_iter().collect(), true)
        }
        "identifier" => {
            // Called or constructed: an imported name, or a global such
            // as `fetch`.
            let called = n.parent().is_some_and(|p| {
                matches!(p.kind(), "call_expression" | "new_expression")
                    && (p.child_by_field_name("function") == Some(n)
                        || p.child_by_field_name("constructor") == Some(n))
            });
            let reference = called.then(|| {
                let name = text(n, src);
                Found::Reference(Reference {
                    line: first_line(n),
                    name: aliases
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| name.to_owned()),
                })
            });
            (reference.into_iter().collect(), true)
        }
        _ => (Vec::new(), true),
    }
}

// ---- Go ----

/// The name a Go import is used by: the one given, or the path's last
/// segment that is not a major version (`pgx/v5` is `pgx`).
fn go_package(path: &str) -> &str {
    let (before, last) = match path.rsplit_once('/') {
        Some((before, last)) => (Some(before), last),
        None => (None, path),
    };
    let is_version =
        last.len() > 1 && last.starts_with('v') && last[1..].chars().all(|c| c.is_ascii_digit());
    match before {
        Some(before) if is_version => before.rsplit('/').next().unwrap_or(before),
        _ => last,
    }
}

/// The type written for the receiver or parameter `name` names, in the
/// nearest function that takes one of that name, as its methods carry
/// it (`*Store` is `Store`; a type of another package keeps the
/// package: `store.Store`). `None` when no function around it does.
fn go_parameter(name: Node, src: &[u8]) -> Option<String> {
    let wanted = text(name, src);
    // A name bound again in the function (`:=` in a nested block, a
    // `range`) says nothing.
    let functions = ["function_declaration", "method_declaration"];
    if bindings(outermost(name, &functions)?, wanted, src, GO_BINDERS) != 1 {
        return None;
    }
    let parameter = std::iter::successors(name.parent(), |n| n.parent())
        .flat_map(|n| {
            ["receiver", "parameters"]
                .into_iter()
                .filter_map(move |field| n.child_by_field_name(field))
        })
        .flat_map(named_children)
        .find(|p| {
            children_in(*p, "name")
                .iter()
                .any(|m| text(*m, src) == wanted)
        })?;
    parameter
        .child_by_field_name("type")
        .map(|t| bare_type(text(t, src)))
}

/// What a Go file imports at `n`, each name with the import path it
/// stands for, and whether to go into it.
fn go_imported(n: Node, src: &[u8]) -> (Vec<Imported<String>>, bool) {
    if n.kind() != "import_spec" {
        return (Vec::new(), true);
    }
    let Some(path) = n.child_by_field_name("path") else {
        return (Vec::new(), false);
    };
    let path = text(path, src).trim_matches(['"', '`']).to_owned();
    let local = n
        .child_by_field_name("name")
        .map(|m| text(m, src).to_owned())
        .unwrap_or_else(|| go_package(&path).to_owned());
    let named = (local != "_" && local != ".").then(|| Imported::Name(local, path.clone()));
    let all = std::iter::once(Imported::Module(path.clone())).chain(named);
    (all.collect(), false)
}

fn go(root: Node, src: &[u8]) -> Vec<Found> {
    let (modules, aliases) = imported(found_in(root, &|n| go_imported(n, src)));
    let found = found_in(root, &|n| go_found(n, src, &aliases));
    modules.into_iter().chain(found).collect()
}

/// What a Go call says it calls, as its name and its module.
fn go_call(
    n: Node,
    src: &[u8],
    aliases: &BTreeMap<String, String>,
) -> Option<(String, Option<String>)> {
    let f = n.child_by_field_name("function")?;
    match f.kind() {
        // `load(..)`: the package's own.
        "identifier" => Some((text(f, src).to_owned(), None)),
        // `store.Load(..)` through an import: that package's function.
        // `s.Save(..)` on a method's receiver or a parameter: its
        // type's method. A method on any other value is not a call
        // here.
        "selector_expression" => {
            let field = text(f.child_by_field_name("field")?, src);
            let o = f
                .child_by_field_name("operand")
                .filter(|o| o.kind() == "identifier")?;
            match aliases.get(text(o, src)) {
                Some(path) => Some((field.to_owned(), Some(path.clone()))),
                None => go_parameter(o, src).map(|ty| match ty.split_once('.') {
                    // `store.Store`: a type of an import.
                    Some((package, ty)) => (format!("{ty}.{field}"), aliases.get(package).cloned()),
                    None => (format!("{ty}.{field}"), None),
                }),
            }
        }
        _ => None,
    }
}

/// What a Go file's parse finds at `n`, and whether to go into it.
fn go_found(n: Node, src: &[u8], aliases: &BTreeMap<String, String>) -> (Vec<Found>, bool) {
    let function = |name: String| {
        Found::Function(Function {
            name,
            start: first_line(n),
            end: last_line(n),
        })
    };
    match n.kind() {
        "import_declaration" => (Vec::new(), false),
        "function_declaration" => {
            let named = n
                .child_by_field_name("name")
                .map(|name| function(text(name, src).to_owned()));
            (named.into_iter().collect(), true)
        }
        "method_declaration" => {
            let method = n.child_by_field_name("name").map(|name| {
                let receiver = n
                    .child_by_field_name("receiver")
                    .and_then(|r| r.named_child(0))
                    .and_then(|p| p.child_by_field_name("type"))
                    .map(|t| bare_type(text(t, src)));
                let name = text(name, src);
                function(receiver.map_or(name.to_owned(), |r| format!("{r}.{name}")))
            });
            (method.into_iter().collect(), true)
        }
        "call_expression" => {
            let call = go_call(n, src, aliases).map(|(name, module)| {
                Found::Call(Call {
                    line: first_line(n),
                    name,
                    module,
                })
            });
            (call.into_iter().collect(), true)
        }
        // `pkg.Name` as a value, and as a type.
        "selector_expression" | "qualified_type" => {
            let (operand, field) = if n.kind() == "qualified_type" {
                ("package", "name")
            } else {
                ("operand", "field")
            };
            let reference = n
                .child_by_field_name(operand)
                .zip(n.child_by_field_name(field))
                .filter(|(operand, _)| {
                    matches!(operand.kind(), "identifier" | "package_identifier")
                })
                .and_then(|(operand, field)| {
                    let path = aliases.get(text(operand, src))?;
                    Some(Found::Reference(Reference {
                        line: first_line(n),
                        name: format!("{path}.{}", text(field, src)),
                    }))
                });
            (reference.into_iter().collect(), true)
        }
        _ => (Vec::new(), true),
    }
}

// ---- Clojure ----

/// The forms of a list, in order, comments and discarded forms left out.
fn values<'t>(list: Node<'t>) -> Vec<Node<'t>> {
    children_in(list, "value")
}

/// A symbol as `ns/name` or `name`, without any metadata written on it.
fn symbol(n: Node, src: &[u8]) -> Option<String> {
    if n.kind() != "sym_lit" {
        return None;
    }
    let name = text(n.child_by_field_name("name")?, src);
    Some(match n.child_by_field_name("namespace") {
        Some(ns) => format!("{}/{name}", text(ns, src)),
        None => name.to_owned(),
    })
}

/// The aliases and referred names of an `ns` form's `:require` clauses,
/// and every namespace its `:require` and `:use` clauses name.
fn clojure_requires(ns: Node, src: &[u8]) -> Vec<Imported<String>> {
    values(ns)
        .into_iter()
        .filter(|clause| clause.kind() == "list_lit")
        .flat_map(|clause| {
            let parts = values(clause);
            match parts.first().map(|k| text(*k, src)) {
                Some(head @ (":require" | ":use")) => parts[1..]
                    .iter()
                    .flat_map(|spec| clojure_library(*spec, head == ":use", src))
                    .collect(),
                _ => Vec::new(),
            }
        })
        .collect()
}

/// What one library named in a `:require` clause gives, or in a `:use`
/// clause where `used`: the namespace, and from `:require` its alias
/// and the names referred from it.
fn clojure_library(spec: Node, used: bool, src: &[u8]) -> Vec<Imported<String>> {
    // `clojure.string`, bare.
    if let Some(lib) = symbol(spec, src) {
        return vec![Imported::Module(lib)];
    }
    if spec.kind() != "vec_lit" {
        return Vec::new();
    }
    let items = values(spec);
    let Some(lib) = items.first().and_then(|n| symbol(*n, src)) else {
        return Vec::new();
    };
    // After the library, an option and its value at a time.
    let names = items[1..]
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|_| !used)
        .flat_map(|[option, value]| match text(*option, src) {
            ":as" | ":as-alias" => symbol(*value, src)
                .map(|alias| Imported::Name(alias, lib.clone()))
                .into_iter()
                .collect_vec(),
            ":refer" if value.kind() == "vec_lit" => values(*value)
                .into_iter()
                .filter_map(|name| symbol(name, src))
                .map(|name| {
                    let full = format!("{lib}/{name}");
                    Imported::Name(name, full)
                })
                .collect(),
            _ => Vec::new(),
        });
    std::iter::once(Imported::Module(lib.clone()))
        .chain(names)
        .collect()
}

fn clojure(root: Node, src: &[u8]) -> Vec<Found> {
    let is_ns = |n: Node| {
        n.kind() == "list_lit"
            && values(n).first().and_then(|h| symbol(*h, src)).as_deref() == Some("ns")
    };
    let ns_forms: Vec<Node> = found_in(root, &|n| {
        if is_ns(n) {
            (vec![n], false)
        } else {
            (Vec::new(), true)
        }
    });
    let namespaces = ns_forms
        .iter()
        .map(|n| Found::Namespace(values(*n).get(1).and_then(|s| symbol(*s, src))));
    let (modules, aliases) = imported(
        ns_forms
            .iter()
            .flat_map(|n| clojure_requires(*n, src))
            .collect(),
    );
    let found = found_in(root, &|n| clojure_found(n, src, &aliases));
    namespaces.chain(modules).chain(found).collect()
}

/// What a Clojure file's parse finds at `n`, and whether to go into it.
fn clojure_found(n: Node, src: &[u8], aliases: &BTreeMap<String, String>) -> (Vec<Found>, bool) {
    if n.kind() != "list_lit" {
        return (Vec::new(), true);
    }
    let forms = values(n);
    let Some(head) = forms.first().and_then(|h| symbol(*h, src)) else {
        return (Vec::new(), true);
    };
    if head == "ns" {
        return (Vec::new(), false);
    }
    let defines = matches!(head.as_str(), "defn" | "defn-" | "defmacro" | "defmethod");
    let function = forms
        .get(1)
        .filter(|_| defines)
        .and_then(|m| symbol(*m, src))
        .map(|name| {
            Found::Function(Function {
                name,
                start: first_line(n),
                end: last_line(n),
            })
        });
    // The call: `ns/f`, a referred `f`, or the file's own `f`.
    let (called, module) = match head.split_once('/') {
        Some((ns, f)) if !ns.is_empty() && !f.is_empty() => (
            f.to_owned(),
            Some(aliases.get(ns).map_or(ns, String::as_str).to_owned()),
        ),
        _ => match aliases.get(&head).and_then(|full| full.split_once('/')) {
            Some((ns, f)) => (f.to_owned(), Some(ns.to_owned())),
            None => (head.clone(), None),
        },
    };
    let line = forms.first().map_or(first_line(n), |h| first_line(*h));
    let special = matches!(
        head.as_str(),
        "defn" | "defn-" | "defmacro" | "defmethod" | "def" | "fn" | "let" | "if" | "do"
    );
    let call = (!special).then_some(Found::Call(Call {
        line,
        name: called,
        module,
    }));
    let name = match head.split_once('/') {
        Some((ns, name)) if !ns.is_empty() && !name.is_empty() => {
            format!("{}/{name}", aliases.get(ns).map_or(ns, String::as_str))
        }
        _ => aliases
            .get(&head)
            .cloned()
            .unwrap_or_else(|| format!("clojure.core/{head}")),
    };
    let reference = Found::Reference(Reference { line, name });
    let found = function.into_iter().chain(call).chain([reference]);
    (found.collect(), true)
}

#[cfg(test)]
#[path = "tests/syntax.rs"]
mod tests;
