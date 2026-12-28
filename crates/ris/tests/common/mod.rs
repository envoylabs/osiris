//! What every test that runs `ris` shares.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::sync::OnceLock;

use serde_json::Value;

pub mod built;
mod caught;
mod first_run;
mod lock;
mod once;
mod ris;
mod run;
mod scratch;
mod seat;
mod sources;
mod stand_in;
mod tool_script;
// As for dead code above: each test file uses its own part.
#[allow(unused_imports)]
pub use built::Build;
#[allow(unused_imports)]
pub use caught::panic_text;
#[allow(unused_imports)]
pub use first_run::first_run;
#[allow(unused_imports)]
pub use lock::{lock_owned, locked};
#[allow(unused_imports)]
pub use ris::{
    RIS, data, json, lands, ok, passed, printed, program_command, refusal, refused, ris,
    ris_command, valid_data, work_after, worked,
};
#[allow(unused_imports)]
pub use run::{Run, Spawned, describe, exited, finish, finish_within, gone, stop};
#[allow(unused_imports)]
pub use scratch::{fresh, place, scratch};
#[allow(unused_imports)]
pub use seat::{run_described, until_seats};
#[allow(unused_imports)]
pub use sources::{
    Call, Called, calls, crate_sources, found_in, named_from, nodes, parse_rust, places, read_from,
    read_test_sources, rust_sources, tests_dir, workspace_crates, workspace_root,
};
#[allow(unused_imports)]
pub use stand_in::{AGENT_PROGRAM, stand_in, stop_file, until_ready};
#[allow(unused_imports)]
pub(crate) use stand_in::{stop_file_before_seat, until_stopped};
#[allow(unused_imports)]
pub use tool_script::{tool_scratch, tool_script};

/// The tests' one wait and its deadline, from the file the library's
/// unit tests use too, so that both are stated once.
#[path = "../../src/tests/until.rs"]
mod until;
#[allow(unused_imports)]
pub(crate) use until::{DEADLINE, found_within, settled_within, until, until_some, until_within};

/// A fixed git identity for the `ris` a test runs. `ris` itself makes
/// commits (the closing merge, the rebase inside `ris merge`), and a
/// machine with no identity configured, such as a CI runner, would
/// otherwise refuse them. The environment is used rather than a config
/// file so the test's repository stays as a real one would be. The name
/// and the address are from the file the program's own tests use too,
/// so that both are stated once.
pub const GIT_IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", identity::NAME),
    ("GIT_AUTHOR_EMAIL", identity::EMAIL),
    ("GIT_COMMITTER_NAME", identity::NAME),
    ("GIT_COMMITTER_EMAIL", identity::EMAIL),
];

#[path = "../../src/tests/git_identity.rs"]
mod identity;

/// A JSON object's keys in order, from the file the library's unit
/// tests use too, so that both are stated once.
#[path = "../../src/tests/json_keys.rs"]
mod json_keys;
#[allow(unused_imports)]
pub(crate) use json_keys::keys;

/// The committed schema and its closing, from the file the library's
/// unit tests use too, so that both are stated once.
#[path = "../../src/tests/page_schema.rs"]
mod page_schema;
use page_schema::errors;

/// The commands whose data is validated on a log with no process, from
/// the file the library's unit tests use too, so that both are stated
/// once.
#[path = "../../src/tests/built_from_a_log.rs"]
pub(crate) mod built_from_a_log;

/// The committed schema of the `--json` contract, with every object
/// closed ([`page_schema::closed_schema`]), read once for the program.
fn closed_schema() -> &'static Value {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    SCHEMA.get_or_init(page_schema::closed_schema)
}

/// The command a list of arguments runs, as the schema calls it: the
/// subcommand path, such as `phase open`. `None` when the schema has no
/// such command.
pub fn command_of(args: &[&str]) -> Option<String> {
    let defs = closed_schema()["$defs"].as_object()?;
    let words: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| *a != "--json")
        .take_while(|a| !a.starts_with('-'))
        .collect();
    let known = |name: &str| defs.contains_key(&format!("data.{}", name.replace(' ', "_")));
    match words.as_slice() {
        [a, b, ..] if known(&format!("{a} {b}")) => Some(format!("{a} {b}")),
        [a, ..] if known(a) => Some((*a).to_owned()),
        _ => None,
    }
}

/// Check one envelope that `ris --json <args>` printed against the
/// schema: the envelope against the document, and a success's `data`
/// against the data of the command the arguments give. Panics, saying
/// what does not fit, when it does not.
pub fn validate(args: &[&str], envelope: &Value) {
    let schema = closed_schema();
    let said = errors(schema, envelope);
    assert!(
        said.is_empty(),
        "ris {}: not an envelope of the schema:\n  {}\n{envelope:#}",
        args.join(" "),
        said.join("\n  ")
    );
    if envelope["ok"] != true {
        return;
    }
    let command = command_of(args)
        .unwrap_or_else(|| panic!("ris {}: no command of the schema", args.join(" ")));
    let said = page_schema::misfits(
        schema,
        &format!("data.{}", command.replace(' ', "_")),
        &envelope["data"],
    );
    assert!(
        said.is_empty(),
        "ris {}: data is not data.{command} of the schema:\n  {}\n{:#}",
        args.join(" "),
        said.join("\n  "),
        envelope["data"]
    );
}

/// [`validate`] for everything `ris --json <args>` wrote to stdout: one
/// document, or for a stream one envelope per line.
pub fn validate_output(args: &[&str], stdout: &str) {
    match serde_json::from_str::<Value>(stdout) {
        Ok(envelope) => validate(args, &envelope),
        Err(_) => {
            for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
                let envelope: Value = serde_json::from_str(line)
                    .unwrap_or_else(|e| panic!("ris {}: {e}: {line}", args.join(" ")));
                validate(args, &envelope);
            }
        }
    }
}

/// Check the document a page draws against `page.<page>` of the
/// schema, with every object closed. Panics, saying what does not fit,
/// when it does not.
pub fn validate_page(page: &str, document: &Value) {
    page_schema::validate_page_in(closed_schema(), page, document)
}
