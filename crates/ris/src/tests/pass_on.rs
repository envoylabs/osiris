//! Passing an item on: which items a stop passes on, what the log keeps
//! of the pass and what the brief and `ris show` say of it, and what the
//! files and the put-back do in a repository of the test's own.

use std::path::{Path, PathBuf};

use ris_core::command::{Checkpointed, Command, Tag};
use ris_core::ids::{Actor, CheckId, CommitHash, EvidenceId, Hash, ItemId};
use ris_core::primitives::ItemState;
use ris_core::text::Policy;

use super::{due, files, handoff, put_back, standing};
use crate::config::PassOnAfter;
use crate::git::{current_branch, git, head};
use crate::runner::RunEnd;
use crate::written;

/// An hour, in milliseconds.
const HOUR: u64 = 3_600_000;

/// A run's end on its tool's usage limit, resetting at `resets_at`.
fn limit(resets_at: Option<u64>) -> RunEnd {
    RunEnd::UsageLimit {
        resets: None,
        resets_at,
    }
}

/// The start of a run of `seat`, as whoever starts the seats records it.
fn run_start(seat: &str) -> Command {
    Command::RunStart {
        seat: written::seat(seat),
        actor: Actor::Person,
        runner: written::text("claude"),
        model: None,
        reasoning: None,
        process: None,
        at_reset: false,
        held_back_until: None,
    }
}

/// The record of what became of rook's work on I-1 at a stop.
fn checkpoint(outcome: Checkpointed) -> Command {
    Command::Checkpoint {
        item: ItemId(1),
        seat: written::seat("rook"),
        actor: Actor::Person,
        outcome,
    }
}

/// A checkpoint of rook's work on I-1, holding its worktree whole or not.
fn made(left_unmerged: bool) -> Command {
    made_keeping(left_unmerged, None)
}

/// A checkpoint of rook's work on I-1 that keeps the checkpoint `keeps`,
/// made before it, as its second parent.
fn made_keeping(left_unmerged: bool, keeps: Option<&str>) -> Command {
    checkpoint(Checkpointed::Made {
        commit: CommitHash("0123456789abcdef".to_owned()),
        left_unmerged,
        keeps: keeps.map(|k| CommitHash(k.to_owned())),
    })
}

/// An open phase with I-1, which rook has claimed, and rook's run going.
fn running() -> [Command; 4] {
    [
        written::open("limits"),
        written::checked("the runner", &["build"]),
        written::claim(1, "rook"),
        run_start("rook"),
    ]
}

/// I-1 passed on from rook, with the note given.
fn passed(files: Option<&str>, words: Option<&str>, resets_at: Option<u64>) -> Command {
    Command::PassOn {
        item: ItemId(1),
        seat: written::seat("rook"),
        actor: Actor::Person,
        resets_at,
        files: files.map(written::text),
        words: words.map(written::text),
    }
}

/// An item is passed on where the key gives a length, the run ended on
/// a usage limit whose reset is further off than it or not known, and
/// the item's checkpoint was made at this stop holding the worktree
/// whole; and in no other case.
#[test]
fn an_item_is_passed_on_only_past_the_wait_and_with_its_work_kept_whole() {
    let rook = written::seat("rook");
    let kept = written::after(written::loaded(running()), [made(false)]);
    let two_hours = PassOnAfter::After(2 * HOUR);
    let now = 1_000 * HOUR;
    let one = [ItemId(1)];

    assert_eq!(due(PassOnAfter::Off, &limit(None), now, &kept, &rook), []);
    assert_eq!(
        due(two_hours, &limit(Some(now + HOUR)), now, &kept, &rook),
        []
    );
    assert_eq!(
        due(two_hours, &limit(Some(now + 2 * HOUR)), now, &kept, &rook),
        [],
        "a reset exactly at the length is waited for"
    );
    assert_eq!(
        due(two_hours, &limit(Some(now + 3 * HOUR)), now, &kept, &rook),
        one
    );
    assert_eq!(due(two_hours, &limit(None), now, &kept, &rook), one);
    for end in [RunEnd::Finished, RunEnd::Error, RunEnd::NoResult] {
        assert_eq!(due(two_hours, &end, now, &kept, &rook), [], "{end:?}");
    }
    assert_eq!(
        due(two_hours, &limit(None), now, &kept, &written::seat("kite")),
        []
    );

    // Its worktree held what the checkpoint left there.
    let unmerged = written::after(written::loaded(running()), [made(true)]);
    assert_eq!(due(two_hours, &limit(None), now, &unmerged, &rook), []);
    // No checkpoint was made at this stop, though one was before.
    let refused = written::after(
        written::after(written::loaded(running()), [made(false)]),
        [checkpoint(Checkpointed::Refused {
            why: written::text("git could not make its commit"),
        })],
    );
    assert_eq!(due(two_hours, &limit(None), now, &refused, &rook), []);
    let before = written::loaded([
        written::open("limits"),
        written::add("the runner", Tag::Open),
        written::claim(1, "rook"),
        made(false),
        run_start("rook"),
    ]);
    assert_eq!(due(two_hours, &limit(None), now, &before, &rook), []);
    // The seat also holds a done item, whose commit is on its branch.
    let also_done = written::loaded([
        written::open("limits"),
        written::add("the runner", Tag::Open),
        written::add("the parser", Tag::Open),
        written::claim(2, "rook"),
        written::done(2, "rook"),
        written::claim(1, "rook"),
        run_start("rook"),
        made(false),
    ]);
    assert_eq!(due(two_hours, &limit(None), now, &also_done, &rook), []);
    // Nor once the run is no longer in the log.
    assert_eq!(
        due(
            two_hours,
            &limit(None),
            now,
            &written::loaded(running()[..3].to_vec()),
            &rook
        ),
        []
    );
}

/// The pass stands until the item merges, with what was recorded of it,
/// and the item is ready for any seat to claim.
#[test]
fn the_pass_stands_with_its_note_until_the_item_merges() {
    let l = written::after(
        written::loaded(running()),
        [
            made(false),
            passed(Some("src/a.rs\nsrc/b.rs"), Some("halfway"), None),
        ],
    );
    assert_eq!(l.state.items[&ItemId(1)].state, ItemState::Ready);
    let p = standing(&l, ItemId(1)).expect("the pass stands");
    assert_eq!(p.from, written::seat("rook"));
    assert_eq!(p.resets_at, None);
    assert_eq!(
        p.files,
        Some(vec!["src/a.rs".to_owned(), "src/b.rs".to_owned()])
    );
    assert_eq!(p.words.as_deref(), Some("halfway"));

    let bare = written::after(written::loaded(running()), [passed(None, None, Some(5))]);
    let p = standing(&bare, ItemId(1)).expect("the pass stands");
    assert_eq!((p.files, p.words, p.resets_at), (None, None, Some(5)));

    let merged = written::after(
        l,
        [
            written::claim(1, "kite"),
            written::done(1, "kite"),
            written::merge(1),
        ],
    );
    assert_eq!(standing(&merged, ItemId(1)), None);
}

/// The brief of a passed-on item, for the seat that claims it next,
/// cites the checkpoint and gives the note: whose it was, the reset, the
/// check runs recorded until the pass, the files and the start of the
/// seat's last words, and how to build on it. `ris show` gives the note
/// whole.
#[test]
fn the_brief_of_a_passed_on_item_gives_the_note_of_where_it_stood() {
    let ran = |passed| Command::CheckRan {
        item: ItemId(1),
        check: CheckId("build".to_owned()),
        passed,
        evidence: EvidenceId(Hash::ZERO),
    };
    let words = "The parser takes the new key. Next the tests for its refusal.";
    let l = written::after(
        written::loaded(running()),
        [
            ran(false),
            made(false),
            passed(Some("src/a.rs\nsrc/b.rs"), Some(words), None),
            written::claim(1, "kite"),
            ran(true),
        ],
    );
    let (text, data) = crate::render::brief::brief(
        &l,
        ItemId(1),
        &written::agent("kite"),
        "builder",
        &crate::render::brief::Rules {
            path: None,
            content: "",
        },
    );
    let at = crate::status::clock(standing(&l, ItemId(1)).expect("it stands").at);
    let note = format!(
        "\n  checkpoint: branch checkpoint/I-1 (0123456789ab) holds the work rook left unfinished \
         when its run ended on a usage limit: what it had committed, and the changed and new \
         files of its worktree\n  \
         passed on: from rook at {at}, whose usage limit resets at a time its tool did not give\n    \
         checks run: build failed\n    \
         files changed: src/a.rs, src/b.rs\n    \
         its last words: The parser takes the new key. (in full: ris show I-1)\n    \
         to build on it: `ris checkpoint take I-1`, run in your worktree, puts its work there \
         uncommitted; the item still lands as one commit of yours\n"
    );
    assert!(format!("{text}\n").contains(&note), "{text}");
    assert_eq!(data.passed_on, standing(&l, ItemId(1)));

    let shown = crate::render::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(
        shown
            .text
            .contains(&format!("    its last words: {words}\n")),
        "{}",
        shown.text
    );
    assert_eq!(shown.json["passed_on"]["from"], "rook");
    assert_eq!(shown.json["passed_on"]["files"][1], "src/b.rs");

    // An item never passed on says nothing of it.
    let none = written::loaded(running());
    let shown = crate::render::show(&none, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(!shown.text.contains("passed on"), "{}", shown.text);
    assert!(shown.json.get("passed_on").is_none(), "{}", shown.json);
}

/// Where the checkpoint of a passed-on item keeps the one made before
/// it, the brief and `ris show` say that the command that takes its work
/// in takes that one's in as well.
#[test]
fn the_brief_of_a_passed_on_item_says_its_command_takes_in_a_kept_checkpoint() {
    let keeps = "fedcba9876543210";
    let l = written::after(
        written::loaded(running()),
        [
            made_keeping(false, Some(keeps)),
            passed(None, None, None),
            written::claim(1, "kite"),
        ],
    );
    let line = "\n    to build on it: `ris checkpoint take I-1`, run in your worktree, puts its \
                work there uncommitted, with the work of the earlier checkpoint it keeps; the \
                item still lands as one commit of yours\n";
    let (text, _) = crate::render::brief::brief(
        &l,
        ItemId(1),
        &written::agent("kite"),
        "builder",
        &crate::render::brief::Rules {
            path: None,
            content: "",
        },
    );
    assert!(format!("{text}\n").contains(line), "{text}");
    let shown = crate::render::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(format!("{}\n", shown.text).contains(line), "{}", shown.text);
}

/// Where the checkpoint of a passed-on item keeps one that keeps one in
/// turn, the brief and `ris show` count both as the earlier checkpoints
/// the command takes in; a seat that has taken one of them in is told of
/// the one left.
#[test]
fn the_brief_of_a_passed_on_item_counts_each_earlier_checkpoint_it_has_to_take_in() {
    let made_as = |commit: &str, keeps: Option<&str>| {
        checkpoint(Checkpointed::Made {
            commit: CommitHash(commit.to_owned()),
            left_unmerged: false,
            keeps: keeps.map(|k| CommitHash(k.to_owned())),
        })
    };
    let l = written::after(
        written::loaded(running()),
        [
            made_as("aaa", None),
            made_as("bbb", Some("aaa")),
            made_keeping(false, Some("bbb")),
            passed(None, None, None),
            written::claim(1, "kite"),
        ],
    );
    let line = |kept: &str| {
        format!(
            "\n    to build on it: `ris checkpoint take I-1`, run in your worktree, puts its work \
             there uncommitted, with the work of {kept}; the item still lands as one commit of \
             yours\n"
        )
    };
    let two = line("the 2 earlier checkpoints it keeps, each kept by the one after it");
    let brief = |l: &crate::project::Loaded| {
        crate::render::brief::brief(
            l,
            ItemId(1),
            &written::agent("kite"),
            "builder",
            &crate::render::brief::Rules {
                path: None,
                content: "",
            },
        )
        .0
    };
    let text = brief(&l);
    assert!(format!("{text}\n").contains(&two), "{text}");
    let shown = crate::render::show(&l, "I-1", &Actor::Person, crate::style::Styling::PLAIN)
        .expect("the item is shown");
    assert!(format!("{}\n", shown.text).contains(&two), "{}", shown.text);

    let took = written::after(
        l,
        [Command::CheckpointTake {
            item: ItemId(1),
            seat: written::seat("kite"),
            commit: CommitHash("bbb".to_owned()),
        }],
    );
    let text = brief(&took);
    let one = line("the earlier checkpoint it keeps");
    assert!(format!("{text}\n").contains(&one), "{text}");
}

/// The brief lists at most so many files, with where to read the rest.
#[test]
fn the_brief_names_the_first_files_and_counts_the_rest() {
    let many: Vec<String> = (1..=10).map(|n| format!("f{n}.rs")).collect();
    let l = written::after(
        written::loaded(running()),
        [passed(Some(&many.join("\n")), None, None)],
    );
    let (text, _) = crate::render::brief::brief(
        &l,
        ItemId(1),
        &written::agent("kite"),
        "builder",
        &crate::render::brief::Rules {
            path: None,
            content: "",
        },
    );
    assert!(
        text.contains(
            "files changed: f1.rs, f2.rs, f3.rs, f4.rs, f5.rs, f6.rs, f7.rs, f8.rs, and 2 more \
             (in full: ris show I-1)\n    its last words: none kept\n"
        ),
        "{text}"
    );
}

/// What the seat the item was taken from is told: where its work is,
/// and what became of its worktree.
#[test]
fn the_handoff_says_where_the_work_is_and_what_became_of_the_worktree() {
    let put = handoff(ItemId(3), "checkpoint/I-3", "phase/P-2", &Ok(()));
    assert_eq!(
        put,
        "I-3 was returned to ready when your run stopped on its usage limit, which resets \
         later than [runner] pass_on_after waits for or at a time your tool did not give, and \
         another seat may take it. You no longer hold it. Your unfinished work on it is on the \
         branch checkpoint/I-3. Your worktree was put back on phase/P-2, holding nothing of it."
    );
    let failed = handoff(
        ItemId(3),
        "checkpoint/I-3",
        "phase/P-2",
        &Err("fatal: could not reset\nmore".to_owned()),
    );
    assert!(
        failed.ends_with(
            "Your worktree could not be put back on phase/P-2 (fatal: could not reset): it still \
             holds that work, which the checkpoint holds too; next, in your worktree: `git reset \
             --hard phase/P-2` and `git clean -fd`."
        ),
        "{failed}"
    );
}

/// Git in `dir`, failing the test with what git said.
fn ok(dir: &Path, args: &[&str]) -> String {
    git(dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
}

/// A repository of the test's own on `main`, which the machine's git
/// configuration does not reach, committing as the tests' identity.
fn repository(name: &str) -> PathBuf {
    let dir = crate::scratch::dir(&format!("pass-on-{name}"));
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

/// A worktree whose index another git holds locked, as a `git status`
/// refreshing it does, is not put back, and what is said is git's words
/// about the lock; once the lock is let go, it is.
#[test]
fn a_worktree_whose_index_is_locked_is_not_put_back() {
    let dir = repository("locked");
    write(&dir, "a.txt", "one\n");
    ok(&dir, &["add", "--all"]);
    ok(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, &["branch", "phase"]);
    write(&dir, "a.txt", "changed\n");
    let lock = dir.join(".git/index.lock");
    std::fs::write(&lock, "").expect("the lock is taken");

    let refused = put_back(&dir, "phase").expect_err("a locked index stops the reset");
    assert!(refused.contains("index.lock"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).expect("a.txt is there"),
        "changed\n"
    );
    std::fs::remove_file(&lock).expect("the lock is let go");
    put_back(&dir, "phase").expect("the worktree is put back");
    assert_eq!(ok(&dir, &["status", "--porcelain"]), "");
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}

/// The files a checkpoint changes are those of the seat's commits and of
/// its worktree since its branch left the phase branch, and none the
/// phase branch moved on by since. Put back, the worktree is on the
/// phase branch's tip, with nothing of the work in it and what git
/// ignores kept.
#[test]
fn the_files_are_the_work_and_the_put_back_leaves_the_phase_branch() {
    let dir = repository("whole");
    write(&dir, ".gitignore", "ignored.txt\n");
    write(&dir, "a.txt", "one\n");
    ok(&dir, &["add", "--all"]);
    ok(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, &["branch", "phase"]);
    ok(&dir, &["checkout", "-q", "-b", "rook"]);
    write(&dir, "committed.txt", "by the seat\n");
    ok(&dir, &["add", "--all"]);
    ok(&dir, &["commit", "-q", "-m", "the seat's commit"]);
    write(&dir, "a.txt", "changed\n");
    write(&dir, "new.txt", "new\n");
    write(&dir, "ignored.txt", "a build cache\n");
    // The phase branch moves on after the seat's branch left it.
    ok(&dir, &["checkout", "-q", "phase"]);
    write(&dir, "landed.txt", "another item\n");
    ok(&dir, &["add", "landed.txt"]);
    ok(&dir, &["commit", "-q", "-m", "another item"]);
    let phase_tip = head(&dir).expect("the phase branch has a head");
    ok(&dir, &["checkout", "-q", "rook"]);

    let made = crate::checkpoint::make(&dir, ItemId(1), "rook", None, &Policy::default())
        .expect("a checkpoint is made");
    assert_eq!(
        files(&dir, "phase", &made.commit),
        Ok(vec![
            "a.txt".to_owned(),
            "committed.txt".to_owned(),
            "new.txt".to_owned()
        ])
    );

    put_back(&dir, "phase").expect("the worktree is put back");
    assert_eq!(head(&dir), Ok(phase_tip));
    assert_eq!(current_branch(&dir), Ok("rook".to_owned()));
    assert_eq!(ok(&dir, &["status", "--porcelain"]), "");
    assert!(!dir.join("new.txt").exists());
    assert!(dir.join("ignored.txt").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).expect("a.txt is there"),
        "one\n"
    );
    std::fs::remove_dir_all(&dir).expect("the test's directory is removed");
}
