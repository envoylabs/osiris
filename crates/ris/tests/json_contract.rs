//! A stream's reader that hangs up early, as `ris log | head -1` does,
//! ends `ris` quietly. What each outcome prints, one envelope on stdout
//! carrying the format number and one a line for a stream, is tested on
//! `printed` in `crates/ris/src/tests/main.rs`; the top-level keys of
//! each command's data are pinned on the functions that build it, in
//! `crates/ris/src/render/tests/contract.rs` and there.

use crate::common;
use common::Run;

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// A new project in a directory of the test's own.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-json-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    assert!(ris(&dir, &["init"]).status.success());
    // A denylist, as a phase opens only with one; no git repository, so
    // no phase branches and no docs item.
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    dir
}

/// `ris <args>` in `dir` as the person.
fn ris(dir: &Path, args: &[&str]) -> std::process::Output {
    common::ris_command(dir, Some("person")).args(args).run()
}

#[test]
fn a_closed_reader_is_not_a_crash() {
    let dir = project("streams");
    // Enough events that the log is larger than a pipe's buffer, so a
    // reader that hangs up early is noticed by the writer.
    let backlog: String = (0..400)
        .map(|n| {
            format!(
                "[[item]]\ngoal = \"task {n} with a goal long enough to fill the pipe quickly\"\n\n"
            )
        })
        .collect();
    fs::write(dir.join("backlog.toml"), backlog).unwrap();
    for args in [
        &["phase", "open", "streams"][..],
        &["import", "backlog.toml"],
    ] {
        let out = ris(&dir, args);
        assert!(
            out.status.success(),
            "ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Read one line and hang up, as `ris log | head -1` does.
    // Mutable by interface: `std::process::Command` is configured, and a
    // spawned child's pipe taken, through `&mut self`.
    let mut child = common::ris_command(&dir, Some("person"))
        .args(["log"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let reader = BufReader::new(child.stdout.take().unwrap());
    let first = reader.lines().next().expect("a line").unwrap();
    assert!(first.contains("\"seq\":1"), "{first}");
    let out = common::finish(child, "ris log");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "{err}");
    assert!(out.status.success(), "a closed reader ends ris quietly");
}
