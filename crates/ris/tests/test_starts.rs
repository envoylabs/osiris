//! `tools/test-starts.sh`, the tool this repository declares for timing
//! the starts of its test programs, run by `bash` against a stand-in for
//! cargo that names stand-in test programs, so nothing is built. It is a
//! bash script for bash's `time`, so the test runs it with `bash`, given
//! the script as an argument as the tool's declaration does.

use crate::common;
use common::Run as _;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The committed script.
const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-starts.sh");

/// A directory of the test's own, in its canonical form, with a `bin`
/// directory in it for the stand-in cargo.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-test-starts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

/// The script run in `dir` with `args`, with `dir/bin` first on PATH.
fn starts(dir: &Path, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new("bash")
        .arg(SCRIPT)
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .run()
}

/// Each line the script prints, for each program the stand-in cargo
/// names: its source, the program, and two times in seconds.
fn line_is_timed(line: &str, source: &str, program: &Path) -> bool {
    let Some(rest) = line.strip_prefix(&format!("{source} ({}): first start ", program.display()))
    else {
        return false;
    };
    let Some((first, second)) = rest.split_once("s, second ") else {
        return false;
    };
    let seconds = |t: &str| t.parse::<f64>().is_ok();
    seconds(first) && second.strip_suffix('s').is_some_and(seconds)
}

#[test]
fn each_test_program_cargo_built_is_timed_twice_one_line_for_each() {
    let dir = scratch("timed");
    let (lib, integration) = (dir.join("lib-prog"), dir.join("integration-prog"));
    for program in [&lib, &integration] {
        common::stand_in(program, "[ \"$1\" = --list ] && exit 0\nexit 9\n");
    }
    // cargo names what it built on its standard error, between lines
    // that are no program; it is given the script's arguments.
    common::stand_in(
        &dir.join("bin/cargo"),
        &format!(
            "[ \"$*\" = \"test --no-run -p ris\" ] || {{ echo \"cargo got $*\"; exit 5; }}\n\
             echo '   Compiling ris v0.1.0' >&2\n\
             echo '  Executable unittests src/lib.rs ({})' >&2\n\
             echo '  Executable tests/integration.rs ({})' >&2\n\
             echo '    Finished' >&2\n",
            lib.display(),
            integration.display()
        ),
    );
    let out = starts(&dir, &["-p", "ris"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        line_is_timed(lines[0], "unittests src/lib.rs", &lib),
        "{text}"
    );
    assert!(
        line_is_timed(lines[1], "tests/integration.rs", &integration),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn with_no_arguments_it_builds_the_whole_workspace_and_a_failed_build_is_printed() {
    let dir = scratch("failed");
    // With no arguments, cargo is asked for the workspace's programs.
    common::stand_in(
        &dir.join("bin/cargo"),
        "[ \"$*\" = \"test --no-run --workspace\" ] || { echo \"cargo got $*\"; exit 5; }\n\
         echo 'error: it did not compile' >&2\nexit 101\n",
    );
    let out = starts(&dir, &[]);
    assert!(!out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "error: it did not compile\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_program_that_fails_to_list_its_tests_is_said_to() {
    let dir = scratch("listing");
    let program = dir.join("broken-prog");
    common::stand_in(&program, "exit 3\n");
    common::stand_in(
        &dir.join("bin/cargo"),
        &format!(
            "echo '  Executable unittests src/lib.rs ({})' >&2\n",
            program.display()
        ),
    );
    let out = starts(&dir, &[]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert_eq!(
        text.matches("(it exited other than zero)").count(),
        2,
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
