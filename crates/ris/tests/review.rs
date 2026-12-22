//! `ris phase review`, the person's review step before a close, as a
//! process: the review is recorded at the tip of the phase's work as git
//! gives it, a commit that moves the branch is read by the close, and the
//! open decisions are walked with the person's answers read from
//! standard input.
//!
//! What the review prints as a whole, and the refusals of a close never
//! reviewed and of a seat's review, are held once by the scripted phase
//! (`tests/golden/scripted_phase.txt`). Whether a review stands at a tip,
//! and what the close says where it does not, is `ris::review`'s, tested
//! in `src/tests/review.rs`; the summary's line for a phase reviewed and
//! not in `src/render/tests/summary_views.rs`.

use crate::common;
use common::built::git;
use common::{ris, ris_command};

use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use serde_json::{Value, json};

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn data(dir: &Path, args: &[&str]) -> Value {
    let a: Vec<&str> = std::iter::once("--json")
        .chain(args.iter().copied())
        .collect();
    let out = ok(dir, "person", &a);
    common::validate_output(args, &out);
    serde_json::from_str::<Value>(&out).unwrap()["data"].clone()
}

/// The person's command with `input` on its standard input, as lines.
fn with_input(dir: &Path, args: &[&str], input: &str) -> Output {
    // Mutable by interface: `std::process::Child` gives up the pipe to
    // its stdin only through `&mut self` (`child.stdin.take()`).
    let mut child = ris_command(dir, Some("person"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    common::finish(child, &format!("ris {}", args.join(" ")))
}

/// The project every test here starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "review",
    make: project,
};

/// A repository on `main` with a project in it, a lead and an auditor,
/// and P-1 open with its branch checked out here, so the person commits
/// and merges its items, and with two items added. The auditor's three
/// reviews of the phase are recorded, so what these tests read is the
/// person's review alone.
fn project(dir: &Path) {
    common::built::repository(
        dir,
        &[
            ("Cargo.toml", "[package]\nname = \"fixture\"\n"),
            ("src/lib.rs", "pub fn base() {}\n"),
        ],
        common::built::Init::Local,
    );
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n\
         [agents.wren]\nrole = \"auditor\"\n[spot_check]\nscope = 'off'\n",
    )
    .unwrap();
    common::built::person(dir, &["phase", "open", "review it"]);
    git(dir, &["switch", "-q", "phase/P-1"]);
    for goal in ["first", "second"] {
        common::built::person(dir, &["item", "add", goal, "--check", "ok"]);
    }
    for kind in ["code", "simplify", "security"] {
        let out = ris(dir, "wren", &["audit", "--review", kind]);
        assert!(out.status.success(), "{out:?}");
    }
}

/// A copy of [`PROJECT`] for the test `name`.
fn setup(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-review-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    PROJECT.copy_to(&dir)
}

/// Claim, finish and merge `item`, its commit adding a source file.
fn work(dir: &Path, item: &str) {
    ok(dir, "heron", &["claim", item]);
    let file = format!("src/{}.rs", item.to_lowercase().replace('-', "_"));
    fs::write(dir.join(&file), "pub fn f() {}\n").unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {item}"),
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ],
    );
    common::lands(dir, "heron", &["done", item]);
}

#[test]
fn the_review_is_recorded_at_the_tip_git_gives_and_a_commit_that_moves_it_is_read_by_the_close() {
    let dir = setup("tip");
    work(&dir, "I-1");
    work(&dir, "I-2");

    // Recorded at the head of the phase's branch, which is the map's.
    let review = data(&dir, &["phase", "review"]);
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    assert_eq!(review["phase"], "P-1");
    assert_eq!(review["tip"], json!(tip));
    assert_eq!(review["map"]["tip"], json!(tip));

    // A commit that is no item's moves the branch: the close reads the
    // new tip, and the review was of another.
    fs::write(
        dir.join("src/lib.rs"),
        "pub fn base() {}\npub fn more() {}\n",
    )
    .unwrap();
    git(&dir, &["commit", "-q", "-am", "chore: by hand"]);
    git(&dir, &["switch", "-q", "main"]);
    let out = ris(&dir, "person", &["phase", "close"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("its work has moved since"),
        "{out:?}"
    );

    // Reviewed at the new tip, it closes.
    ok(&dir, "person", &["phase", "review"]);
    ok(&dir, "person", &["phase", "close"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_review_walks_the_open_decisions_with_the_answers_from_standard_input() {
    let dir = setup("walk");
    let raise = |item: &str, question: &str| {
        ok(&dir, "heron", &["claim", item]);
        ok(
            &dir,
            "heron",
            &[
                "decision",
                "raise",
                "--substantive",
                "--about",
                item,
                "--question",
                question,
                "--option",
                "a",
                "--option",
                "b",
            ],
        )
    };
    raise("I-1", "which way?");

    // In JSON nothing is walked: the open decisions are listed.
    let review = data(&dir, &["phase", "review"]);
    assert_eq!(review["open"], json!(["D-1"]));
    assert_eq!(review["taken"], json!([]));

    // At the terminal the walk is `ris decide`'s: a key picks, a line
    // gives the rationale, and `s` skips.
    raise("I-2", "and then?");
    let out = with_input(&dir, &["phase", "review"], "1\nthe second\ns\n");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("which way?"), "{text}");
    assert!(text.contains("D-1 taken: option 1"), "{text}");
    assert!(text.contains("still open: D-2"), "{text}");
    assert!(
        text.contains("1 substantive decision(s) still open: `ris decide` takes them"),
        "{text}"
    );
    assert_eq!(
        data(&dir, &["decide"])["queue"].as_array().unwrap().len(),
        1
    );

    let _ = fs::remove_dir_all(&dir);
}
