//! `tools/write-schema.sh` and `tools/write-golden.sh`, the tools this
//! repository declares for bringing its two generated files up to date,
//! each run by `sh` against a stand-in for cargo, so nothing is built.

use crate::common;
use crate::scripted_phase;

use std::path::{Path, PathBuf};
use std::process::Output;

const WRITE_SCHEMA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/write-schema.sh");
const WRITE_GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/write-golden.sh");

/// What the script at `script` printed and how it ended, run in `dir`
/// against the stand-in cargo there.
fn tool(script: &str, dir: &Path) -> Output {
    common::tool_script("sh", script, dir, &[])
}

/// A directory for `write-schema` to run in, holding a committed schema
/// that says `before`, and the schema's path in it.
fn with_schema(name: &str, before: &str) -> (PathBuf, PathBuf) {
    let dir = common::tool_scratch(&format!("write-schema-{name}"));
    let schema = dir.join(ris::schema::PATH);
    std::fs::create_dir_all(schema.parent().unwrap()).unwrap();
    std::fs::write(&schema, before).unwrap();
    (dir, schema)
}

/// The files beside the schema at `schema`, itself included.
fn beside(schema: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(schema.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn the_schema_cargo_runs_ris_for_replaces_the_committed_one() {
    let (dir, schema) = with_schema("written", "{\"old\": true}\n");
    // What cargo prints of the build goes to its standard error, and the
    // schema `ris schema` prints to its standard output.
    common::stand_in(
        &dir.join("bin/cargo"),
        "[ \"$*\" = \"run --quiet -p ris -- schema\" ] || { echo \"cargo got $*\" >&2; exit 5; }\n\
         echo '   Compiling ris v0.1.0' >&2\n\
         echo '{\"new\": true}'\n",
    );
    let out = tool(WRITE_SCHEMA, &dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!(
            "wrote {}; read its diff before committing it\n",
            ris::schema::PATH
        )
    );
    assert_eq!(
        std::fs::read_to_string(&schema).unwrap(),
        "{\"new\": true}\n"
    );
    assert_eq!(beside(&schema), std::slice::from_ref(&schema));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_schema_that_was_not_generated_leaves_the_committed_one_as_it_was() {
    let (dir, schema) = with_schema("failed", "{\"old\": true}\n");
    // The run ends other than zero after printing part of a schema.
    common::stand_in(
        &dir.join("bin/cargo"),
        "echo '{\"half\":'\necho 'error: it did not compile' >&2\nexit 101\n",
    );
    let out = tool(WRITE_SCHEMA, &dir);
    assert!(!out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!(
            "error: it did not compile\n{} is left as it was: the schema was not generated\n",
            ris::schema::PATH
        )
    );
    assert_eq!(
        std::fs::read_to_string(&schema).unwrap(),
        "{\"old\": true}\n"
    );
    assert_eq!(beside(&schema), std::slice::from_ref(&schema));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `GOLDEN_TEST` names a test that is there: the file of its module,
/// beside this one, declares its function as a test. So a test renamed
/// or moved fails here until `GOLDEN_TEST` follows it, and then
/// `tools/write-golden.sh`, which still gives the old name, fails the
/// test below.
#[test]
fn the_golden_test_s_name_is_the_scripted_phase_s_test() {
    let (module, function) = scripted_phase::GOLDEN_TEST
        .split_once("::")
        .unwrap_or_else(|| panic!("{} has no module", scripted_phase::GOLDEN_TEST));
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/{module}.rs")),
    )
    .unwrap_or_else(|e| panic!("no file for the module {module}: {e}"));
    assert!(
        source.contains(&format!("#[test]\nfn {function}() {{\n")),
        "tests/{module}.rs declares no test {function}"
    );
}

#[test]
fn the_golden_file_is_written_by_the_scripted_phase_s_test_told_to_write_it() {
    let dir = common::tool_scratch("write-golden-written");
    // cargo is asked for that one test of the integration program, with
    // the variable that has it write the golden file set.
    common::stand_in(
        &dir.join("bin/cargo"),
        &format!(
            "[ \"$*\" = \"test -p ris --test integration {} -- --exact\" ] || {{ echo \"cargo got $*\"; exit 5; }}\n\
             [ -n \"${{{}:-}}\" ] || {{ echo 'the variable is not set'; exit 6; }}\n\
             echo 'test result: ok.'\n",
            scripted_phase::GOLDEN_TEST,
            scripted_phase::UPDATE_GOLDEN
        ),
    );
    let out = tool(WRITE_GOLDEN, &dir);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert_eq!(
        text,
        "test result: ok.\n\
         wrote crates/ris/tests/golden/scripted_phase.txt; read its diff before committing it\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_scripted_phase_that_fails_is_not_said_to_have_written_the_golden_file() {
    let dir = common::tool_scratch("write-golden-failed");
    common::stand_in(
        &dir.join("bin/cargo"),
        "echo 'test result: FAILED.'\nexit 101\n",
    );
    let out = tool(WRITE_GOLDEN, &dir);
    assert_eq!(out.status.code(), Some(101));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "test result: FAILED.\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
