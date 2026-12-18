use ris::project::CliError;
use ris_core::event::Structure;
use ris_core::ids::{CheckId, CommitHash, EvidenceId, Hash, ItemId};

use super::{
    RebaseOutlook, Seen, holds_only_the_commit, merge_left_unrecorded, one_commit_beyond,
    refuse_rebase,
};

fn done(item: ItemId) -> Structure {
    Structure::ItemDone {
        item,
        evidence: Vec::new(),
    }
}

fn ran(item: ItemId, check: &str, passed: bool) -> Structure {
    Structure::CheckRan {
        item,
        check: CheckId(check.to_owned()),
        passed,
        evidence: EvidenceId(Hash([0; 32])),
    }
}

fn merged(item: ItemId, commit: &str) -> Structure {
    Structure::ItemMerged {
        item,
        commit: CommitHash(commit.to_owned()),
    }
}

#[test]
fn a_merge_left_unrecorded_is_one_whose_checks_passed_after_done_at_a_commit_no_merge_names() {
    let item = ItemId(7);
    let other = ItemId(8);
    let left = |log: &[Structure]| {
        let log: Vec<&Structure> = log.iter().collect();
        merge_left_unrecorded(&log, item, "abc", &["build", "test"])
    };
    // The merge's runs of both checks passed after the item was done.
    let landed = [
        ran(item, "test", true),
        done(item),
        ran(item, "build", true),
        ran(item, "test", true),
    ];
    assert!(left(&landed));

    // The runs before done are `ris done`'s own, not a merge's.
    assert!(!left(&[
        ran(item, "build", true),
        ran(item, "test", true),
        done(item)
    ]));
    // An item that is not done has no merge to record.
    assert!(!left(&[ran(item, "build", true), ran(item, "test", true)]));
    // One check has no run since done, or its run was another item's.
    assert!(!left(&[done(item), ran(item, "build", true)]));
    assert!(!left(&[
        done(item),
        ran(item, "build", true),
        ran(other, "test", true)
    ]));
    // The latest run of each check decides: a failure after a pass does
    // not stand as passed, and a pass after a failure does.
    assert!(!left(&[
        done(item),
        ran(item, "build", true),
        ran(item, "test", true),
        ran(item, "test", false),
    ]));
    assert!(left(&[
        done(item),
        ran(item, "build", true),
        ran(item, "test", false),
        ran(item, "build", true),
        ran(item, "test", true),
    ]));
    // A commit the log records as merged, for any item, is not left.
    let recorded: Vec<Structure> = landed.into_iter().chain([merged(other, "abc")]).collect();
    assert!(!left(&recorded));
    let elsewhere: Vec<Structure> = recorded
        .into_iter()
        .filter(|s| !matches!(s, Structure::ItemMerged { .. }))
        .chain([merged(other, "def")])
        .collect();
    assert!(left(&elsewhere));
}

#[test]
fn a_worktree_that_holds_more_than_the_commit_is_refused_naming_the_files() {
    let item = ItemId(7);
    let before = |status| refusal(holds_only_the_commit(item, status, Seen::BeforeChecks));
    assert_eq!(before(""), None);

    // Git's lines as `git` hands them over: the first has lost its
    // leading space, the others keep theirs.
    let why = before("M src/a.rs\n M src/b.rs\nA  staged.rs\n?? new.txt").unwrap();
    assert!(
        why.starts_with(
            "refused: your worktree holds changes that are not in I-7's commit \
             (src/a.rs, src/b.rs, staged.rs, new.txt), and the checks would run on them"
        ),
        "{why}"
    );
    assert!(why.contains("run `ris merge I-7` again"), "{why}");

    // Past ten, the rest are counted.
    let many: String = (0..13).map(|n| format!("?? f{n}\n")).collect();
    let why = before(&many).unwrap();
    assert!(why.contains("f9 and 3 more)"), "{why}");
    assert!(!why.contains("f10"), "{why}");

    // After the checks, the refusal says they did not check the commit.
    let why = refusal(holds_only_the_commit(item, "?? out.log", Seen::AfterChecks)).unwrap();
    assert!(
        why.starts_with("refused: your worktree changed while I-7's checks ran (out.log)"),
        "{why}"
    );
}

/// The message of a refusal, or `None` when nothing was refused.
fn refusal(result: Result<(), CliError>) -> Option<String> {
    match result {
        Ok(()) => None,
        Err(CliError::Other(why)) => Some(why),
        Err(other) => panic!("expected a refusal in words, got {other:?}"),
    }
}

#[test]
fn a_rebase_is_refused_on_a_conflict_or_a_rules_file_the_seat_cannot_write() {
    let item = ItemId(7);
    let files = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let all = |_: &str| true;
    let none = |_: &str| false;
    let rebase = |outlook, writable: &dyn Fn(&str) -> bool| {
        refusal(refuse_rebase(item, "rook", "phase/P-3", outlook, writable))
    };

    // A conflict is refused before the rebase starts, naming the files,
    // whatever the seat may write.
    let why = rebase(RebaseOutlook::Conflict(files(&["a.rs", "b.rs"])), &all).unwrap();
    assert!(
        why.starts_with(
            "refused: I-7 conflicts with work merged to phase/P-3 before it (in a.rs, b.rs)\n"
        ),
        "{why}"
    );
    assert!(
        why.contains("next: `git rebase phase/P-3` in your worktree"),
        "{why}"
    );

    // No conflict, and no rules file rewritten: it goes ahead, and
    // nothing is asked about what the seat may write.
    let asked = std::cell::Cell::new(false);
    let recording = |_: &str| {
        asked.set(true);
        false
    };
    assert_eq!(
        rebase(RebaseOutlook::Clean { rules: Vec::new() }, &recording),
        None
    );
    assert!(!asked.get());

    // Rules files the seat can write: it goes ahead.
    let clean = || RebaseOutlook::Clean {
        rules: files(&["AGENTS.md", "CLAUDE.md"]),
    };
    assert_eq!(rebase(clean(), &all), None);

    // One it cannot: refused, naming only that one and the seat whose
    // `ris up` brings the branch up.
    let only_claude = |file: &str| file == "CLAUDE.md";
    let why = rebase(clean(), &only_claude).unwrap();
    assert!(
        why.starts_with("refused: phase/P-3 changed AGENTS.md since your branch left it"),
        "{why}"
    );
    assert!(
        why.contains("the person's `ris up rook` brings your branch"),
        "{why}"
    );
    assert!(why.contains("`ris merge I-7` goes through"), "{why}");
    let why = rebase(clean(), &none).unwrap();
    assert!(why.contains("changed AGENTS.md, CLAUDE.md since"), "{why}");

    // Where git could not say, the rebase itself is the test.
    assert_eq!(rebase(RebaseOutlook::Unknown, &none), None);
}

#[test]
fn an_item_merges_as_exactly_one_commit_beyond_the_phase_branch() {
    assert_eq!(refusal(one_commit_beyond("1", "phase/P-3")), None);
    assert_eq!(
        refusal(one_commit_beyond("0", "phase/P-3")).unwrap(),
        "nothing to merge: your branch has no commit beyond phase/P-3\n  \
         next: commit the item first"
    );
    let why = refusal(one_commit_beyond("3", "phase/P-3")).unwrap();
    assert!(
        why.starts_with("your branch has 3 commits beyond phase/P-3; an item merges as one\n"),
        "{why}"
    );
    assert!(why.contains("`git reset --soft phase/P-3`"), "{why}");
}
