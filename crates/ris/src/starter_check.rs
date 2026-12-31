//! The check `ris init` starts a project with: the test command of the
//! build tool whose project file is at the repository's root, or no
//! check where no such file is there or more than one is, so that a
//! project is never held to a check it did not choose.
//!
//! [`TABLE`] is the one statement of which project file gives which
//! command. [`chosen`] decides from the files present, with no effect;
//! [`at_root`] looks for them; [`checks_file`] is the text of the checks
//! file for the choice. What `ris init` prints of the choice is
//! `render::init`.

use std::path::Path;

use itertools::Itertools;

use crate::config::CHECKS_FILE;
use crate::project::DIR;

/// The name the starter check is declared under.
pub const CHECK: &str = "test";

/// A project file and the check a project with that file starts with.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    /// The file, at the repository's root.
    pub file: &'static str,
    /// The command of the check.
    pub command: &'static str,
    /// What the command needs of the project beyond the file being
    /// there, where it needs anything.
    pub needs: Option<&'static str>,
}

/// Which project file gives which check. Each command is its tool's own
/// way of running a project's tests, as the tool's documentation gives
/// it; the pages were read on 2026-12-30 in each tool's repository.
pub static TABLE: [Row; 5] = [
    // `cargo test --help`, cargo 1.98.1, read 2026-12-30: "Execute all
    // unit and integration tests and build examples of a local
    // package", and of the flag, "--workspace  Test all packages in the
    // workspace".
    Row {
        file: "Cargo.toml",
        command: "cargo test --workspace",
        needs: None,
    },
    // npm, docs/lib/content/commands/npm-test.md in github.com/npm/cli
    // (branch latest), section "Description": "This runs a predefined
    // command specified in the `"test"` property of a package's
    // `"scripts"` object."
    Row {
        file: "package.json",
        command: "npm test",
        needs: Some("a `test` script under `scripts` in package.json"),
    },
    // Go, src/cmd/go/internal/test/test.go in github.com/golang/go
    // (branch master), the text of `go help test`: "'Go test' automates
    // testing the packages named by the import paths." And
    // src/cmd/go/internal/help/helpdoc.go, the text of `go help
    // packages`: "Relative patterns are also allowed, such as "go test
    // ./..." to test all subdirectories."
    Row {
        file: "go.mod",
        command: "go test ./...",
        needs: None,
    },
    // The Clojure CLI has no test command of its own: its guide,
    // content/guides/deps_and_cli.adoc in github.com/clojure/clojure-site
    // (branch master), section "Use a test runner to run all tests",
    // adds a `:test` alias to deps.edn whose `:exec-fn` is
    // `cognitect.test-runner.api/test`, and says "And then execute the
    // test runner using the default config (run all tests in -test
    // namespaces under the test/ dir):" before the command `clj
    // -X:test`. The runner's README (github.com/cognitect-labs/test-runner,
    // section "Invoke with `clojure -X` (exec style)") gives the same
    // command.
    Row {
        file: "deps.edn",
        command: "clj -X:test",
        needs: Some(
            "a `:test` alias in deps.edn that runs a test runner, as the Clojure CLI's guide sets one up",
        ),
    },
    // Leiningen, doc/TUTORIAL.md in github.com/technomancy/leiningen
    // (branch stable), section "Tests": "The built-in `test` command
    // wraps the basic runner from `clojure.test`", and "Running `lein
    // test` from the command-line is suitable for regression testing".
    Row {
        file: "project.clj",
        command: "lein test",
        needs: None,
    },
];

/// What `ris init` starts the checks file with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Starter {
    /// One project file is at the root: its row's check.
    Fits(&'static Row),
    /// None of the table's files is at the root: no check.
    NoProjectFile,
    /// More than one is, these: no check, since nothing says which of
    /// them the project is built with.
    Several(Vec<&'static str>),
}

/// The starter for a repository whose root holds the files `present`.
/// A file the table does not list plays no part.
pub fn chosen(present: &[&str]) -> Starter {
    let found: Vec<&'static Row> = TABLE
        .iter()
        .filter(|row| present.contains(&row.file))
        .collect();
    match found.as_slice() {
        [] => Starter::NoProjectFile,
        [one] => Starter::Fits(one),
        several => Starter::Several(several.iter().map(|row| row.file).collect()),
    }
}

/// The starter for the repository at `root`, from which of the table's
/// files are there.
pub fn at_root(root: &Path) -> Starter {
    let present: Vec<&str> = TABLE
        .iter()
        .map(|row| row.file)
        .filter(|file| root.join(file).is_file())
        .collect();
    chosen(&present)
}

/// The table's files as a sentence lists them: "a, b or c".
pub fn files_listed() -> String {
    listed(&TABLE.iter().map(|row| row.file).collect::<Vec<_>>(), "or")
}

/// `files` as a sentence lists them, with `last` before the last.
pub fn listed(files: &[&str], last: &str) -> String {
    match files {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [most @ .., end] => format!("{} {last} {end}", most.iter().join(", ")),
    }
}

/// What every checks file opens with: what a check is and when it runs.
const HEADER: &str = "\
# Project checks: a command and its pass condition (exit status zero).
# An item is held to every check here, or to those given with
# `ris item add --check <name>`.
# A check runs at `ris done` and `ris merge`. One with the line
# `when = \"after-merge\"` is left out of both and run by ris on the
# phase's branch once a merge lands; `ris phase close` waits for it to
# pass on the phase's last commit.
";

/// The checks file `ris init` writes for `starter`: the check that
/// fits, with the file it was chosen from, or no check, with why and an
/// example to fill in.
pub fn checks_file(starter: &Starter) -> String {
    match starter {
        Starter::Fits(row) => {
            let needs = row
                .needs
                .map(|needs| format!("# The command needs {needs}.\n"))
                .unwrap_or_default();
            format!(
                "{HEADER}\n\
                 # `ris init` wrote this check because {file} is at the repository's\n\
                 # root. It is a starting point: change the command, or add checks,\n\
                 # by editing this file.\n\
                 {needs}\
                 [checks.{CHECK}]\n\
                 command = \"{command}\"\n",
                file = row.file,
                command = row.command,
            )
        }
        Starter::NoProjectFile => none_written(&format!(
            "the repository's root holds none of\n# {}.",
            files_listed()
        )),
        Starter::Several(files) => none_written(&format!(
            "the repository's root holds\n# {}, and nothing says which the project is built with.",
            listed(files, "and")
        )),
    }
}

/// A checks file with no check, saying `why` and how to add one.
fn none_written(why: &str) -> String {
    format!(
        "{HEADER}\n\
         # `ris init` wrote no check: {why}\n\
         # Add the project's own below before adding items: an item takes its\n\
         # checks when it is added, and with none declared it is held to no\n\
         # check and is done only on attached evidence (`ris done --evidence\n\
         # <file>`). An example, to uncomment and change:\n\
         #\n\
         # [checks.{CHECK}]\n\
         # command = \"make test\"\n"
    )
}

/// Where the checks file is, from the repository's root.
pub fn path() -> String {
    format!("{DIR}/{CHECKS_FILE}")
}

#[cfg(test)]
#[path = "tests/starter_check.rs"]
mod tests;
