//! A lead and a builder, each in its own worktree, beside an auditor
//! reading the main checkout, hand their items over at once on one
//! shared store: the two merges race on two threads for the one phase
//! branch and meet at the merge lock, a lock between processes, which
//! only processes can show. Each lands, or the one that loses is
//! refused cleanly and lands when handed over again; the chain then
//! verifies and every file is on the phase branch, with the main
//! checkout untouched. What each seat's role allows, and the decisions,
//! actions and reviews of a phase, are tested on the functions that
//! decide them (`cmd/tests/role.rs`, `ris-core`'s `tests/command.rs`).

use crate::common;
use common::built::git;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "{agent}: ris {} failed: {}{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn commit(dir: &Path, file: &str, item: &str, agent: &str) {
    fs::write(dir.join(file), format!("{file}\n")).unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {file}"),
            "-m",
            &format!("Item: {item}\nAgent: {agent}"),
        ],
    );
}

#[test]
fn a_lead_and_a_builder_merge_at_once_and_both_land() {
    let base = std::env::temp_dir().join(format!("ris-three-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let main: PathBuf = base.join("repo");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    fs::write(main.join("README"), "base\n").unwrap();
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    ok(&main, "person", &["init", "--local"]);
    fs::write(
        main.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    fs::write(
        main.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.heron]\nrole = \"lead\"\n\
         [agents.rook]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n",
    )
    .unwrap();
    ok(&main, "person", &["phase", "open", "three seats"]);
    ok(&main, "person", &["item", "add", "the store"]);
    ok(&main, "person", &["item", "add", "the cli"]);
    // Each writing seat works in its own worktree, the lead included;
    // the main checkout stays on the main line and the auditor reads.
    ok(&main, "person", &["worktree", "heron"]);
    ok(&main, "person", &["worktree", "rook"]);
    let rook = base.join("repo-rook");
    let heron = base.join("repo-heron");
    ok(&heron, "heron", &["claim", "I-1"]);
    ok(&rook, "rook", &["claim", "I-2"]);

    // Lead and builder finish together, and their merges race on two
    // threads for the one phase branch: each hands its item over, and
    // the two hand-overs' merges meet at the lock. Each lands, or the
    // one that loses is refused cleanly and lands when handed over again.
    commit(&heron, "store.txt", "I-1", "heron");
    commit(&rook, "cli.txt", "I-2", "rook");
    let race: Vec<(PathBuf, &str, &str)> = vec![
        (heron.clone(), "heron", "I-1"),
        (rook.clone(), "rook", "I-2"),
    ];
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(race.len()));
    let handles: Vec<_> = race
        .into_iter()
        .map(|(dir, agent, item)| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                std::sync::Barrier::wait(&barrier);
                (
                    dir.clone(),
                    agent,
                    item,
                    common::worked(&dir, agent, &["done", item]),
                )
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(
        results.iter().any(|(.., out)| out.status.success()),
        "one merge lands"
    );
    for (dir, agent, item, out) in &results {
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(
                matches!(out.status.code(), Some(1 | 2)) && !err.trim().is_empty(),
                "{agent}'s losing merge says why: {err}"
            );
            common::lands(dir, agent, &["done", item]);
        }
    }

    // Both merged, the chain intact, and every file on the phase branch.
    let report = ok(&main, "person", &["report"]);
    for i in ["I-1", "I-2"] {
        assert!(report.contains(&format!("{i}   merged")), "{report}");
    }
    ok(&main, "person", &["verify"]);
    for f in ["store.txt", "cli.txt"] {
        let on = Command::new("git")
            .args(["cat-file", "-e", &format!("phase/P-1:{f}")])
            .current_dir(&main)
            .run()
            .status;
        assert!(on.success(), "{f} is on the phase branch");
        assert!(!main.join(f).exists(), "the main checkout is untouched");
    }
}
