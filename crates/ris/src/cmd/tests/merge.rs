use ris::project::CliError;
use ris_core::event::Structure;
use ris_core::ids::{CommitHash, ItemId};
use ris_core::store::StoreError;

use super::{
    CountedFrom, RebaseOutlook, Seen, full_hash, holds_only_the_commit, merge_left_unrecorded,
    merged_since, one_commit_beyond, one_commit_from, refuse_rebase, still_at, with_next,
};
use crate::cmd::own::{self, run};
use ris_core::command::Command;
use ris_core::ids::AgentName;

fn checked(item: ItemId, commit: &str) -> Structure {
    Structure::MergeChecked {
        item,
        commit: CommitHash(commit.to_owned()),
    }
}

fn merged(item: ItemId, commit: &str) -> Structure {
    Structure::ItemMerged {
        item,
        commit: CommitHash(commit.to_owned()),
    }
}

#[test]
fn a_merge_left_unrecorded_is_of_a_commit_a_merge_of_the_item_checked_and_no_merge_names() {
    let item = ItemId(7);
    let other = ItemId(8);
    let left = |log: &[Structure]| {
        let log: Vec<&Structure> = log.iter().collect();
        merge_left_unrecorded(&log, item, "abc")
    };
    assert!(left(&[checked(item, "abc")]));

    // Nothing checked, another commit checked (the item's commit was
    // amended after), or the commit checked as another item's.
    assert!(!left(&[]));
    assert!(!left(&[checked(item, "def")]));
    assert!(!left(&[checked(other, "abc")]));
    // A commit the log records as merged, for any item, is not left;
    // a merge recorded at another commit does not change the answer.
    assert!(!left(&[checked(item, "abc"), merged(item, "abc")]));
    assert!(!left(&[checked(item, "abc"), merged(other, "abc")]));
    assert!(left(&[checked(item, "abc"), merged(other, "def")]));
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
    assert!(why.contains("run `ris done I-7` again"), "{why}");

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
    assert!(why.contains("`ris done I-7` goes through"), "{why}");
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

#[test]
fn at_width_one_an_item_is_one_commit_from_the_last_merge_or_the_phase_start() {
    let item = ItemId(2);
    let last = |count| CountedFrom::LastMerge {
        commit: "0123456789abcdef".into(),
        count,
    };
    let start = |count| CountedFrom::PhaseStart {
        main_line: "main".into(),
        count,
    };
    assert_eq!(refusal(one_commit_from(item, &last(1))), None);
    assert_eq!(refusal(one_commit_from(item, &start(1))), None);
    assert_eq!(
        refusal(one_commit_from(item, &start(2))).unwrap(),
        "refused: 2 commits since where the phase left main; I-2 merges as one commit\n  \
         next: squash them (`git reset --soft` to that commit, then commit once with the \
         trailers)"
    );
    let why = refusal(one_commit_from(item, &last(2))).unwrap();
    assert!(
        why.starts_with("refused: 2 commits since the last merge (01234567); I-2 merges"),
        "{why}"
    );
    assert_eq!(
        refusal(one_commit_from(item, &last(0))).unwrap(),
        "nothing to merge: no commit for I-2 beyond the last merge (01234567)\n  \
         next: commit the item first"
    );
}

/// A merge recorded before the phase opened is not counted from; one
/// recorded since is, though its item was added in an earlier phase and
/// carried over.
#[test]
fn the_merges_counted_from_are_those_recorded_since_the_phase_opened() {
    let p = own::project("merge-merged-since");
    let heron = || AgentName("heron".to_owned());
    let land = |n: u32, commit: &str| {
        let item = ItemId(n);
        run(
            &p,
            &Command::Claim {
                item,
                agent: heron(),
            },
        );
        let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
        run(
            &p,
            &Command::Done {
                item,
                by: heron(),
                evidence: vec![evidence],
            },
        );
        run(
            &p,
            &Command::Merge {
                item,
                commit: CommitHash(commit.to_owned()),
            },
        );
    };
    own::open(&p, "the first phase");
    own::add(&p, "merged in the first");
    own::add(&p, "carried over");
    land(1, "aaa");
    run(&p, &Command::PhaseClose);
    own::open(&p, "the second phase");
    run(
        &p,
        &Command::BringIn {
            item: ItemId(2),
            actor: ris_core::ids::Actor::Person,
        },
    );
    land(2, "bbb");
    let l = p.load().unwrap();
    let opened = l.state.open_phase().unwrap().at;
    assert_eq!(merged_since(&l.log, opened), ["bbb"]);
}

#[test]
fn a_merge_is_of_the_commit_its_checks_ran_on() {
    let item = ItemId(7);
    assert_eq!(refusal(still_at(item, "abc123", "abc123")), None);
    let moved = refusal(still_at(item, "abc123", "def456")).expect("a refusal");
    assert!(
        moved.starts_with(
            "refused: your branch moved while I-7's checks ran, from abc123 to def456"
        ),
        "{moved}"
    );
    assert!(
        moved.contains("\n  next: run `ris done I-7` again"),
        "{moved}"
    );
}

#[test]
fn every_refusal_of_a_merge_ends_with_what_to_do_next() {
    let item = ItemId(7);
    let said = |error| with_next(item, error).to_string();
    // What only says what went wrong is given the step that is left.
    assert_eq!(
        said(CliError::Other("fatal: not a git repository".into())),
        "fatal: not a git repository\n  next: deal with what is said above, and run \
         `ris done I-7` again"
    );
    // Whatever kind the error is: a failure of the store or of a file is
    // given the same step, and stays the kind of error it was.
    let left = "\n  next: deal with what is said above, and run `ris done I-7` again";
    let store = || CliError::Store(StoreError::Backend("database is locked".into()));
    assert_eq!(said(store()), format!("{}{left}", store()));
    assert!(matches!(
        with_next(item, store()).cause(),
        CliError::Store(StoreError::Backend(_))
    ));
    let file = || CliError::Io(std::io::Error::other("no such file"));
    assert_eq!(said(file()), format!("{}{left}", file()));
    // A refusal that names its next step keeps it, and gets no second:
    // one in words, one by the core, a failed check.
    let named = "refused: it conflicts\n  next: rebase, and run `ris merge I-7` again";
    assert_eq!(said(CliError::Other(named.into())), named);
    let core = || CliError::Refused(ris_core::Refusal::UnknownItem(item));
    assert_eq!(said(core()), core().to_string());
    let check = || CliError::ChecksFailed {
        item,
        stage: "merged",
        failed: Vec::new(),
        lines: Vec::new(),
    };
    assert_eq!(said(check()), check().to_string());
    // A log with an event this build does not know is handed over or
    // says itself what finishes it, and is left as it is.
    let newer = with_next(
        item,
        CliError::Store(StoreError::UnknownKind {
            seq: 9,
            kind: "a_kind_no_build_has".into(),
        }),
    );
    assert!(matches!(newer, CliError::Store(_)), "{newer}");
}

/// `--commit` given a short hash or a ref is recorded at the commit's
/// full hash, as git blame names it; a name that is no commit is
/// refused.
#[test]
fn a_commit_given_by_any_name_is_its_full_hash() {
    let p = crate::cmd::own::project("merge-full-hash");
    crate::cmd::own::git_repo(&p);
    std::fs::write(p.root.join("notes.txt"), "base line\n").unwrap();
    let full = crate::cmd::own::commit(&p, &["notes.txt"], "base");
    assert_eq!(full_hash(&p, &full[..7]).unwrap(), full);
    assert_eq!(full_hash(&p, "HEAD").unwrap(), full);
    let why = refusal(full_hash(&p, "no-such-ref").map(|_| ())).unwrap();
    assert!(why.contains("no-such-ref names no commit"), "{why}");
}

/// A merge from the main checkout given `--commit` a short hash records
/// the item merged at the commit's full hash, so that a lookup by the
/// hash git blame gives finds it.
#[test]
fn a_merge_given_a_short_hash_is_recorded_at_the_full_hash() {
    let p = own::project("merge-recorded-full");
    own::git_repo(&p);
    // No checks: what is shown is what the merge records, not a check.
    std::fs::write(p.root.join(".osiris/checks.toml"), "").unwrap();
    let p = ris::project::Project::open(&p.root).unwrap();
    own::open(&p, "a phase");
    own::add(&p, "a note");
    let item = ItemId(1);
    let heron = || AgentName("heron".to_owned());
    run(
        &p,
        &Command::Claim {
            item,
            agent: heron(),
        },
    );
    let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
    run(
        &p,
        &Command::Done {
            item,
            by: heron(),
            evidence: vec![evidence],
        },
    );
    std::fs::write(p.root.join("notes.txt"), "a line\n").unwrap();
    let full = own::commit(&p, &["notes.txt"], "a note\n\nItem: I-1\nAgent: heron");

    // Mutable by interface: `super::merge` takes the project as
    // `ris::project::Project::run` does, to append to the store.
    let mut opened = ris::project::Project::open(&p.root).unwrap();
    super::merge(&mut opened, item, Some(&full[..7]), None).expect("the merge lands");
    let recorded: Vec<String> = p
        .load()
        .unwrap()
        .log
        .iter()
        .filter_map(|e| match &e.structure {
            Structure::ItemMerged { commit, .. } => Some(commit.0.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(recorded, [full]);
}
