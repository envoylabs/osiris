//! The preflight: before `ris up` starts any seat, whether the writing
//! seats can do the phase's work, read from the configuration.
//!
//! A seat runs the project's checks inside the agent tool's sandbox,
//! which lets it write only its own directory, the shared store and
//! what `[runner] write` adds, and reach only the hosts in `[runner]
//! network`. A build tool that writes a cache in the home directory, or
//! fetches dependencies from a registry, fails there unless the
//! configuration allows it. The preflight finds the build tools each
//! check runs, from a table of known ones, and lists each path and
//! host the configuration does not allow, with the line that allows
//! it. It also looks for each check's program where its name says: a
//! bare name on PATH, which a seat inherits, and a path where it is.
//!
//! This reads the configuration; it does not run the checks in a copy
//! of the sandbox, which is the agent tool's and is not reproduced
//! here. A tool not in the table is not checked. `[runner] preflight =
//! false` turns it off for a build that needs none of it.
//!
//! What a seat lacks of the agent tool it runs on, the tool itself or
//! its sign-in, is the preflight's too, and is in [`seats`].

use std::path::{Path, PathBuf};

use itertools::Itertools;

use crate::config::{ChecksConfig, RunnerConfig};

pub mod seats;

/// A build tool a check may run: the programs it is run as, the caches
/// it writes and the hosts it fetches dependencies from, at their
/// default locations.
struct Tool {
    name: &'static str,
    programs: &'static [&'static str],
    write: &'static [&'static str],
    network: &'static [&'static str],
}

/// Known build tools, at their defaults. Each tool's cache location is
/// its documented default with no environment override: `CARGO_HOME`,
/// `npm_config_cache`, `PIP_CACHE_DIR`, `UV_CACHE_DIR`, `GOMODCACHE`
/// and `GOCACHE` move them.
fn tools() -> Vec<Tool> {
    let mac = cfg!(target_os = "macos");
    vec![
        Tool {
            name: "cargo",
            programs: &["cargo"],
            write: &["~/.cargo/registry", "~/.cargo/git"],
            network: &["index.crates.io", "static.crates.io"],
        },
        Tool {
            name: "npm",
            programs: &["npm", "npx"],
            write: &["~/.npm"],
            network: &["registry.npmjs.org"],
        },
        Tool {
            name: "pip",
            programs: &["pip", "pip3"],
            write: if mac {
                &["~/Library/Caches/pip"]
            } else {
                &["~/.cache/pip"]
            },
            network: &["pypi.org", "files.pythonhosted.org"],
        },
        Tool {
            name: "uv",
            programs: &["uv"],
            write: &["~/.cache/uv"],
            network: &["pypi.org", "files.pythonhosted.org"],
        },
        Tool {
            name: "go",
            programs: &["go"],
            write: if mac {
                &["~/go/pkg/mod", "~/Library/Caches/go-build"]
            } else {
                &["~/go/pkg/mod", "~/.cache/go-build"]
            },
            network: &["proxy.golang.org", "sum.golang.org"],
        },
    ]
}

/// One thing a writing seat would lack. In `--json` output it is an
/// object whose `kind` is `program`, `write` or `network`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Missing {
    /// A check's program is not found: a bare name on the PATH a seat
    /// inherits, a path where it says.
    Program { check: String, program: String },
    /// A build tool's cache that `[runner] write` does not cover.
    Write { tool: String, path: String },
    /// A registry host that `[runner] network` does not allow.
    Network { tool: String, host: String },
}

/// What the writing seats would lack, in check order, each once. A
/// check runs in a copy of the repository, so a relative path it gives
/// is looked for from `root`, the repository's, and a shell runs it, so
/// a path it begins with `~/` is looked for in the home directory.
pub fn check(
    checks: &ChecksConfig,
    runner: &RunnerConfig,
    path: Option<&str>,
    root: &Path,
) -> Vec<Missing> {
    let home = crate::home::dir();
    let tools = tools();
    checks
        .checks
        .iter()
        .flat_map(|(name, c)| {
            let words = programs_in(&c.command);
            let program = own_program(&words, home.as_deref())
                .filter(|own| !found_from(root, own, path, home.as_deref()))
                .map(|own| Missing::Program {
                    check: name.clone(),
                    program: own.clone(),
                });
            let names: Vec<String> = words.iter().map(|w| file_name(w)).collect();
            let used = tools
                .iter()
                .filter(|t| names.iter().any(|n| t.programs.contains(&n.as_str())));
            let lacked: Vec<Missing> = used
                .flat_map(|t| {
                    let write = t
                        .write
                        .iter()
                        .filter(|w| {
                            !runner
                                .write
                                .iter()
                                .any(|allowed| covers(allowed, w, home.as_deref()))
                        })
                        .map(|w| Missing::Write {
                            tool: t.name.into(),
                            path: (*w).into(),
                        });
                    let network = t
                        .network
                        .iter()
                        .filter(|h| !runner.network.iter().any(|allowed| allows(allowed, h)))
                        .map(|h| Missing::Network {
                            tool: t.name.into(),
                            host: (*h).into(),
                        });
                    write.chain(network)
                })
                .collect();
            program.into_iter().chain(lacked)
        })
        .unique()
        .collect()
}

/// Shell builtins a check may start with, which are not looked for on
/// PATH.
const BUILTINS: &[&str] = &[
    "cd", "export", "set", "unset", "source", ".", "exec", "eval", "test", "[", "true", "false",
    "echo", "command", "exit", ":",
];

/// The programs a check's command runs: the first word of each simple
/// command between `&&`, `||`, `;` and `|`, past any `VAR=value`
/// assignments, as the command writes it.
fn programs_in(command: &str) -> Vec<String> {
    let spaced = command
        .replace("&&", ";")
        .replace("||", ";")
        .replace('|', ";");
    spaced
        .split(';')
        .filter_map(|part| {
            part.split_whitespace()
                .find(|w| !(w.contains('=') && !w.starts_with('=')))
        })
        .map(str::to_owned)
        .collect()
}

/// The name a program goes by, which a known tool is matched on: the
/// file name of a path, and a bare name as it is.
fn file_name(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map_or(program.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// The check's own program, which is looked for: the first of `words`
/// that is not a shell builtin. A relative path that follows a `cd` is
/// not looked for, since where it is depends on running the shell; one
/// under `home`, written with `~/`, is the same from any directory.
fn own_program<'a>(words: &'a [String], home: Option<&Path>) -> Option<&'a String> {
    let at = words.iter().position(|w| !BUILTINS.contains(&w.as_str()))?;
    let own = &words[at];
    let moved = words[..at].iter().any(|w| w == "cd");
    let unplaced = moved && is_path(own) && crate::home::expanded(own, home).is_relative();
    (!unplaced).then_some(own)
}

/// Whether `program` gives a path, which is looked for where it says,
/// and not a bare name, which is looked for on PATH.
fn is_path(program: &str) -> bool {
    program.contains('/')
}

/// Whether `program` is found: a path that exists, or a name in one of
/// the directories of `path` (PATH as a seat inherits it). A relative
/// path is looked for from the directory the process runs in. The
/// program is one no shell reads, so a leading `~/` is kept as written.
pub fn on_path(program: &str, path: Option<&str>) -> bool {
    found_from(Path::new(""), program, path, None)
}

/// Whether a shell's command run in `dir` finds `program`: a path that
/// exists, one written with `~/` under `home` and a relative one from
/// `dir`, or a name in one of the directories of `path`.
fn found_from(dir: &Path, program: &str, path: Option<&str>, home: Option<&Path>) -> bool {
    if is_path(program) {
        return dir.join(crate::home::expanded(program, home)).exists();
    }
    let Some(path) = path else {
        return false;
    };
    std::env::split_paths(path).any(|d| d.join(program).is_file())
}

/// Why a `program` that was looked for and not found was not found, as a
/// line says it after "is": a path is not where it says, and a bare name
/// is not on PATH.
pub fn not_found(program: &str) -> &'static str {
    if is_path(program) {
        "not found"
    } else {
        "not on PATH"
    }
}

/// Whether a `[runner] write` entry covers `need`: the same path or a
/// directory above it, `~/` being the home directory either way, and a
/// trailing `/**` or `/*` meaning the directory itself.
fn covers(allowed: &str, need: &str, home: Option<&Path>) -> bool {
    let expand = |s: &str| -> Option<PathBuf> {
        let s = s
            .trim_end_matches("/**")
            .trim_end_matches("/*")
            .trim_end_matches('/');
        // An entry gives a directory, so a bare `~` is the home
        // directory, here alone.
        crate::home::at_or_under(s, home)
    };
    // Compared as written when there is no home directory to expand.
    match (expand(allowed), expand(need)) {
        (Some(a), Some(n)) => n.starts_with(a),
        _ => Path::new(need).starts_with(allowed.trim_end_matches("/**")),
    }
}

/// Whether a `[runner] network` entry allows `host`: the same host, or
/// a `*.domain` wildcard over it.
fn allows(allowed: &str, host: &str) -> bool {
    match allowed.strip_prefix("*.") {
        Some(domain) => host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.')),
        None => allowed == host,
    }
}

/// The preflight's report: each missing thing on a line, then the
/// configuration lines that allow them, and how to turn it off.
pub fn render(missing: &[Missing]) -> String {
    let lines: String = missing
        .iter()
        .map(|m| match m {
            Missing::Program { check, program } => {
                format!(
                    "  check `{check}` runs `{program}`, which is {}; install it\n",
                    not_found(program)
                )
            }
            Missing::Write { tool, path } => {
                format!("  {tool} writes {path}, which [runner] write does not allow\n")
            }
            Missing::Network { tool, host } => {
                format!("  {tool} fetches from {host}, which [runner] network does not allow\n")
            }
        })
        .collect();
    let write: Vec<String> = missing
        .iter()
        .filter_map(|m| match m {
            Missing::Write { path, .. } => Some(format!("\"{path}\"")),
            _ => None,
        })
        .collect();
    let network: Vec<String> = missing
        .iter()
        .filter_map(|m| match m {
            Missing::Network { host, .. } => Some(format!("\"{host}\"")),
            _ => None,
        })
        .collect();
    let list = |key: &str, entries: &[String]| {
        if entries.is_empty() {
            String::new()
        } else {
            format!("    {key} = [{}]\n", entries.join(", "))
        }
    };
    let next = if write.is_empty() && network.is_empty() {
        String::new()
    } else {
        format!(
            "  next: add to [runner] in .osiris/config.toml, beside what is there:\n{}{}",
            list("write", &write),
            list("network", &network)
        )
    };
    format!(
        "preflight: the writing seats cannot run this project's checks yet\n{lines}{next}  then `ris up` again; or set preflight = false under [runner] if the build needs none of it"
    )
}

#[cfg(test)]
#[path = "tests/preflight.rs"]
mod tests;
