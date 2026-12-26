//! Checkpoints: which items one is due for, what `make` commits from a
//! worktree of the test's own and what it leaves alone, and what the
//! log says stands.

use std::path::{Path, PathBuf};

use ris_core::command::{Checkpointed, Command, Tag};
use ris_core::ids::{Actor, CommitHash, ItemId};
use ris_core::primitives::MergeReason;
use ris_core::text::Policy;

use super::{
    NotMade, Took, branch, due, fresh_dir, in_worktree, make, message, refused, refused_for,
    remove, said, standing, standing_for, start_index, take_in, to_take, unmerged,
};
use crate::git::{branch_exists, branch_tip, git, head, unfinished_rebase};
use crate::runner::RunEnd;
use crate::schema;
use crate::written;

/// A run's end on its tool's usage limit, the tool having said no time.
fn limit() -> RunEnd {
    RunEnd::UsageLimit {
        resets: None,
        resets_at: None,
    }
}

/// The record of a checkpoint of I-<item> made at `commit` of `seat`'s
/// work, as whoever starts the seats records it.
fn made(item: u32, seat: &str, commit: &str, left_unmerged: bool) -> Command {
    made_keeping(item, seat, commit, left_unmerged, None)
}

/// The record of a checkpoint as [`made`] gives it, which keeps the
/// checkpoint `keeps`, made before it, as its second parent.
fn made_keeping(
    item: u32,
    seat: &str,
    commit: &str,
    left_unmerged: bool,
    keeps: Option<&str>,
) -> Command {
    Command::Checkpoint {
        item: ItemId(item),
        seat: written::seat(seat),
        actor: Actor::Person,
        outcome: Checkpointed::Made {
            commit: CommitHash(commit.to_owned()),
            left_unmerged,
            keeps: keeps.map(|k| CommitHash(k.to_owned())),
        },
    }
}

/// The record that no checkpoint of I-<item> was made of `seat`'s work,
/// and `why`.
fn not_made(item: u32, seat: &str, why: &str) -> Command {
    Command::Checkpoint {
        item: ItemId(item),
        seat: written::seat(seat),
        actor: Actor::Person,
        outcome: Checkpointed::Refused {
            why: written::text(why),
        },
    }
}

/// An open phase with I-1, which rook has claimed.
fn claimed() -> [Command; 3] {
    [
        written::open("limits"),
        written::add("the runner", Tag::Open),
        written::claim(1, "rook"),
    ]
}

/// I-1 handed over by rook at a commit, as `ris done` records it.
fn handed_over() -> Command {
    Command::HandOver {
        item: ItemId(1),
        by: written::seat("rook"),
        commit: CommitHash("abc".to_owned()),
    }
}

/// The merge of I-1 refused for a conflict, as its merge records it.
fn merge_refused() -> Command {
    Command::MergeRefused {
        item: ItemId(1),
        reason: MergeReason::Conflict,
    }
}

/// A checkpoint is due for an item its seat has claimed when the run
/// ended on a usage limit, and for nothing else: not for another end,
/// not for a seat that holds nothing, and not for an item its seat has
/// finished and handed over, whose commit stands.
#[test]
fn a_checkpoint_is_due_for_what_a_seat_has_claimed_when_its_limit_ends_the_run() {
    let l = written::loaded(claimed());
    let rook = written::seat("rook");
    assert_eq!(due(&limit(), &l, &rook), [ItemId(1)]);
    for end in [RunEnd::Finished, RunEnd::Error, RunEnd::NoResult] {
        assert_eq!(due(&end, &l, &rook), [], "{end:?}");
    }
    assert_eq!(due(&limit(), &l, &written::seat("kite")), []);
    let finished = written::after(l, [handed_over(), written::done(1, "rook")]);
    assert_eq!(due(&limit(), &finished, &rook), []);
}

/// A checkpoint is due for an item its seat finished whose merge was
/// refused: the seat was rebasing or putting it right when the limit
/// ended its run, and that work is only in its worktree. None is due
/// once the seat has handed the item over again, nor for any other end
/// of the run, nor to another seat.
#[test]
fn a_checkpoint_is_due_for_a_finished_item_whose_merge_was_refused() {
    let rook = written::seat("rook");
    let refused = written::after(
        written::loaded(claimed()),
        [handed_over(), written::done(1, "rook"), merge_refused()],
    );
    assert_eq!(due(&limit(), &refused, &rook), [ItemId(1)]);
    for end in [RunEnd::Finished, RunEnd::Error, RunEnd::NoResult] {
        assert_eq!(due(&end, &refused, &rook), [], "{end:?}");
    }
    assert_eq!(due(&limit(), &refused, &written::seat("kite")), []);
    let again = written::after(refused, [handed_over()]);
    assert_eq!(due(&limit(), &again, &rook), []);
}

/// The latest checkpoint made of an item stands, an attempt that made
/// none leaves it standing and is said with its reason until one is
/// made after it, and nothing stands once the item has merged.
#[test]
fn the_latest_checkpoint_stands_until_the_item_merges() {
    let (item, rook) = (ItemId(1), written::seat("rook"));
    let kept = |commit: &str, left_unmerged: bool| schema::Checkpoint {
        item,
        branch: "checkpoint/I-1".to_owned(),
        seat: rook.clone(),
        commit: CommitHash(commit.to_owned()),
        left_unmerged,
        keeps: None,
    };
    let none = written::loaded(claimed());
    assert_eq!(standing(&none, item), None);
    assert_eq!(refused(&none, item), None);

    let once = written::after(none, [made(1, "rook", "aaa", false)]);
    assert_eq!(standing(&once, item), Some(kept("aaa", false)));

    let twice = written::after(once, [made(1, "rook", "bbb", true)]);
    assert_eq!(standing(&twice, item), Some(kept("bbb", true)));
    assert_eq!(refused(&twice, item), None);

    let why = "git could not make its commit";
    let failed = written::after(twice, [not_made(1, "rook", why)]);
    assert_eq!(standing(&failed, item), Some(kept("bbb", true)));
    assert_eq!(refused(&failed, item), Some(why.to_owned()));
    assert_eq!(standing_for(&failed, &rook), [kept("bbb", true)]);
    assert_eq!(
        refused_for(&failed, &rook),
        [schema::CheckpointRefused {
            item,
            why: why.to_owned()
        }]
    );
    assert_eq!(standing_for(&failed, &written::seat("kite")), []);

    let again = written::after(failed, [made(1, "rook", "ccc", false)]);
    assert_eq!(standing(&again, item), Some(kept("ccc", false)));
    assert_eq!(refused(&again, item), None);

    let merged = written::after(again, [written::done(1, "rook"), written::merge(1)]);
    assert_eq!(standing(&merged, item), None);
    assert_eq!(refused(&merged, item), None);
    assert_eq!(standing_for(&merged, &rook), []);
}

/// Nothing stands for an item retired or superseded, as for one merged:
/// no checkpoint, no refusal and no passing-on, since no seat will take
/// its work up.
#[test]
fn nothing_stands_for_a_retired_or_a_superseded_item() {
    let (item, rook) = (ItemId(1), written::seat("rook"));
    let why = "git could not make its commit";
    let passed_on = Command::PassOn {
        item,
        seat: rook.clone(),
        actor: Actor::Person,
        resets_at: None,
        files: None,
        words: None,
    };
    // Passed on from rook, then claimed by rook again, so that the
    // retirement and the release below are rook's to make.
    let kept = || {
        written::after(
            written::loaded(claimed()),
            [
                written::add("its replacement", Tag::Open),
                made(1, "rook", "aaa", false),
                not_made(1, "rook", why),
                passed_on.clone(),
                written::claim(1, "rook"),
            ],
        )
    };
    assert!(standing(&kept(), item).is_some());
    assert_eq!(refused(&kept(), item), Some(why.to_owned()));
    assert!(crate::pass_on::standing(&kept(), item).is_some());

    let retired = written::after(
        kept(),
        [written::done(1, "rook"), written::retire(1, "not needed")],
    );
    let released = Command::Release {
        item,
        by: written::agent("rook"),
    };
    let superseded = written::after(kept(), [released, written::supersede(1, 2)]);
    for (settled, l) in [("retired", retired), ("superseded", superseded)] {
        assert_eq!(standing(&l, item), None, "{settled}");
        assert_eq!(refused(&l, item), None, "{settled}");
        assert_eq!(standing_for(&l, &rook), [], "{settled}");
        assert_eq!(crate::pass_on::standing(&l, item), None, "{settled}");
    }
}

/// The brief of an item and `ris show` name its checkpoint's branch and
/// the seat whose work it holds, in the text and as data.
#[test]
fn the_brief_and_show_name_the_branch_and_the_seat_it_came_from() {
    let l = written::after(
        written::loaded(claimed()),
        [made(1, "rook", "0123456789abcdef", false)],
    );
    let line = "\n  checkpoint: branch checkpoint/I-1 (0123456789ab) holds the work rook left \
                unfinished when its run ended on a usage limit: what it had committed, and the \
                changed and new files of its worktree\n";
    let (text, data) = crate::render::brief::brief(
        &l,
        ItemId(1),
        &written::agent("rook"),
        "builder",
        &crate::render::brief::Rules {
            path: None,
            content: "",
        },
    );
    assert!(format!("{text}\n").contains(line), "{text}");
    assert_eq!(data.checkpoint, standing(&l, ItemId(1)));

    let shown = crate::render::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(format!("{}\n", shown.text).contains(line), "{}", shown.text);
    assert_eq!(shown.json["checkpoint"]["branch"], "checkpoint/I-1");
    assert_eq!(shown.json["checkpoint"]["seat"], "rook");

    // With none, neither says anything of one.
    let none = written::loaded(claimed());
    let shown = crate::render::show(&none, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(!shown.text.contains("checkpoint"), "{}", shown.text);
    assert!(shown.json.get("checkpoint").is_none(), "{}", shown.json);
}

/// A checkpoint that keeps the one made before it stands with that
/// commit, and the brief and `ris show` say so after what it holds: that
/// it is the second parent, and that the checkpoint holds its work only
/// where its seat had taken it in. One that keeps none says nothing of
/// it, in the text or as data.
#[test]
fn a_checkpoint_that_keeps_an_earlier_one_says_which() {
    let l = written::after(
        written::loaded(claimed()),
        [
            made(1, "rook", "aaaaaaaaaaaaaaaa", false),
            made_keeping(
                1,
                "wren",
                "0123456789abcdef",
                false,
                Some("fedcba9876543210"),
            ),
        ],
    );
    let stands = standing(&l, ItemId(1)).expect("the later one stands");
    assert_eq!(
        stands.keeps,
        Some(CommitHash("fedcba9876543210".to_owned()))
    );
    assert_eq!(
        said(&stands),
        "branch checkpoint/I-1 (0123456789ab) holds the work wren left unfinished when its run \
         ended on a usage limit: what it had committed, and the changed and new files of its \
         worktree; it keeps the checkpoint made before it, fedcba987654, as its second parent, \
         and holds that one's work only where wren had taken it in"
    );
    let shown = crate::render::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(
        shown
            .text
            .contains(&format!("  checkpoint: {}\n", said(&stands))),
        "{}",
        shown.text
    );
    assert_eq!(shown.json["checkpoint"]["keeps"], "fedcba9876543210");

    let alone = written::after(
        written::loaded(claimed()),
        [made(1, "rook", "0123456789abcdef", false)],
    );
    let stands = standing(&alone, ItemId(1)).expect("it stands");
    assert_eq!(stands.keeps, None);
    assert!(!said(&stands).contains("keeps"), "{}", said(&stands));
    let shown = crate::render::show(&alone, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(
        shown.json["checkpoint"].get("keeps").is_none(),
        "{}",
        shown.json
    );
}

/// A checkpoint that left an unfinished rebase where it was says what
/// it holds and what it left.
#[test]
fn a_checkpoint_that_left_unmerged_paths_says_what_it_holds() {
    let c = schema::Checkpoint {
        item: ItemId(7),
        branch: branch(ItemId(7)),
        seat: written::seat("rook"),
        commit: CommitHash("0123456789abcdef".to_owned()),
        left_unmerged: true,
        keeps: None,
    };
    assert_eq!(
        said(&c),
        "branch checkpoint/I-7 (0123456789ab) holds what rook's branch held when its run ended \
         on a usage limit; its worktree had an unfinished rebase or unmerged paths, which are \
         left there and are not in it"
    );
    let message = message(ItemId(7), "rook", true, None);
    assert!(
        message.contains("they are left there and are not in this commit"),
        "{message}"
    );
}

/// Why no checkpoint was made says the first line of what git said, and
/// the reason alone takes nothing from git.
#[test]
fn why_none_was_made_gives_the_first_line_of_what_git_said() {
    let not = NotMade::Git("fatal: unable to write\nhint: more".to_owned());
    assert_eq!(not.plain(), "git could not make its commit");
    assert_eq!(
        not.why(),
        "git could not make its commit: fatal: unable to write"
    );
}

/// Git in `dir`, failing the test with what git said.
fn ok(dir: &Path, args: &[&str]) -> String {
    git(dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
}

/// A repository of the test's own on `main`, which the machine's git
/// configuration does not reach, whose commits are by the tests' fixed
/// identity and unsigned: `make` commits with the identity git has in
/// the worktree, so the repository names it.
fn repository(name: &str) -> PathBuf {
    let dir = crate::scratch::dir(&format!("checkpoint-{name}"));
    crate::git_apart::repository(|args| git(&dir, args));
    for (key, value) in [
        ("user.name", crate::git_identity::NAME),
        ("user.email", crate::git_identity::EMAIL),
        ("commit.gpgsign", "false"),
    ] {
        ok(&dir, &["config", key, value]);
    }
    dir
}

/// Write `text` to `file` in `dir`.
fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).expect("the file is written");
}

/// Commit every change in `dir` with `message`: the commit's hash.
fn commit_all(dir: &Path, message: &str) -> String {
    ok(dir, &["add", "--all"]);
    ok(dir, &["commit", "-q", "-m", message]);
    ok(dir, &["rev-parse", "HEAD"])
}

/// A checkpoint's commit holds the changed and the new files of the
/// worktree and none that git ignores, follows the worktree's head, and
/// names no item as a merge reads one. The worktree, its index and its
/// branch are as they were. A later one takes its place, and the branch
/// goes when it is removed.
#[test]
fn a_checkpoint_holds_the_changed_and_the_new_files_and_leaves_the_worktree_as_it_was() {
    let dir = repository("whole");
    let item = ItemId(1);
    write(&dir, ".gitignore", "ignored.txt\n");
    write(&dir, "a.txt", "one\n");
    let base = commit_all(&dir, "base");
    // A change staged, a later one not, a new file and an ignored one.
    write(&dir, "a.txt", "two\n");
    ok(&dir, &["add", "a.txt"]);
    write(&dir, "a.txt", "three\n");
    write(&dir, "new.txt", "new\n");
    write(&dir, "ignored.txt", "kept out\n");
    let status = ok(&dir, &["status", "--porcelain"]);
    let staged = ok(&dir, &["diff", "--cached"]);

    let made = make(&dir, item, "rook", None, &Policy::default()).expect("a checkpoint is made");
    assert!(!made.left_unmerged);
    let tip = branch_tip(&dir, &branch(item)).expect("the item's branch is there");
    assert_eq!(tip, made.commit);
    let held = |file: &str| git(&dir, &["show", &format!("{tip}:{file}")]);
    assert_eq!(held("a.txt"), Ok("three".to_owned()));
    assert_eq!(held("new.txt"), Ok("new".to_owned()));
    assert!(held("ignored.txt").is_err());
    assert_eq!(ok(&dir, &["rev-parse", &format!("{tip}^")]), base);

    let said = crate::checks::commit_message(&dir, &tip).expect("the commit has a message");
    assert_eq!(said.trim(), message(item, "rook", false, None));
    assert_eq!(crate::checks::named_item(&said), None);

    assert_eq!(ok(&dir, &["status", "--porcelain"]), status);
    assert_eq!(ok(&dir, &["diff", "--cached"]), staged);
    assert_eq!(head(&dir), Ok(base.clone()));
    assert_eq!(crate::git::current_branch(&dir), Ok("main".to_owned()));

    // A later checkpoint replaces it, and follows the head as the first
    // did, not the first, which it keeps as its second parent.
    write(&dir, "a.txt", "four\n");
    let later = make(&dir, item, "rook", None, &Policy::default()).expect("a second is made");
    assert_ne!(later.commit, made.commit);
    assert_eq!(branch_tip(&dir, &branch(item)), Ok(later.commit.clone()));
    assert_eq!(
        ok(&dir, &["show", &format!("{}:a.txt", later.commit)]),
        "four"
    );
    assert_eq!(
        ok(&dir, &["rev-parse", &format!("{}^", later.commit)]),
        base
    );
    assert_eq!(
        ok(&dir, &["rev-parse", &format!("{}^2", later.commit)]),
        made.commit
    );

    remove(&dir, item);
    assert!(!branch_exists(&dir, &branch(item)));
    // With no branch there, removing it again does nothing.
    remove(&dir, item);
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// Set the modified time of the file at `path` to `at`.
fn modified_at(path: &Path, at: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(at))
        .unwrap_or_else(|e| panic!("the modified time of {} is set: {e}", path.display()));
}

/// A checkpoint holds an edit that keeps the file's size and its
/// modified time, where the worktree's index was written in that same
/// second. git reads such a file only while the index's own modified
/// time is not later than the entry's (seen with git 2.50.1, where the
/// test fails when the copy is not given the time; not checked against
/// git's documentation); the checkpoint's copy of the index keeps that
/// time, made however long after. The test sets every time git compares itself:
/// the file's and the index's to one second well in the past, and
/// ctime out of the comparison (`core.trustctime`), since no test can
/// set a file's ctime.
#[test]
fn a_checkpoint_holds_an_edit_made_in_the_second_its_index_was_written() {
    let dir = repository("racy");
    ok(&dir, &["config", "core.trustctime", "false"]);
    let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    write(&dir, "a.txt", "one\n");
    modified_at(&dir.join("a.txt"), then);
    commit_all(&dir, "base");
    write(&dir, "a.txt", "two\n");
    modified_at(&dir.join("a.txt"), then);
    let index = PathBuf::from(ok(
        &dir,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    ));
    modified_at(&index, then);

    let made =
        make(&dir, ItemId(1), "rook", None, &Policy::default()).expect("a checkpoint is made");
    assert_eq!(
        ok(&dir, &["show", &format!("{}:a.txt", made.commit)]),
        "two"
    );
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// A checkpoint writes nothing in the worktree's git directory, which
/// its seat may write. A symbolic link left there at the name the
/// temporary index once had, to a file outside the repository, is as it
/// was after the checkpoint, and so is the file; the checkpoint is made
/// all the same and holds the worktree's files.
#[test]
fn a_checkpoint_writes_through_no_link_left_in_the_git_directory() {
    let dir = repository("link");
    let outside = crate::scratch::dir("checkpoint-link-outside");
    let target = outside.join("target.txt");
    write(&outside, "target.txt", "the person's own\n");
    write(&dir, "a.txt", "one\n");
    commit_all(&dir, "base");
    write(&dir, "a.txt", "two\n");
    let link = PathBuf::from(ok(
        &dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "ris-checkpoint-index",
        ],
    ));
    std::os::unix::fs::symlink(&target, &link).expect("the link is made");

    let made =
        make(&dir, ItemId(1), "rook", None, &Policy::default()).expect("a checkpoint is made");
    assert_eq!(
        std::fs::read_to_string(&target).expect("the file is read"),
        "the person's own\n"
    );
    assert_eq!(
        std::fs::read_link(&link).expect("the link is there"),
        target
    );
    assert_eq!(
        ok(&dir, &["show", &format!("{}:a.txt", made.commit)]),
        "two"
    );
    for made_here in [dir, outside] {
        std::fs::remove_dir_all(&made_here).expect("the test's directory is removed");
    }
}

/// The index a checkpoint starts from is a copy of the worktree's own,
/// made new. With a link standing where it is to be made, it is refused
/// and the link's file is as it was. With a link standing where the
/// worktree's own is, or nothing there, none is made and that is no
/// error: git then starts from an empty index.
#[test]
fn the_index_a_checkpoint_starts_from_is_read_and_written_through_no_link() {
    let dir = crate::scratch::dir("checkpoint-start-index");
    write(&dir, "own", "an index\n");
    write(&dir, "other", "another file\n");
    let at = |name: &str| dir.join(name);

    assert!(start_index(&at("own"), &at("copy")).is_ok());
    assert_eq!(
        std::fs::read_to_string(at("copy")).expect("the copy is read"),
        "an index\n"
    );

    std::os::unix::fs::symlink(at("other"), at("link")).expect("the link is made");
    let refused = start_index(&at("own"), &at("link")).expect_err("a link is not written through");
    assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        std::fs::read_to_string(at("other")).expect("the file is read"),
        "another file\n"
    );

    assert!(start_index(&at("link"), &at("from-a-link")).is_ok());
    assert!(start_index(&at("absent"), &at("from-nothing")).is_ok());
    assert!(!at("from-a-link").exists());
    assert!(!at("from-nothing").exists());
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// A directory made for a checkpoint's index is empty, its user's alone,
/// and not the one made before it.
#[test]
fn a_directory_made_for_a_checkpoints_index_is_new_each_time_and_its_users_alone() {
    use std::os::unix::fs::PermissionsExt;
    let (first, second) = (
        fresh_dir().expect("one is made"),
        fresh_dir().expect("another is made"),
    );
    assert_ne!(first, second);
    for dir in [first, second] {
        let mode = std::fs::metadata(&dir)
            .expect("the directory is there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
        assert_eq!(
            std::fs::read_dir(&dir)
                .expect("the directory is read")
                .count(),
            0
        );
        std::fs::remove_dir(&dir).expect("the directory is removed");
    }
}

/// A checkpoint whose commit fails the scan a commit must pass is not
/// made: no branch is left, and the reason names the place and never
/// what was found there.
#[test]
fn a_checkpoint_that_fails_the_scan_is_not_made() {
    let dir = repository("scan");
    let item = ItemId(1);
    write(&dir, "a.txt", "one\n");
    commit_all(&dir, "base");
    write(&dir, "notes.md", "fine\nfor the example client\n");
    let policy = Policy::new(["example client"]);

    let not = make(&dir, item, "rook", None, &policy).expect_err("the scan refuses it");
    let NotMade::Scan(hits) = &not else {
        panic!("expected the scan to refuse it, got {not:?}");
    };
    assert_eq!(
        hits.iter()
            .map(|h| (h.file.as_str(), h.line))
            .collect::<Vec<_>>(),
        [("notes.md", Some(2))]
    );
    let why = not.why();
    assert!(
        why.starts_with("its commit fails the scan a commit must pass: notes.md:2: "),
        "{why}"
    );
    assert!(!why.contains("example client"), "{why}");
    assert!(!branch_exists(&dir, &branch(item)));
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// Where the worktree holds an unfinished rebase, or unmerged paths with
/// no rebase, no unmerged path is committed: the checkpoint holds what
/// the seat's branch held, follows that branch's tip, and leaves the
/// worktree as git left it.
#[test]
fn a_checkpoint_commits_no_unmerged_path_and_leaves_an_unfinished_rebase_where_it_is() {
    let dir = repository("unmerged");
    let item = ItemId(1);
    write(&dir, "a.txt", "one\n");
    commit_all(&dir, "base");
    ok(&dir, &["checkout", "-q", "-b", "rook"]);
    write(&dir, "a.txt", "rook's\n");
    let tip = commit_all(&dir, "rook's change");
    ok(&dir, &["checkout", "-q", "main"]);
    write(&dir, "a.txt", "main's\n");
    commit_all(&dir, "main's change");
    ok(&dir, &["checkout", "-q", "rook"]);
    let tree_of = |commit: &str| ok(&dir, &["rev-parse", &format!("{commit}^{{tree}}")]);

    // The rebase stops at the conflict, the head detached.
    assert!(git(&dir, &["rebase", "main"]).is_err());
    assert!(unfinished_rebase(&dir).is_some());
    let made = make(&dir, item, "rook", None, &Policy::default()).expect("a checkpoint is made");
    assert!(made.left_unmerged);
    assert_eq!(ok(&dir, &["rev-parse", &format!("{}^", made.commit)]), tip);
    assert_eq!(tree_of(&made.commit), tree_of(&tip));
    assert!(unfinished_rebase(&dir).is_some());
    assert_eq!(branch_tip(&dir, "rook"), Ok(tip.clone()));
    assert!(!ok(&dir, &["ls-files", "--unmerged"]).is_empty());
    ok(&dir, &["rebase", "--abort"]);

    // A merge that stops at the conflict leaves unmerged paths and no
    // rebase.
    assert!(git(&dir, &["merge", "main"]).is_err());
    assert!(unfinished_rebase(&dir).is_none());
    let made = make(&dir, item, "rook", None, &Policy::default()).expect("a checkpoint is made");
    assert!(made.left_unmerged);
    assert_eq!(ok(&dir, &["rev-parse", &format!("{}^", made.commit)]), tip);
    assert_eq!(tree_of(&made.commit), tree_of(&tip));
    assert!(!ok(&dir, &["ls-files", "--unmerged"]).is_empty());

    // Its tree leaves the worktree's files out, so it does not hold the
    // work of a checkpoint the worktree is said to hold, and keeps that
    // one as its second parent.
    let again = make(&dir, item, "rook", Some(&made.commit), &Policy::default())
        .expect("a checkpoint is made");
    assert!(again.left_unmerged);
    assert_eq!(again.keeps.as_ref(), Some(&made.commit));
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// An item passed on from one seat to another, each stopping on its
/// limit in a worktree of its own: the first seat's worktree is put back
/// to its head after its checkpoint, as a passing-on does, and the
/// second makes its checkpoint without taking the first's in. The
/// branch then names the second, and the first is still reachable from
/// it, as its second parent, which the second's message names. Where the
/// second seat merged the first checkpoint in, it is in that seat's
/// history already, and the third checkpoint has no second parent.
#[test]
fn a_later_checkpoint_from_another_seat_keeps_the_earlier_one_reachable() {
    let first = repository("passed-first");
    let item = ItemId(1);
    write(&first, "a.txt", "one\n");
    let base = commit_all(&first, "base");
    let second = worktree(&first, "passed-second", &base);

    write(&first, "a.txt", "the first seat's work\n");
    let earlier = make(&first, item, "rook", None, &Policy::default()).expect("the first is made");
    ok(&first, &["reset", "-q", "--hard"]);

    assert_eq!(earlier.keeps, None);

    write(&second, "b.txt", "the second seat's work\n");
    let later = make(&second, item, "wren", None, &Policy::default()).expect("the second is made");
    let tip = branch_tip(&first, &branch(item)).expect("the item's branch is there");
    assert_eq!(tip, later.commit);
    assert_eq!(later.keeps.as_ref(), Some(&earlier.commit));
    assert!(crate::git::is_ancestor(&first, &earlier.commit, &tip));
    assert_eq!(ok(&first, &["rev-parse", &format!("{tip}^")]), base);
    assert_eq!(
        ok(&first, &["rev-parse", &format!("{tip}^2")]),
        earlier.commit
    );
    assert_eq!(
        ok(&first, &["show", &format!("{tip}^2:a.txt")]),
        "the first seat's work"
    );
    let said = crate::checks::commit_message(&first, &tip).expect("the commit has a message");
    assert_eq!(
        said.trim(),
        message(item, "wren", false, Some(&earlier.commit))
    );
    assert!(said.contains(crate::git::short(&earlier.commit)));
    assert_eq!(crate::checks::named_item(&said), None);

    // The second seat takes the standing checkpoint in by a merge, and
    // its next checkpoint follows a head that holds it already. Its own
    // file is in the checkpoint, so the worktree's copy goes first.
    ok(&second, &["clean", "-q", "-f"]);
    ok(
        &second,
        &["merge", "-q", "--no-edit", "--no-ff", &branch(item)],
    );
    write(&second, "b.txt", "more of the second seat's work\n");
    let third = make(&second, item, "wren", None, &Policy::default()).expect("the third is made");
    assert_eq!(third.keeps, None);
    assert!(crate::git::is_ancestor(
        &first,
        &later.commit,
        &third.commit
    ));
    assert!(
        git(
            &first,
            &[
                "rev-parse",
                "--verify",
                "-q",
                &format!("{}^2", third.commit)
            ]
        )
        .is_err()
    );
    let said = crate::checks::commit_message(&first, &third.commit).expect("it has a message");
    assert_eq!(said.trim(), message(item, "wren", false, None));

    removed(&first, &[&second]);
}

/// A worktree of the repository `of`, as another seat's, on a branch of
/// its own named `name` that starts at `base`.
fn worktree(of: &Path, name: &str, base: &str) -> PathBuf {
    let dir = crate::scratch::dir(&format!("checkpoint-{name}"));
    ok(
        of,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            name,
            &dir.to_string_lossy(),
            base,
        ],
    );
    dir
}

/// Remove the repository `of` with its `worktrees`.
fn removed(of: &Path, worktrees: &[&Path]) {
    for dir in worktrees {
        ok(
            of,
            &["worktree", "remove", "--force", &dir.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(dir);
    }
    std::fs::remove_dir_all(of).expect("the test's directory is removed");
}

/// What `file` holds in `dir`, or `None` where it is not there.
fn held(dir: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(file)).ok()
}

/// Taking in a checkpoint and the one it keeps leaves the work of both
/// seats in the worktree, and a checkpoint made of a worktree said to
/// hold the standing one keeps nothing, so the seat after it takes in
/// one checkpoint and has the work as that worktree left it. The first
/// seat's work is a commit and two files of its worktree, and its
/// worktree is put back after its checkpoint, as a passing-on does; the
/// second seat makes its checkpoint without taking the first's in, so it
/// keeps it. A third seat's taking of the standing one brings in the
/// second's work alone, and its taking of the kept one brings in the
/// first's. That third seat then changes the second seat's file and
/// removes one of the first's, and its checkpoint, made with the
/// standing one given as held, has one parent: a fourth seat that takes
/// it in holds the changed file and not the removed one, which taking
/// the earlier checkpoints in again would set against the third seat's
/// or put back. Nothing is left in git's stash, which the worktrees
/// share.
#[test]
fn a_checkpoint_of_a_worktree_that_holds_the_standing_one_keeps_nothing() {
    let first = repository("kept-first");
    let item = ItemId(1);
    write(&first, "base.txt", "base\n");
    let base = commit_all(&first, "base");
    let [second, third, fourth] =
        ["kept-second", "kept-third", "kept-fourth"].map(|name| worktree(&first, name, &base));
    let (a, b, c) = (
        "the first seat's work\n",
        "the second seat's work\n",
        "the third seat's work\n",
    );

    write(&first, "committed.txt", "the first seat's commit\n");
    commit_all(&first, "work");
    write(&first, "a.txt", a);
    write(&first, "dropped.txt", "work the third seat removes\n");
    let earlier = make(&first, item, "rook", None, &Policy::default()).expect("the first is made");
    crate::pass_on::put_back(&first, &base).expect("the first seat's worktree is put back");

    write(&second, "b.txt", b);
    let later = make(&second, item, "wren", None, &Policy::default()).expect("the second is made");
    assert_eq!(later.keeps.as_ref(), Some(&earlier.commit));
    crate::pass_on::put_back(&second, &base).expect("the second seat's worktree is put back");

    assert_eq!(take_in(&third, &later.commit), Ok(Took::Whole));
    assert_eq!(held(&third, "b.txt").as_deref(), Some(b));
    assert_eq!(held(&third, "a.txt"), None);
    assert_eq!(held(&third, "committed.txt"), None);
    assert_eq!(take_in(&third, &earlier.commit), Ok(Took::Whole));
    assert_eq!(held(&third, "b.txt").as_deref(), Some(b));
    assert!(held(&third, "dropped.txt").is_some());
    assert_eq!(held(&third, "a.txt").as_deref(), Some(a));
    assert_eq!(
        held(&third, "committed.txt").as_deref(),
        Some("the first seat's commit\n")
    );
    assert_eq!(head(&third).expect("the worktree has a head"), base);

    let edited = "the second seat's work, as the third seat changed it\n";
    write(&third, "c.txt", c);
    write(&third, "b.txt", edited);
    std::fs::remove_file(third.join("dropped.txt")).expect("the third seat removes the file");
    let whole = make(
        &third,
        item,
        "kite",
        Some(&later.commit),
        &Policy::default(),
    )
    .expect("the third is made");
    assert_eq!(whole.keeps, None);
    let second_parent = format!("{}^2", whole.commit);
    assert!(git(&first, &["rev-parse", "--verify", "-q", &second_parent]).is_err());

    assert_eq!(take_in(&fourth, &whole.commit), Ok(Took::Whole));
    for (file, text) in [("a.txt", a), ("b.txt", edited), ("c.txt", c)] {
        assert_eq!(held(&fourth, file).as_deref(), Some(text), "{file}");
    }
    assert_eq!(held(&fourth, "dropped.txt"), None);
    assert_eq!(head(&fourth).expect("the worktree has a head"), base);
    assert_eq!(ok(&first, &["stash", "list"]), "");

    // Made with no checkpoint given as held, the same worktree's
    // checkpoint keeps the one that stands.
    let apart = make(&third, item, "kite", None, &Policy::default()).expect("one more is made");
    assert_eq!(apart.keeps.as_ref(), Some(&whole.commit));

    removed(&first, &[&second, &third, &fourth]);
}

/// A checkpoint that leaves the worktree's files out keeps the standing
/// one as its second parent, though it is given as held: its tree is the
/// tree of the commit it follows, and the work the seat took in is in
/// the worktree, uncommitted, and not in that tree. The second seat
/// commits a change of its own, takes the first seat's checkpoint in,
/// and merges a commit that changes the same file as its own, which
/// stops at the conflict; git merges only with an index that is its
/// head's, so the seat empties the index first, and the work taken in
/// stays in the worktree's files.
#[test]
fn a_checkpoint_that_leaves_the_files_out_keeps_the_one_its_worktree_holds() {
    let first = repository("left-out-first");
    let item = ItemId(1);
    write(&first, "base.txt", "base\n");
    let base = commit_all(&first, "base");
    let second = worktree(&first, "left-out-second", &base);
    let a = "the first seat's work\n";

    write(&first, "a.txt", a);
    let earlier = make(&first, item, "rook", None, &Policy::default()).expect("the first is made");
    crate::pass_on::put_back(&first, &base).expect("the first seat's worktree is put back");
    write(&first, "base.txt", "as the line of merges has it\n");
    let moved = commit_all(&first, "the line of merges moves");

    write(&second, "base.txt", "as the second seat has it\n");
    let own = commit_all(&second, "the second seat's commit");
    assert_eq!(take_in(&second, &earlier.commit), Ok(Took::Whole));
    ok(&second, &["reset", "-q"]);
    assert!(git(&second, &["merge", &moved]).is_err());
    assert_eq!(unmerged(&second), Ok(true));
    assert_eq!(held(&second, "a.txt").as_deref(), Some(a));

    let later = make(
        &second,
        item,
        "wren",
        Some(&earlier.commit),
        &Policy::default(),
    )
    .expect("the second is made");
    assert!(later.left_unmerged);
    assert_eq!(later.keeps.as_ref(), Some(&earlier.commit));
    let parent = |n: u8| ok(&first, &["rev-parse", &format!("{}^{n}", later.commit)]);
    assert_eq!(parent(1), own);
    assert_eq!(parent(2), earlier.commit);
    // The first seat's work is in the kept checkpoint and not in the
    // new one's own tree.
    let in_tree = |commit: &str| git(&first, &["show", &format!("{commit}:a.txt")]);
    assert!(in_tree(&format!("{}^1", later.commit)).is_err());
    assert_eq!(
        ok(&first, &["ls-tree", "--name-only", &later.commit]),
        "base.txt"
    );
    assert_eq!(in_tree(&earlier.commit).as_deref(), Ok(a.trim_end()));
    assert_eq!(
        branch_tip(&first, &branch(item)).as_ref(),
        Ok(&later.commit)
    );

    removed(&first, &[&second]);
}

/// Where two seats wrote one file apart, taking in the checkpoint of
/// each leaves the file with git's conflict markers and names it
/// ([`Took::Conflicts`]), and so does taking in a checkpoint whose work
/// changes a file the worktree's own branch changed since. The seat's
/// own change to another file is still in its worktree afterwards, and
/// nothing is in git's stash, which the worktrees share.
#[test]
fn taking_in_work_that_conflicts_leaves_it_marked_and_says_so() {
    let first = repository("conflict-first");
    let item = ItemId(1);
    write(&first, "base.txt", "base\n");
    let base = commit_all(&first, "base");
    let [second, third, moved] = ["conflict-second", "conflict-third", "conflict-moved"]
        .map(|name| worktree(&first, name, &base));

    write(&first, "a.txt", "as the first seat wrote it\n");
    let earlier = make(&first, item, "rook", None, &Policy::default()).expect("the first is made");
    crate::pass_on::put_back(&first, &base).expect("the first seat's worktree is put back");
    write(&second, "a.txt", "as the second seat wrote it\n");
    let later = make(&second, item, "wren", None, &Policy::default()).expect("the second is made");

    let conflicts = || Ok(Took::Conflicts(vec!["a.txt".to_owned()]));
    assert_eq!(take_in(&third, &later.commit), Ok(Took::Whole));
    assert_eq!(take_in(&third, &earlier.commit), conflicts());
    // The index holds the marked file as it holds the rest.
    assert_eq!(unmerged(&third), Ok(false));
    let marked = held(&third, "a.txt").expect("the file is there");
    assert!(marked.contains("<<<<<<<"), "{marked}");
    assert!(marked.contains("as the first seat wrote it"), "{marked}");
    assert!(marked.contains("as the second seat wrote it"), "{marked}");

    // The branch of the worktree changed the file since the checkpoint's
    // base, and the worktree holds a change of the seat's own.
    write(&moved, "a.txt", "as the branch has it since\n");
    commit_all(&moved, "the branch moves");
    write(&moved, "base.txt", "the seat's own change\n");
    assert_eq!(take_in(&moved, &later.commit), conflicts());
    let marked = held(&moved, "a.txt").expect("the file is there");
    assert!(marked.contains("<<<<<<<"), "{marked}");
    assert_eq!(
        held(&moved, "base.txt").as_deref(),
        Some("the seat's own change\n")
    );
    assert_eq!(ok(&first, &["stash", "list"]), "");

    // A commit git does not have is no conflict: git's words come back.
    assert!(take_in(&second, "0000000000000000000000000000000000000000").is_err());

    removed(&first, &[&second, &third, &moved]);
}

/// The record that `seat` took the checkpoint `commit` of I-1 in.
fn took_in(seat: &str, commit: &str) -> Command {
    Command::CheckpointTake {
        item: ItemId(1),
        seat: written::seat(seat),
        commit: CommitHash(commit.to_owned()),
    }
}

/// I-1 passed on from `seat`, as whoever starts the seats records it.
fn passed_on_from(seat: &str) -> Command {
    Command::PassOn {
        item: ItemId(1),
        seat: written::seat(seat),
        actor: Actor::Person,
        resets_at: None,
        files: None,
        words: None,
    }
}

/// What a seat's worktree holds of an item's checkpoints is what the log
/// says: a checkpoint ris made of it, and one the seat took in, until
/// ris passes the item on from the seat, which puts its worktree back.
/// The seat has the standing checkpoint and the one it keeps to take in,
/// less those, and holds the standing one once none is left. No
/// checkpoint, nothing to take.
#[test]
fn the_log_says_which_checkpoints_a_worktree_holds_and_which_it_has_to_take_in() {
    let (item, rook, kite, wren) = (
        ItemId(1),
        written::seat("rook"),
        written::seat("kite"),
        written::seat("wren"),
    );
    let none = written::loaded(claimed());
    assert_eq!(to_take(&none, item, &rook), None);
    assert_eq!(super::held(&none, item, &rook), None);

    // rook's worktree is what the first checkpoint was made of.
    let first = written::after(none, [made(1, "rook", "aaa", false)]);
    assert_eq!(to_take(&first, item, &rook), Some(vec![]));
    assert_eq!(super::held(&first, item, &rook), Some("aaa".to_owned()));
    assert_eq!(to_take(&first, item, &kite), Some(vec!["aaa".to_owned()]));
    assert_eq!(super::held(&first, item, &kite), None);

    // Passed on, rook's worktree is put back; kite claims and stops
    // without taking the checkpoint in, so its own keeps the first.
    let second = written::after(
        first,
        [
            passed_on_from("rook"),
            written::claim(1, "kite"),
            made_keeping(1, "kite", "bbb", false, Some("aaa")),
        ],
    );
    assert_eq!(in_worktree(&second, item, &rook), Vec::<String>::new());
    assert_eq!(in_worktree(&second, item, &kite), ["bbb"]);
    assert_eq!(to_take(&second, item, &kite), Some(vec!["aaa".to_owned()]));
    assert_eq!(super::held(&second, item, &kite), None);

    // wren takes the standing one in, then the one it keeps.
    let third = written::after(second, [passed_on_from("kite"), written::claim(1, "wren")]);
    assert_eq!(
        to_take(&third, item, &wren),
        Some(vec!["bbb".to_owned(), "aaa".to_owned()])
    );
    let one = written::after(third, [took_in("wren", "bbb")]);
    assert_eq!(to_take(&one, item, &wren), Some(vec!["aaa".to_owned()]));
    assert_eq!(super::held(&one, item, &wren), None);
    let both = written::after(one, [took_in("wren", "aaa")]);
    assert_eq!(to_take(&both, item, &wren), Some(vec![]));
    assert_eq!(super::held(&both, item, &wren), Some("bbb".to_owned()));
    assert_eq!(super::held(&both, item, &kite), None);

    // wren's checkpoint leaves its worktree's files out, so it keeps the
    // one wren held, which keeps the first, and the seat after wren has
    // all three to take in.
    let left = written::after(
        both,
        [
            made_keeping(1, "wren", "ccc", true, Some("bbb")),
            passed_on_from("wren"),
            written::claim(1, "rook"),
        ],
    );
    assert_eq!(
        to_take(&left, item, &rook),
        Some(vec!["ccc".to_owned(), "bbb".to_owned(), "aaa".to_owned()])
    );
}

/// Three checkpoints, each made by a seat that took nothing in and so
/// keeping the one before: rook's, kite's and wren's, each passed on.
/// The log is [`claimed`] with them.
fn three_kept_in_turn() -> crate::project::Loaded {
    written::after(
        written::loaded(claimed()),
        [
            made(1, "rook", "aaa", false),
            passed_on_from("rook"),
            written::claim(1, "kite"),
            made_keeping(1, "kite", "bbb", false, Some("aaa")),
            passed_on_from("kite"),
            written::claim(1, "wren"),
            made_keeping(1, "wren", "ccc", false, Some("bbb")),
            passed_on_from("wren"),
            written::claim(1, "finch"),
        ],
    )
}

/// Where three checkpoints stand in a run, each keeping the one before,
/// the first one's work is in neither later tree, so a seat new to the
/// item has all three to take in, the standing one first; one that took
/// the first two of them in has the third alone, and holds the standing
/// one once it has taken that in too.
#[test]
fn a_seat_has_every_checkpoint_of_a_run_each_keeping_the_one_before_to_take_in() {
    let (item, finch) = (ItemId(1), written::seat("finch"));
    let l = three_kept_in_turn();
    let all = ["ccc", "bbb", "aaa"].map(str::to_owned).to_vec();
    assert_eq!(super::chain(&l, item), Some(all.clone()));
    assert_eq!(to_take(&l, item, &finch), Some(all));
    assert_eq!(super::held(&l, item, &finch), None);

    let two = written::after(l, [took_in("finch", "ccc"), took_in("finch", "bbb")]);
    assert_eq!(to_take(&two, item, &finch), Some(vec!["aaa".to_owned()]));
    assert_eq!(super::held(&two, item, &finch), None);
    let three = written::after(two, [took_in("finch", "aaa")]);
    assert_eq!(to_take(&three, item, &finch), Some(vec![]));
    assert_eq!(super::held(&three, item, &finch), Some("ccc".to_owned()));
}

/// Three seats each make a checkpoint in a worktree of their own without
/// taking the one before in, each worktree put back after, as a
/// passing-on does, so each checkpoint keeps the one before. A fourth
/// seat that takes in what the log gives it to take, in order, holds the
/// files of all three.
#[test]
fn a_seat_that_takes_in_what_it_is_given_holds_the_work_of_every_seat_before_it() {
    let first = repository("run-first");
    let item = ItemId(1);
    write(&first, "base.txt", "base\n");
    let base = commit_all(&first, "base");
    let [second, third, fourth] =
        ["run-second", "run-third", "run-fourth"].map(|name| worktree(&first, name, &base));
    let work = |seat: &str| format!("{seat}'s work\n");

    let made_in = |dir: &Path, seat: &str| {
        write(dir, &format!("{seat}.txt"), &work(seat));
        let made = make(dir, item, seat, None, &Policy::default()).expect("it is made");
        crate::pass_on::put_back(dir, &base).expect("the worktree is put back");
        made
    };
    let x = made_in(&first, "rook");
    let y = made_in(&second, "kite");
    let z = made_in(&third, "wren");
    assert_eq!(y.keeps.as_ref(), Some(&x.commit));
    assert_eq!(z.keeps.as_ref(), Some(&y.commit));
    let record =
        |seat: &str, m: &super::Made| made_keeping(1, seat, &m.commit, false, m.keeps.as_deref());
    let l = written::after(
        written::loaded(claimed()),
        [
            record("rook", &x),
            passed_on_from("rook"),
            written::claim(1, "kite"),
            record("kite", &y),
            passed_on_from("kite"),
            written::claim(1, "wren"),
            record("wren", &z),
            passed_on_from("wren"),
            written::claim(1, "finch"),
        ],
    );

    let given = to_take(&l, item, &written::seat("finch")).expect("a checkpoint stands");
    assert_eq!(given, [z.commit, y.commit, x.commit]);
    for commit in &given {
        assert_eq!(take_in(&fourth, commit), Ok(Took::Whole), "{commit}");
    }
    for seat in ["rook", "kite", "wren"] {
        let file = format!("{seat}.txt");
        assert_eq!(held(&fourth, &file), Some(work(seat)), "{file}");
    }
    assert_eq!(head(&fourth).expect("the worktree has a head"), base);

    removed(&first, &[&second, &third, &fourth]);
}
