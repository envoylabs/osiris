//! A rules file is rendered, never written by hand: `ris rules
//! --render` gives it from the rules template and the project's own
//! part, and only the person runs it. Nothing here reads this
//! repository's own rules file, so a seat that changes the rules or the
//! project's part passes its checks with the file not yet rendered:
//! the closing merge of the phase renders it, and `ris rules --render
//! ... --check`, which CI runs on the main line, says whether a file is
//! current.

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

#[test]
fn init_renders_editable_starter_rules_in_both_layouts() {
    let starter = include_str!("../src/starter-rules.md");
    for (init, source, target) in [
        (vec!["init"], SOURCE, "OSIRIS.md"),
        (
            vec!["init", "--local"],
            ".osiris/project-rules.md",
            ".osiris/OSIRIS.md",
        ),
    ] {
        let dir = scratch("starter");
        ok(&dir, "person", &init);
        assert_eq!(fs::read_to_string(dir.join(source)).unwrap(), starter);
        assert_eq!(
            fs::read_to_string(dir.join(target)).unwrap(),
            ris::rules_file::render(source, target, starter)
        );
        fs::write(dir.join(source), "").unwrap();
        ok(&dir, "person", &["rules", "--starter", source]);
        ok(
            &dir,
            "person",
            &["rules", "--render", source, "--to", target],
        );
        assert_eq!(
            fs::read_to_string(dir.join(target)).unwrap(),
            ris::rules_file::render(source, target, "")
        );
        let new_source = "alternative.md";
        assert!(
            !ris(&dir, "heron", &["rules", "--starter", new_source])
                .status
                .success()
        );
        assert!(!dir.join(new_source).exists());
        ok(&dir, "person", &["rules", "--starter", new_source]);
        assert_eq!(fs::read_to_string(dir.join(new_source)).unwrap(), starter);
        fs::remove_dir_all(dir).unwrap();
    }
    for line in starter.lines().filter(|line| line.starts_with('#')) {
        assert!(!ris::project::RULES.lines().any(|general| general == line));
    }
    assert!(!starter.contains("ris ") && !starter.contains("crates/"));
}

/// The paths `ris rules` is given are from the project's root, wherever
/// in the project it runs: a starter installed and a file rendered from
/// a subdirectory land at the root. `--starter` with `--check` is
/// refused and writes nothing, since a check writes nothing.
#[test]
fn rules_paths_are_from_the_root_and_a_starter_is_not_checked() {
    let dir = scratch("rules-root");
    ok(&dir, "person", &["init"]);
    let sub = dir.join("src/deep");
    fs::create_dir_all(&sub).unwrap();
    let source = "rules/own.md";
    let target = "OWN.md";

    let refused = ris(&sub, "person", &["rules", "--starter", source, "--check"]);
    assert!(!refused.status.success());
    assert!(!dir.join(source).exists() && !sub.join(source).exists());

    ok(&sub, "person", &["rules", "--starter", source]);
    assert!(dir.join(source).exists() && !sub.join(source).exists());
    ok(
        &sub,
        "person",
        &["rules", "--render", source, "--to", target],
    );
    assert!(dir.join(target).exists() && !sub.join(target).exists());
    ok(
        &sub,
        "heron",
        &["rules", "--render", source, "--to", target, "--check"],
    );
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

#[test]
fn init_preserves_and_renders_an_existing_project_source() {
    let dir = scratch("starter-existing");
    fs::write(dir.join(SOURCE), "Our rule.\n").unwrap();
    ok(&dir, "person", &["init"]);
    assert_eq!(fs::read_to_string(dir.join(SOURCE)).unwrap(), "Our rule.\n");
    assert_eq!(
        fs::read_to_string(dir.join("OSIRIS.md")).unwrap(),
        ris::rules_file::render(SOURCE, "OSIRIS.md", "Our rule.\n")
    );
    fs::remove_dir_all(dir).unwrap();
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

/// `--check` writes nothing and says whether the file is current, for
/// a seat as for the person: exit 3 and the first differing line when
/// it is not.
#[test]
fn the_check_says_whether_a_rules_file_is_current_and_writes_nothing() {
    let dir = scratch("check");
    ok(&dir, "person", &["init"]);
    fs::write(dir.join(SOURCE), "# Ours\n\nOne rule of our own.\n").unwrap();
    let check = ["rules", "--render", SOURCE, "--to", RULES_FILE, "--check"];

    // No rules file yet: an error, and the check does not make one.
    assert!(!ris(&dir, "heron", &check).status.success());
    assert!(!dir.join(RULES_FILE).exists());

    ok(
        &dir,
        "person",
        &["rules", "--render", SOURCE, "--to", RULES_FILE],
    );
    for who in ["person", "heron", "wren"] {
        let text = ok(&dir, who, &check);
        assert!(
            text.contains("AGENTS.md is what the rules and docs/project-rules.md render"),
            "{text}"
        );
    }
    let out = ris(
        &dir,
        "heron",
        &[
            "--json", "rules", "--render", SOURCE, "--to", RULES_FILE, "--check",
        ],
    );
    common::validate_output(&check, &String::from_utf8_lossy(&out.stdout));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["data"]["current"], true, "{v}");
    assert_eq!(v["data"]["checked"], RULES_FILE);

    // The project's part changes and the file is not rendered again.
    fs::write(dir.join(SOURCE), "# Ours\n\nAnother rule.\n").unwrap();
    let before = fs::read_to_string(dir.join(RULES_FILE)).unwrap();
    let out = ris(&dir, "heron", &check);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("AGENTS.md is not what the rules and docs/project-rules.md render"),
        "{err}"
    );
    assert!(
        err.contains("in the file: \"One rule of our own.\""),
        "{err}"
    );
    assert!(err.contains("rendered:    \"Another rule.\""), "{err}");
    assert!(
        err.contains("the person runs `ris rules --render docs/project-rules.md --to AGENTS.md`"),
        "{err}"
    );
    assert_eq!(fs::read_to_string(dir.join(RULES_FILE)).unwrap(), before);
    let out = ris(
        &dir,
        "heron",
        &[
            "--json", "rules", "--render", SOURCE, "--to", RULES_FILE, "--check",
        ],
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"]["kind"], "check_failed", "{v}");
    let _ = fs::remove_dir_all(&dir);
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
    let out = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        out.contains(
            "closing merge: rendered AGENTS.md from the rules and docs/project-rules.md, which the phase changed; the merge carries it"
        ),
        "{out}"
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
    ok(
        &dir,
        "heron",
        &["rules", "--render", SOURCE, "--to", RULES_FILE, "--check"],
    );

    // A phase that leaves the rules alone renders nothing.
    ok(&dir, "person", &["phase", "open", "two"]);
    phase_commit("phase/P-2", &[("a.txt", "a\n")]);
    let out = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(out.contains("closing merge: phase/P-2 into main"), "{out}");
    assert!(!out.contains("rendered"), "{out}");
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
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("the merge was undone"), "{err}");
    assert_eq!(git(&dir, &["rev-parse", "main"]), before);
    assert_eq!(on_main(RULES_FILE), rendered("The second rule."));
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    let _ = fs::remove_dir_all(&dir);
}

/// The command writes that same file, for the person and nobody else.
#[test]
fn the_person_renders_a_rules_file_and_a_seat_is_refused() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ris-rules-render-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs")).unwrap();
    assert!(ris(&dir, "person", &["init"]).status.success());
    fs::write(dir.join(SOURCE), "# Ours\n\nOne rule of our own.\n").unwrap();
    let render = ["rules", "--render", SOURCE, "--to", RULES_FILE];

    // A seat never writes its own rules, whatever its role.
    for seat in ["heron", "wren"] {
        let out = ris(&dir, seat, &render);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{seat} rendered the rules");
        assert!(err.contains("only the person renders"), "{err}");
        assert!(!dir.join(RULES_FILE).exists());
    }

    let out = ris(&dir, "person", &render);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("rendered AGENTS.md from the rules and docs/project-rules.md"),
        "{text}"
    );
    let written = fs::read_to_string(dir.join(RULES_FILE)).unwrap();
    assert_eq!(
        written,
        ris::rules_file::render(SOURCE, RULES_FILE, "# Ours\n\nOne rule of our own.\n")
    );
    // The rules ris prints are in it whole, and the project's part.
    let rules = String::from_utf8(ris(&dir, "person", &["rules"]).stdout).unwrap();
    assert!(written.contains(rules.trim_end()), "the template, whole");
    assert!(written.ends_with("One rule of our own.\n"), "{written}");

    // Again changes nothing, and says so.
    let out = ris(
        &dir,
        "person",
        &["--json", "rules", "--render", SOURCE, "--to", RULES_FILE],
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["data"]["changed"], false, "{v}");
    assert_eq!(v["data"]["rendered"], RULES_FILE);

    // A path outside the directory is refused, and nothing is written
    // there. Built from pieces: no rooted path stands in the tree.
    let outside = format!("..{}escaped.md", '/');
    let out = ris(
        &dir,
        "person",
        &["rules", "--render", SOURCE, "--to", &outside],
    );
    assert!(!out.status.success());
    assert!(!dir.with_file_name("escaped.md").exists());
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
