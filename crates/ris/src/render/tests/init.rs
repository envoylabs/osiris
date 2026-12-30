//! What `ris init` prints states the starter check it wrote and the
//! file it chose it from, or that it wrote none and that the person
//! adds one, as text and as JSON.

use serde_json::json;

use super::init;
use crate::starter_check::{Starter, chosen};

#[test]
fn init_says_which_check_it_wrote_and_from_which_file() {
    let out = init("repo", false, &chosen(&["Cargo.toml"]));
    assert_eq!(
        out.text,
        "initialised .osiris and wrote OSIRIS.md (the agents' rules)\n  \
         check: wrote `test` in .osiris/checks.toml as `cargo test --workspace`, since Cargo.toml is in this directory;\n         \
         edit that file to change it\n  \
         next: point your agents' rules file at OSIRIS.md (for example `@OSIRIS.md` in CLAUDE.md),\n        \
         set the denylist and seats in .osiris/config.toml and checks in .osiris/checks.toml,\n        \
         then `ris phase open <goal>`"
    );
    assert_eq!(
        out.json,
        json!({
            "root": "repo",
            "local": false,
            "check": {"name": "test", "command": "cargo test --workspace", "from": "Cargo.toml"},
            "project_files": ["Cargo.toml"],
        })
    );
}

#[test]
fn init_says_what_a_command_needs_beyond_its_file() {
    let out = init("repo", true, &chosen(&["deps.edn"]));
    assert!(
        out.text.contains(
            "\n  check: wrote `test` in .osiris/checks.toml as `clj -X:test`, since deps.edn is in this directory;\n         \
             edit that file to change it\n         \
             it needs a `:test` alias in deps.edn that runs a test runner, as the Clojure CLI's guide sets one up\n  \
             next: set the denylist"
        ),
        "{}",
        out.text
    );
}

#[test]
fn init_says_that_it_wrote_no_check_and_that_the_person_adds_one() {
    let none = init("repo", true, &Starter::NoProjectFile);
    assert_eq!(
        none.text,
        "initialised .osiris with the rules inside it; nothing tracked changed\n  \
         (.osiris/ and CLAUDE.local.md are excluded in .git/info/exclude;\n   \
         CLAUDE.local.md imports .osiris/OSIRIS.md unless it already existed)\n  \
         check: wrote none in .osiris/checks.toml: no Cargo.toml, package.json, go.mod, deps.edn or project.clj is in this directory;\n         \
         add the project's own check to that file\n  \
         next: set the denylist and seats in .osiris/config.toml and checks in .osiris/checks.toml,\n        \
         then `ris phase open <goal>`"
    );
    assert_eq!(
        none.json,
        json!({"root": "repo", "local": true, "check": null, "project_files": []})
    );

    let two = init("repo", false, &chosen(&["go.mod", "package.json"]));
    assert!(
        two.text.contains(
            "\n  check: wrote none in .osiris/checks.toml: more than one project file is in this directory (package.json and go.mod),\n         \
             and nothing says which the project is built with; add the project's own check to that file\n"
        ),
        "{}",
        two.text
    );
    assert_eq!(
        two.json,
        json!({
            "root": "repo",
            "local": false,
            "check": null,
            "project_files": ["package.json", "go.mod"],
        })
    );
}
