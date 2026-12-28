use ris::config::Config;
use ris::project::{CliError, Project};
use ris_core::command::Command;
use ris_core::ids::{Actor, CheckId, ItemId, PhaseId};

use ris::onmain::{How, OnMain};

use super::{
    BadName, DOCS_GOAL, bad_name_said, branch_to_merge, made_elsewhere, merged_at_made_here,
    merged_line, not_on_main, open, refuse_empty_denylist,
};
use crate::cmd::own::{self, add, run};

/// What `command`, run on `p`, is refused with; it writes nothing to the
/// log.
fn refused(
    p: &Project,
    command: impl FnOnce(&Project) -> Result<ris::render::Output, CliError>,
) -> String {
    let before = p.load().unwrap().log.len();
    let why = match command(p) {
        Err(e) => e.to_string(),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    };
    assert_eq!(p.load().unwrap().log.len(), before, "nothing is recorded");
    why
}

/// `ris phase pushed` records a closed phase's push once, at the time
/// given, with no branch; a phase not closed, one with no such id, and a
/// time with no offset are refused.
#[test]
fn a_push_is_recorded_by_hand_for_a_closed_phase_once() {
    let p = own::project("phase-pushed");
    own::open(&p, "the work");
    let at = Some("2030-01-01T00:00:00Z");
    let why = refused(&p, |p| super::pushed(p, PhaseId(1), at));
    assert!(why.contains("P-1 is not closed"), "{why}");
    own::run(&p, &Command::PhaseClose);
    let why = refused(&p, |p| super::pushed(p, PhaseId(1), Some("today")));
    assert!(why.contains("is not a time"), "{why}");

    let recorded = super::pushed(&p, PhaseId(1), at).unwrap().json;
    assert_eq!(recorded["source"], "by_hand");
    assert_eq!(recorded["pushed_at_ms"], 1_893_456_000_000_u64);
    assert_eq!(recorded["branch"], serde_json::Value::Null);

    let why = refused(&p, |p| super::pushed(p, PhaseId(1), at));
    assert!(why.contains("already recorded"), "{why}");
    let why = refused(&p, |p| super::pushed(p, PhaseId(9), at));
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
/// push and how to give a merge it does not recognise; and where the
/// merge is made here, a commit is not given.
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

/// A project of the test's own with the denylist filled, two declared
/// checks, and `setting`, a line of the configuration. Not a git
/// repository, so a phase opens with no branch.
fn project_with(name: &str, setting: &str) -> Project {
    let made = own::project(name);
    std::fs::write(
        made.root.join(".osiris/config.toml"),
        format!("denylist = [\"example client\"]\n{setting}\n"),
    )
    .unwrap();
    own::with_build_and_test(&made)
}

/// With `docs_item` on, a phase opens with an item to bring the docs up
/// to date, held to every declared check, and says so; the phase may not
/// close while that item is unmerged, and may once it is superseded.
#[test]
fn a_phase_opens_with_its_docs_item_and_closes_only_with_it_settled() {
    let p = project_with("phase-docs-on", "docs_item = true");
    let out = open(&p, &Actor::Person, "with docs", false, None).unwrap();
    assert!(
        out.text
            .contains("\n  I-1 brings the docs up to date; close waits for it"),
        "{}",
        out.text
    );
    assert_eq!(out.json["docs_item"], "I-1");
    let l = p.load().unwrap();
    let docs = &l.state.items[&ItemId(1)];
    assert_eq!(l.text(docs.at, "goal"), DOCS_GOAL);
    assert_eq!(docs.added_by, Some(Actor::Person), "added by who opened");
    assert!(DOCS_GOAL.starts_with("Docs describe the system as built"));
    assert_eq!(
        docs.checks,
        [CheckId("build".to_owned()), CheckId("test".to_owned())],
        "every declared check"
    );

    let why = refused(&p, close_unreviewed);
    assert!(
        why.contains("refused: I-1 (the docs) is not merged"),
        "{why}"
    );

    // Superseded counts as settled: the person chose another item.
    add(&p, "docs, rewritten");
    run(
        &p,
        &Command::Supersede {
            item: ItemId(1),
            by: ItemId(2),
            actor: Actor::Person,
        },
    );
    close_unreviewed(&p).unwrap();
}

/// `ris phase close --unreviewed --skip-reviews`.
fn close_unreviewed(p: &Project) -> Result<ris::render::Output, CliError> {
    super::close(
        p,
        true,
        &ris::reviews::skipped(true, [false; 3]),
        true,
        None,
        ris::style::Styling::PLAIN,
    )
}

/// A close is refused while the phase's reviews are not recorded and no
/// flag goes without them, and where it gives a merge made elsewhere in
/// a project whose closing merge is made here.
#[test]
fn a_close_is_refused_without_its_reviews_or_naming_a_merge_made_elsewhere() {
    let p = own::project("phase-close-refused");
    own::open(&p, "the work");
    let plain = ris::style::Styling::PLAIN;
    let why = refused(&p, |p| super::close(p, true, &[], true, None, plain));
    assert!(why.contains("refused: P-1 has had no "), "{why}");

    let all = ris::reviews::skipped(true, [false; 3]);
    let why = refused(&p, |p| {
        super::close(p, true, &all, true, Some("abc123"), plain)
    });
    assert!(
        why.contains("refused: --merged-at refers to a merge made elsewhere"),
        "{why}"
    );
    close_unreviewed(&p).unwrap();
}

/// A name for the phase's branch is refused where phase branches are
/// off, and the phase is not opened.
#[test]
fn a_phase_is_not_opened_on_a_named_branch_where_phase_branches_are_off() {
    let p = project_with("phase-branches-off", "phase_branches = false");
    let why = refused(&p, |p| {
        open(p, &Actor::Person, "the work", false, Some("feature/x"))
    });
    assert!(why.contains("refused: phase branches are off"), "{why}");
}

/// With `docs_item` off, a phase opens with no docs item, says nothing
/// of one, and nothing about the docs holds its close.
#[test]
fn a_phase_opens_with_no_docs_item_where_it_is_turned_off() {
    let p = project_with("phase-docs-off", "docs_item = false");
    let out = open(&p, &Actor::Person, "without docs", false, None).unwrap();
    assert!(!out.text.contains("docs up to date"), "{}", out.text);
    assert!(out.json["docs_item"].is_null(), "{}", out.json);
    let l = p.load().unwrap();
    assert!(l.state.items.is_empty());
    close_unreviewed(&p).unwrap();
}

/// A phase opens with the items tagged for it and says so, or, opened
/// with `--move-on`, moves their tags on to the next phase and says so;
/// its close takes the tag off each item it leaves unmerged, started or
/// not, and says how many, and leaves an item tagged for a later phase
/// as it is.
#[test]
fn a_phase_opens_with_its_tagged_items_or_moves_them_on_and_its_close_untags_the_rest() {
    use ris_core::command::Tag;
    use ris_core::ids::AgentName;
    let p = project_with("phase-tagged", "docs_item = false");
    own::add_for(&p, "one", Tag::Phase(PhaseId(1)));
    own::add_for(&p, "two", Tag::Phase(PhaseId(1)));
    own::add_for(&p, "later", Tag::Phase(PhaseId(2)));
    let out = open(&p, &Actor::Person, "first", false, None).unwrap();
    assert!(
        out.text.contains("\n  2 item(s) tagged for it are in it:"),
        "{}",
        out.text
    );
    assert_eq!(out.json["brought_in"], serde_json::json!(["I-1", "I-2"]));
    assert_eq!(out.json["moved_on"], serde_json::json!([]));
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".to_owned()),
        },
    );
    let out = close_unreviewed(&p).unwrap();
    // The close's data carries the phase's tally, as `ris report` gives
    // it: I-3, added with no phase open, is carried over too
    // (`render::report::tally`).
    let tally = &out.json["phase"]["tally"];
    assert_eq!(
        [
            &tally["opened_with"],
            &tally["merged"],
            &tally["carried_over"]
        ],
        [2, 0, 3],
        "{}",
        out.json
    );
    assert!(
        out.text
            .contains("\n2 item(s) not merged have no phase now"),
        "{}",
        out.text
    );
    let phase = |l: &ris::project::Loaded, item: u32| l.state.items[&ItemId(item)].phase;
    let l = p.load().unwrap();
    assert_eq!(
        [phase(&l, 1), phase(&l, 2), phase(&l, 3)],
        [None, None, Some(PhaseId(2))]
    );

    let out = open(&p, &Actor::Person, "second", true, None).unwrap();
    assert!(
        out.text
            .contains("\n  1 item(s) tagged for it moved on to P-3:"),
        "{}",
        out.text
    );
    assert_eq!(out.json["brought_in"], serde_json::json!([]));
    assert_eq!(out.json["moved_on"], serde_json::json!(["I-3"]));
    assert_eq!(
        p.load().unwrap().state.items[&ItemId(3)].phase,
        Some(PhaseId(3))
    );
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// The first phase is refused while the denylist is empty, as the
/// template leaves it, and opens once it is filled or said to be empty
/// on purpose.
#[test]
fn a_phase_is_not_opened_while_the_denylist_is_empty() {
    let p = own::project("phase-denylist-empty");
    let why = refused(&p, |p| open(p, &Actor::Person, "the work", false, None));
    assert!(
        why.contains("the denylist in .osiris/config.toml is empty")
            && why.contains("or set confirm_empty_denylist = true"),
        "{why}"
    );
    let parsed = |text: &str| Config::parse(text).expect("the configuration parses");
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

/// `ris phase open` writes the opening and then the docs item, `ris
/// phase review` records the review and then reads the log, and `ris
/// phase close` records what it goes without and then the close: what
/// follows the first write is done by a process that has appended.
/// Where a newer ris writes in between, each stops citing its first
/// write, and is not handed over to be run from its start.
#[test]
fn an_open_a_review_and_a_close_carry_what_they_appended() {
    use ris_core::primitives::ReviewKind;

    let p = project_with("phase-open-appended", "docs_item = true");
    own::newer_writes_after(&p, "phase_opened");
    own::stopped_having_appended(
        open(&p, &Actor::Person, "with docs", false, None),
        &["phase_opened"],
    );

    let p = own::project("phase-review-appended");
    own::open(&p, "the work");
    own::newer_writes_after(&p, "phase_reviewed");
    let reviewed = super::review(&p, &Actor::Person, true, ris::style::Styling::PLAIN);
    own::stopped_having_appended(reviewed, &["phase_reviewed"]);

    // Each of the three reviews is recorded, so the close goes without
    // the spot check alone. Its first write is the kinds the
    // configuration asks of the phase, in one event.
    let p = own::project("phase-close-appended");
    own::open(&p, "the work");
    for kind in ReviewKind::ALL {
        run(
            &p,
            &Command::RecordReview {
                by: ris_core::ids::AgentName("wren".to_owned()),
                kind,
                tip: None,
                raised: Vec::new(),
            },
        );
    }
    own::newer_writes_after(&p, "reviews_asked");
    let closed = super::close(&p, true, &[], true, None, ris::style::Styling::PLAIN);
    own::stopped_having_appended(closed, &["reviews_asked"]);
}

/// The closing checks run as the person, outside any sandbox, so they
/// build with the cargo home no seat may write, as the checks after
/// merges do: `CARGO_HOME` is that home, marked as made by ris, and a
/// home there without the mark, with what a seat could have planted in
/// it, is removed and made again before they run.
#[test]
fn the_closing_checks_build_with_the_cargo_home_no_seat_may_write() {
    // The check passes only where CARGO_HOME is the home in the main
    // checkout it runs in, holds ris's mark, and holds no planted file.
    let p = own::with_file(
        &own::project("phase-close-cargo-home"),
        "checks.toml",
        "[checks.home]\n\
         command = 'test \"$(cd \"$CARGO_HOME\" && pwd -P)\" = \"$(cd .osiris/after-merge-cargo && pwd -P)\" \
         && test -e \"$CARGO_HOME/.ris-made-fresh\" && test ! -e \"$CARGO_HOME/registry/src/planted\"'\n",
    );
    let home = ris::status::after_merge_cargo_home(&p.root);
    let planted = home.join("registry/src/planted");
    std::fs::create_dir_all(planted.parent().unwrap()).unwrap();
    std::fs::write(&planted, "x\n").unwrap();
    assert_eq!(super::failing_checks(&p).unwrap(), Vec::<String>::new());
    assert!(!planted.exists(), "the unmarked home was kept");
}
