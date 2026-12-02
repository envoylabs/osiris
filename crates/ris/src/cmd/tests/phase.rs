use ris::project::CliError;

use super::{branch_to_merge, merged_line};

#[test]
fn the_closing_merge_merges_the_phase_s_branch_or_what_the_main_checkout_is_on() {
    let merge =
        |here: &str, made: bool| branch_to_merge("main", here, "phase/P-3".to_owned(), made);

    // The harness made the phase's branch: that is merged, wherever the
    // main checkout is, on the main line or on some other branch.
    assert_eq!(merge("main", true).unwrap().as_deref(), Some("phase/P-3"));
    assert_eq!(merge("side", true).unwrap().as_deref(), Some("phase/P-3"));

    // No branch of the phase's own: whatever the main checkout is on
    // stands in for it, and on the main line there is nothing to merge.
    assert_eq!(merge("work", false).unwrap().as_deref(), Some("work"));
    assert_eq!(merge("main", false).unwrap(), None);

    // A branch named as the main line is, is the main line: nothing to
    // merge, whether or not the harness made it.
    assert_eq!(
        branch_to_merge("main", "side", "main".to_owned(), true).unwrap(),
        None
    );

    // A detached main checkout has no branch to merge into, with a
    // phase branch or without.
    for made in [true, false] {
        match merge("HEAD", made) {
            Err(CliError::Other(why)) => {
                assert_eq!(why, "the main worktree is detached; check out main there")
            }
            other => panic!("expected a detached checkout to be refused, got {other:?}"),
        }
    }
}

#[test]
fn the_closing_merge_says_where_it_landed_what_it_deleted_and_what_it_rendered() {
    assert_eq!(
        merged_line("phase/P-3", "main", "abc123", false, &[]),
        "closing merge: phase/P-3 into main at abc123; the main worktree is now on main"
    );
    assert_eq!(
        merged_line("phase/P-3", "main", "abc123", true, &[]),
        "closing merge: phase/P-3 into main at abc123; the main worktree is now on main; \
         phase/P-3 deleted"
    );
    let rendered = [("AGENTS.md".to_owned(), "docs/project.md".to_owned())];
    assert_eq!(
        merged_line("phase/P-3", "main", "abc123", true, &rendered),
        "closing merge: phase/P-3 into main at abc123; the main worktree is now on main; \
         phase/P-3 deleted\n\
         closing merge: rendered AGENTS.md from the rules and docs/project.md, which the \
         phase changed; the merge carries it"
    );
}
