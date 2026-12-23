//! A rules file is rendered, never written by hand: `ris rules
//! --render` gives it from the rules template and the project's own
//! part, and only the person runs it. Nothing here reads this
//! repository's own rules file, so a seat that changes the rules or the
//! project's part passes its checks with the file not yet rendered:
//! the closing merge of the phase renders it, and `ris rules --render
//! ... --check`, which CI runs on the main line, says whether a file is
//! current.
//!
//! What starts a process here is what only a process shows: the paths
//! read from the project's root wherever `ris` runs, and the rules file
//! rendered into the closing merge in git. What `ris rules` and `ris
//! init` write and refuse is tested on their functions in
//! `src/cmd/tests/rules.rs` and `src/cmd/tests/setup.rs`; the rest of
//! this file reads the rules as text, and starts nothing.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The project's own part and the rules file, from the repository root.
const SOURCE: &str = "docs/project-rules.md";
const RULES_FILE: &str = "AGENTS.md";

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

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs(common::GIT_IDENTITY)
        .run();
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The starter rules are the project's own part: none of their headings
/// is one of the rules every seat is given, and they name neither `ris`
/// nor this repository's code.
#[test]
fn the_starter_rules_are_the_projects_own_part() {
    let starter = include_str!("../src/starter-rules.md");
    for line in starter.lines().filter(|line| line.starts_with('#')) {
        assert!(!ris::project::RULES.lines().any(|general| general == line));
    }
    assert!(!starter.contains("ris ") && !starter.contains("crates/"));
}

/// The paths `ris rules` is given are from the project's root, wherever
/// in the project it runs: a starter installed and a file rendered from
/// a subdirectory land at the root. What the commands do with the paths
/// is tested on their functions in `src/cmd/tests/rules.rs`, and
/// `ris init`'s starter in `src/cmd/tests/setup.rs`.
#[test]
fn rules_paths_are_from_the_root_wherever_ris_runs() {
    let dir = scratch("rules-root");
    ok(&dir, "person", &["init"]);
    let sub = dir.join("src/deep");
    fs::create_dir_all(&sub).unwrap();
    let source = "rules/own.md";
    let target = "OWN.md";

    ok(&sub, "person", &["rules", "--starter", source]);
    assert!(dir.join(source).exists() && !sub.join(source).exists());
    ok(
        &sub,
        "person",
        &["rules", "--render", source, "--to", target],
    );
    assert!(dir.join(target).exists() && !sub.join(target).exists());
    fs::remove_dir_all(dir).unwrap();
}

/// This repository's own part of the rules, rendered, states that each
/// piece of knowledge is stated once, and that two pieces that only
/// read alike are not copies.
#[test]
fn this_repositorys_rules_state_each_piece_of_knowledge_once() {
    let flat = this_repositorys_rules();
    for words in [
        "Each piece of knowledge is stated once.",
        "is stated in one place, and every other place uses that one",
        "Duplication is a fault and not a matter of style",
        "What the rule counts is knowledge and not text",
        "a check holds the two in agreement",
    ] {
        assert!(flat.contains(words), "missing: {words}");
    }
}

/// The starter a project is seeded with states each piece of knowledge
/// once, under how code is judged.
#[test]
fn the_starter_rules_state_each_piece_of_knowledge_once() {
    let judged = starter_judged();
    for words in [
        "Each piece of knowledge is stated once.",
        "is stated in one place, and every other place uses that one",
        "Duplication is a fault and not a matter of style",
        "What counts is knowledge and not text",
        "a check holds the two in agreement",
    ] {
        assert!(judged.contains(words), "missing: {words}");
    }
}

/// The starter a project is seeded with holds code to simple, not easy,
/// under how code is judged.
#[test]
fn the_starter_rules_hold_code_to_simple_not_easy() {
    let judged = starter_judged();
    for words in [
        "Simple, not easy.",
        "Simple is un-interwoven",
        "That a design is easy is not a reason for it.",
        "that it works is a low bar, and not the one a change is held to",
        "Where a change does not take the simple design, it says why.",
    ] {
        assert!(judged.contains(words), "missing: {words}");
    }
}

/// This repository's own part of the rules, rendered, holds values
/// immutable, takes only measured speed as a reason to mutate, and puts
/// the mutation an outside interface demands in the shell.
#[test]
fn this_repositorys_rules_hold_values_immutable() {
    let flat = this_repositorys_rules();
    for words in [
        "Values are immutable, always",
        "The justification is speed, and the speed is measured",
        "a benchmark kept in the repository shows it",
        "A justification with no measurement is none.",
        "Scope is no justification",
        "a cell, a lock or an atomic",
        "Mutation is a value changing after a reader could have seen it.",
        "A value set once and only read after is not mutation",
        "the check on mutation does not count these four types",
        "A lazily computed static is not removed to satisfy the rule.",
        "is a hidden input, whose readers depend on the order things run in",
        "is put right by passing the value in",
        "the code does with the `itertools` crate, from an iterator to a value",
        "the place is in the shell",
        "The core has none.",
    ] {
        assert!(flat.contains(words), "missing: {words}");
    }
}

/// This repository's own part of the rules, rendered, has `ris` decide,
/// refuse and count from what the log records and never from wording,
/// with the scan for secrets the one exception; the seats' rules hold
/// an item and an auditor to the same.
#[test]
fn the_rules_decide_from_recorded_facts_not_wording() {
    let flat = this_repositorys_rules();
    for words in [
        "What `ris` decides, refuses or counts is worked out from the log and the store",
        "never guessed from the words of a text",
        "the fix is to record it, as a flag on the command or a key on the event",
        "The one exception is the scan for secrets",
    ] {
        assert!(flat.contains(words), "missing: {words}");
    }
    let seats = ris::project::RULES
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for words in [
        "An item that asks the code to decide, refuse or count something names the recorded fact it goes by",
        "Code that decides, refuses or counts from the words of a text, where a recorded fact should decide it, is a finding.",
    ] {
        assert!(seats.contains(words), "missing: {words}");
    }
}

/// The starter a project is seeded with holds values immutable, under
/// how code is judged, in words for any language.
#[test]
fn the_starter_rules_hold_values_immutable() {
    let judged = starter_judged();
    for words in [
        "Immutable, always.",
        "Where the language lets a value be immutable, it is",
        "The justification is speed, and it is measured",
        "A justification with no measurement is none",
        "the core of the code has none",
    ] {
        assert!(judged.contains(words), "missing: {words}");
    }
}

/// This repository's own part of the rules, rendered as the seats read
/// it, with each run of white space made one space.
fn this_repositorys_rules() -> String {
    let part = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/project-rules.md"
    ))
    .unwrap();
    ris::rules_file::render(SOURCE, RULES_FILE, &part)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The starter rules' section on how code is judged, to the end.
fn starter_judged() -> &'static str {
    include_str!("../src/starter-rules.md")
        .split("## How we judge code")
        .nth(1)
        .expect("a section on how code is judged")
}

/// A directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ris-rules-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs")).unwrap();
    dir
}

/// A phase that changes the project's part closes with the rules file
/// rendered into the closing merge, with no step of the person's; one
/// that changes nothing renders nothing; and a close whose checks fail
/// leaves the main line, and its rules file, where they were.
#[test]
fn closing_a_phase_renders_the_rules_file_into_the_closing_merge() {
    let dir = scratch("close");
    git(&dir, &["init", "-q", "-b", "main"]);
    ok(&dir, "person", &["init", "--local"]);
    // The checks pass until a file named `stop` is in the tree.
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"test ! -e stop\"\n",
    )
    .unwrap();
    fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n[agents.heron]\nrole = \"lead\"\n",
    )
    .unwrap();
    fs::write(dir.join(SOURCE), "# Ours\n\nThe first rule.\n").unwrap();
    ok(
        &dir,
        "person",
        &["rules", "--render", SOURCE, "--to", RULES_FILE],
    );
    // A rules file written by hand, which no close may touch.
    fs::write(dir.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let rendered =
        |part: &str| ris::rules_file::render(SOURCE, RULES_FILE, &format!("# Ours\n\n{part}\n"));
    let on_main = |file: &str| git(&dir, &["show", &format!("main:{file}")]) + "\n";
    // What a seat's merge leaves on the phase branch: `files` changed,
    // and the rules file as it was.
    let phase_commit = |branch: &str, files: &[(&str, &str)]| {
        git(&dir, &["switch", "-q", branch]);
        for (file, text) in files {
            fs::write(dir.join(file), text).unwrap();
        }
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "feat: change"]);
        git(&dir, &["rev-parse", "HEAD"])
    };

    // The phase changes the project's part and never renders.
    ok(&dir, "person", &["phase", "open", "one"]);
    let tip = phase_commit("phase/P-1", &[(SOURCE, "# Ours\n\nThe second rule.\n")]);
    assert_eq!(
        fs::read_to_string(dir.join(RULES_FILE)).unwrap(),
        rendered("The first rule.")
    );
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    // The main line holds the file as rendered, in the merge commit
    // itself: one commit past the phase's, differing from it in the
    // rules file alone, with nothing left uncommitted.
    assert_eq!(on_main(RULES_FILE), rendered("The second rule."));
    assert_eq!(git(&dir, &["rev-parse", "main^2"]), tip);
    assert_eq!(
        git(&dir, &["diff", "--name-only", "main^2", "main"]),
        RULES_FILE
    );
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    assert_eq!(on_main("CLAUDE.md"), "@AGENTS.md\n");

    // A phase that leaves the rules alone renders nothing.
    ok(&dir, "person", &["phase", "open", "two"]);
    phase_commit("phase/P-2", &[("a.txt", "a\n")]);
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert_eq!(git(&dir, &["diff", "--name-only", "main^2", "main"]), "");

    // A close refused by a failing check undoes the merge and the
    // rendering with it.
    ok(&dir, "person", &["phase", "open", "three"]);
    phase_commit(
        "phase/P-3",
        &[(SOURCE, "# Ours\n\nThe third rule.\n"), ("stop", "")],
    );
    let before = git(&dir, &["rev-parse", "main"]);
    let out = ris(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(!out.status.success(), "{out:?}");
    assert_eq!(git(&dir, &["rev-parse", "main"]), before);
    assert_eq!(on_main(RULES_FILE), rendered("The second rule."));
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    let _ = fs::remove_dir_all(&dir);
}

/// This repository's own part of the rules holds code to simple, not
/// easy, so the rules file rendered from it does. The test renders the
/// part as the person's command does, and reads no rendered file.
#[test]
fn this_repositorys_rules_hold_code_to_simple_not_easy() {
    let flat = this_repositorys_rules();
    for words in [
        "Code is simple, not easy.",
        "Simple is un-interwoven",
        "That a design is easy is not a reason for it.",
        "that it works is a low bar, and not the one a change is held to",
        "Where a change does not take the simple design, it says why.",
    ] {
        assert!(flat.contains(words), "missing: {words}");
    }
}

/// The rules every seat is given say that finding a fact out is the
/// seat's work: a decision never asks the person to, a seat that cannot
/// reach what would check one raises a setup fault and builds nothing on
/// it, and a fact from outside the repository is recorded with where and
/// when it was read.
#[test]
fn the_rules_keep_finding_a_fact_out_with_the_seat() {
    let rendered = ris::rules_file::render(SOURCE, RULES_FILE, "");
    let flat = rendered.split_whitespace().collect::<Vec<_>>().join(" ");
    for words in [
        "a decision never asks the person to find a fact out",
        "The facts it rests on are yours to check before you raise it, and its case quotes them",
        "name the host or the tool and the fact that needed it, take another item, \
         and build nothing on the unchecked fact",
        "with the page, the section, the words quoted and the date read",
    ] {
        assert!(flat.contains(words), "missing: {words}");
    }
}
