use ris::config::Config;
use ris::project::CliError;

use ris::onmain::{How, OnMain};
use ris_core::ids::PhaseId;

use super::{
    BadName, bad_name_said, branch_to_merge, made_elsewhere, merged_at_made_here, merged_line,
    not_on_main, refuse_empty_denylist,
};

/// `ris phase pushed` records a closed phase's push once, at the time
/// given, with no branch; a phase not closed, one with no such id, and a
/// time with no offset are refused.
#[test]
fn a_push_is_recorded_by_hand_for_a_closed_phase_once() {
    use crate::cmd::own;
    use ris_core::command::Command;
    let refused = |result: Result<ris::render::Output, CliError>| match result {
        Err(e) => e.to_string(),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    };
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("phase-pushed");
    own::open(&p, "the work");
    let at = Some("2030-01-01T00:00:00Z");
    let why = refused(super::pushed(&mut p, PhaseId(1), at));
    assert!(why.contains("P-1 is not closed"), "{why}");
    own::run(&p, &Command::PhaseClose);
    let why = refused(super::pushed(&mut p, PhaseId(1), Some("today")));
    assert!(why.contains("is not a time"), "{why}");

    let recorded = super::pushed(&mut p, PhaseId(1), at).unwrap().json;
    assert_eq!(recorded["source"], "by_hand");
    assert_eq!(recorded["pushed_at_ms"], 1_893_456_000_000_u64);
    assert_eq!(recorded["branch"], serde_json::Value::Null);

    let why = refused(super::pushed(&mut p, PhaseId(1), at));
    assert!(why.contains("already recorded"), "{why}");
    let why = refused(super::pushed(&mut p, PhaseId(9), at));
    assert!(why.contains("no phase P-9"), "{why}");
}

/// Each refusal of `ris phase open --branch <name>` says why the
/// branch cannot take the name and what to give instead.
#[test]
fn a_name_the_branch_cannot_take_is_refused_saying_why_and_what_to_give() {
    let said = |given: &str, why| bad_name_said(given, "main", why);
    let off = said("feature/x", BadName::Off);
    assert!(off.starts_with("refused: phase branches are off"), "{off}");
    assert!(
        off.contains("next: open the phase without --branch"),
        "{off}"
    );
    assert!(
        said("x", BadName::NotGit).contains("the project is not a git repository"),
        "not git"
    );
    for name in ["two words", "ends.lock", "a..b"] {
        assert!(
            said(name, BadName::Invalid).contains(&format!("`{name}` is not a valid branch name")),
            "{name}"
        );
    }
    assert!(said("main", BadName::Main).contains("`main` is the main line"));
    let taken = said("taken", BadName::Exists);
    assert!(
        taken.contains(
            "the branch `taken` already exists, and a phase's branch is made new from main"
        ),
        "{taken}"
    );
}

/// Where the closing merge is left to the git server: the close found
/// the work, as `ris::onmain` says how, or refuses with the branch to
/// push and how to name a merge it does not recognise; and where the
/// merge is made here, a commit is not named.
#[test]
fn a_close_left_to_the_server_says_where_the_work_is_or_what_to_push() {
    let on = OnMain {
        first: "f".repeat(40),
        last: "e".repeat(40),
        how: How::Squash,
    };
    assert_eq!(
        made_elsewhere(PhaseId(1), "main", &on),
        format!(
            "closing merge: made elsewhere; P-1's work is on main squashed into {}",
            "e".repeat(12)
        )
    );

    let why = not_on_main(PhaseId(1), "feature/kept", "main");
    assert!(
        why.starts_with(
            "refused: feature/kept's work is not on main in this repository, so P-1 stays open"
        ),
        "{why}"
    );
    assert!(
        why.contains(
            "next: push feature/kept, have it merged into main on the server, pull main, \
             then `ris phase close` again"
        ),
        "{why}"
    );
    assert!(
        why.contains("`ris phase close --merged-at <commit>`"),
        "{why}"
    );

    let why = merged_at_made_here("phase/P-1", "main");
    assert!(
        why.contains("this project's closing merge is made here (merge_on_close = true)"),
        "{why}"
    );
    assert!(
        why.contains("next: `ris phase close` merges phase/P-1 into main"),
        "{why}"
    );
}

/// The first phase is refused while the denylist is empty, as the
/// template leaves it, and opens once it is filled or said to be empty
/// on purpose.
#[test]
fn a_phase_is_not_opened_while_the_denylist_is_empty() {
    let parsed = |text: &str| Config::parse(text).expect("the configuration parses");
    match refuse_empty_denylist(&parsed(Config::TEMPLATE)) {
        Err(CliError::Config(why)) => assert!(
            why.starts_with("the denylist in .osiris/config.toml is empty")
                && why.contains("or set confirm_empty_denylist = true"),
            "{why}"
        ),
        other => panic!("expected the empty denylist to be refused, got {other:?}"),
    }
    let filled = Config::TEMPLATE.replace("denylist = []", "denylist = [\"example client\"]");
    assert!(refuse_empty_denylist(&parsed(&filled)).is_ok());
    let confirmed = Config::TEMPLATE.replace(
        "denylist = []",
        "denylist = []\nconfirm_empty_denylist = true",
    );
    assert!(refuse_empty_denylist(&parsed(&confirmed)).is_ok());
}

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
