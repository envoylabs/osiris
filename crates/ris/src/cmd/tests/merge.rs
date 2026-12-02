use ris::project::CliError;
use ris_core::ids::ItemId;

use super::{RebaseOutlook, one_commit_beyond, refuse_rebase};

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
