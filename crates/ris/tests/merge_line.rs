//! Merges from the seats' worktrees are made one at a time, in the order
//! they were asked for (`ris::merge_line`): a merge asked for behind
//! another waits its turn for as long as that one takes, says what it
//! waits for, as `ris status` does, and takes the commit it finds when
//! its turn comes; from then until it ends it is of that commit; a
//! waiting merge whose seat's work is ended leaves the line; and a merge
//! refused says what to do next.
//!
//! Every merge runs a stand-in check that records its run and then goes
//! on until the test writes a file for its seat saying whether it
//! passes, so a merge has its turn for as long as the test holds it and
//! no test waits a fixed time.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The builders, in the order of their items: `rook` holds `I-1`, `kite`
/// `I-2` and `finch` `I-3`.
const SEATS: [&str; 3] = ["rook", "kite", "finch"];

/// git with an identity of the test's own, so that nothing depends on
/// the machine's git configuration.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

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

fn err(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether some process holds the lock on `path`, as a shared probe
/// finds it.
fn locked_exclusively(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
}

/// The message of `seat`'s one commit, for its item `item`.
fn message(seat: &str, item: &str) -> [String; 2] {
    [
        format!("feat: {seat}"),
        format!("Item: {item}\nAgent: {seat}"),
    ]
}

/// `seat`'s item `item` done and not merged, in its worktree `tree`, as
/// one commit that adds a file named for the seat: handed over at two
/// commits, its own check passes and its merge is refused for the second
/// before any check of the merge runs; the two are then made one.
fn done_not_merged(tree: &Path, seat: &str, item: &str) {
    let [subject, trailers] = message(seat, item);
    let commit = |file: &str| {
        fs::write(tree.join(file), "its file\n").unwrap();
        git(tree, &["add", "-A"]);
        git(tree, &["commit", "-q", "-m", &subject, "-m", &trailers]);
    };
    commit(&format!("{seat}.txt"));
    commit("second.txt");
    let out = common::worked(tree, seat, &["done", item]);
    assert!(err(&out).contains("2 commits"), "{}", err(&out));
    git(tree, &["reset", "-q", "--hard", "HEAD~1"]);
}

/// A merge asked for with `ris merge`, which returns at once: the
/// worktree it was asked from, its item and what the command printed.
struct Merge {
    tree: PathBuf,
    item: String,
    asked: Output,
}

/// The project [`Project::new`] starts from, built once and copied.
const PROJECT: common::Build = common::Build {
    name: "merge-line",
    make: project,
};

/// A repository on `main` with one commit and a project in it with the
/// builders [`SEATS`], a phase open, and an item of it for each seat,
/// whose check is `ok`. Its checks file declares only `ok`: the check a
/// merge is held on names a directory of the test's own, so each test
/// writes the whole file.
fn project(main: &Path) {
    common::built::repository(main);
    let config = main.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        ),
    )
    .unwrap();
    fs::write(
        main.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    SEATS.iter().for_each(|seat| {
        common::built::person(main, &["seat", "add", seat, "--role", "builder"]);
    });
    common::built::person(main, &["phase", "open", "line"]);
    SEATS.iter().for_each(|seat| {
        common::built::person(
            main,
            &[
                "item",
                "add",
                &format!("a task for {seat}"),
                "--check",
                "ok",
            ],
        );
    });
}

/// A copy of [`PROJECT`] with three builders, each in a worktree of its
/// own with its item done and committed as one commit that adds a file
/// named for the seat, and the directory the stand-in check is steered
/// through, which is outside the repository so that nothing it writes is
/// a change to a tree.
struct Project {
    base: PathBuf,
    main: PathBuf,
    steer: PathBuf,
}

impl Project {
    fn new(name: &str) -> Self {
        // Canonical, as the stand-in's command and the project name it.
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ris-merge-line-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (main, steer) = (PROJECT.copy_to(&base.join("proj")), base.join("steer"));
        fs::create_dir_all(&steer).unwrap();
        // The stand-in runs in the worktree of the seat whose merge it
        // checks, and is steered by that worktree's name: it records its
        // run, goes on until the seat's file is there, and passes when
        // the file says `pass`.
        let s = steer.display();
        let stand_in = format!(
            "w=${{PWD##*/}}; echo $w >> {s}/runs; while [ ! -f {s}/$w ]; do sleep 0.05; done; \
             test \"$(cat {s}/$w)\" = pass"
        );
        // Every declared check is one `ris merge` runs; `ris done` runs
        // the item's own, which is `ok`.
        fs::write(
            main.join(".osiris/checks.toml"),
            format!(
                "[checks.ok]\ncommand = \"true\"\n\n[checks.held]\ncommand = {}\n",
                toml_string(&stand_in)
            ),
        )
        .unwrap();
        let p = Self { base, main, steer };
        SEATS.iter().zip(1..).for_each(|(seat, n)| {
            let item = format!("I-{n}");
            ok(&p.main, "person", &["worktree", seat]);
            let tree = p.tree(seat);
            ok(&tree, seat, &["claim", &item]);
            done_not_merged(&tree, seat, &item);
        });
        p
    }

    /// `seat`'s worktree.
    fn tree(&self, seat: &str) -> PathBuf {
        self.base.join(format!("proj-{seat}"))
    }

    /// Ask for the merge of `seat`'s item `item` from its worktree with
    /// `ris merge`, which returns at once, its merge running apart.
    fn merge(&self, seat: &str, item: &str) -> Merge {
        let tree = self.tree(seat);
        let asked = ris(&tree, seat, &["merge", item]);
        Merge {
            tree,
            item: item.to_owned(),
            asked,
        }
    }

    /// The seats whose merge's check has run so far, in the order the
    /// runs began.
    fn runs(&self) -> Vec<String> {
        fs::read_to_string(self.steer.join("runs"))
            .unwrap_or_default()
            .lines()
            .map(|tree| tree.trim_start_matches("proj-").to_owned())
            .collect()
    }

    /// Wait until the check of `seat`'s merge runs: its turn has come,
    /// and it is held there until [`Self::go`].
    fn until_checking(&self, seat: &str) {
        common::until(&format!("the check of {seat}'s merge to run"), || {
            self.runs().last().is_some_and(|last| last == seat)
        });
    }

    /// Let the check of `seat`'s merge end, passing or not, now or when
    /// it comes to run.
    fn go(&self, seat: &str, pass: bool) {
        let fresh = self.steer.join(format!(".{seat}"));
        fs::write(&fresh, if pass { "pass" } else { "fail" }).unwrap();
        fs::rename(fresh, self.steer.join(format!("proj-{seat}"))).unwrap();
    }

    /// What `ris status` gives as JSON for the merge of `seat` where it
    /// waits its turn in the line: null where it does not.
    fn waits(&self, seat: &str) -> serde_json::Value {
        let status = ok(&self.main, "person", &["--json", "status"]);
        let status: serde_json::Value = serde_json::from_str(&status).unwrap();
        status["data"]["seats"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["seat"] == seat)
            .map(|s| s["work"][0]["merge_line"].clone())
            .unwrap_or_default()
    }

    /// Wait until `seat`'s merge waits its turn with `ahead` merges
    /// ahead of it.
    fn until_waiting(&self, seat: &str, ahead: u64) {
        common::until(
            &format!("{seat}'s merge to wait its turn behind {ahead}"),
            || self.waits(seat)["ahead"] == ahead,
        );
    }

    /// The item's state, the word `ris show` gives it.
    fn state(&self, item: &str) -> String {
        ok(&self.main, "person", &["show", item])
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    /// The subjects of the commits on the phase's branch beyond the
    /// base, oldest first.
    fn landed(&self) -> Vec<String> {
        git(
            &self.main,
            &["log", "--reverse", "--format=%s", "main..phase/P-1"],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }

    /// Whether the worker of any work in the project still runs: whether
    /// any work's `out` lock is held.
    fn workers_run(&self) -> bool {
        fs::read_dir(self.main.join(".osiris/work"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|work| locked_exclusively(&work.path().join("out")))
    }
}

impl Drop for Project {
    /// A stand-in still waiting when a test fails would wait for ever, so
    /// each is let go first. The project is removed once no worker runs,
    /// so nothing is taken from under one; a test that failed leaves it
    /// to be looked at, and does not wait in a panic.
    // Mutable by interface: `std::ops::Drop` hands `drop` a mutable
    // reference to the value.
    fn drop(&mut self) {
        SEATS.iter().for_each(|seat| {
            let _ = fs::write(self.steer.join(format!("proj-{seat}")), "fail");
        });
        if std::thread::panicking() {
            return;
        }
        common::until("every worker to end", || !self.workers_run());
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// What `merge` and its work printed once the work has ended
/// ([`common::work_after`]).
fn ended(merge: Merge) -> Output {
    common::work_after(&merge.tree, &["merge", &merge.item], merge.asked)
}

/// A merge's output once it has ended, which must be a merge made.
fn made(merge: Merge, item: &str) -> Output {
    let out = ended(merge);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{text}{}", err(&out));
    assert!(text.contains(&format!("{item} merged at ")), "{text}");
    out
}

#[test]
fn merges_are_made_in_the_order_asked_for_and_each_says_where_it_stands() {
    let p = Project::new("order");
    let rook = p.merge("rook", "I-1");
    p.until_checking("rook");
    let kite = p.merge("kite", "I-2");
    p.until_waiting("kite", 1);
    let finch = p.merge("finch", "I-3");
    p.until_waiting("finch", 2);

    let waits = p.waits("finch");
    assert_eq!(
        (&waits["merging"], &waits["merging_seat"]),
        (&serde_json::json!("I-1"), &serde_json::json!("rook")),
        "{waits}"
    );
    assert!(waits["merging_seconds"].is_u64(), "{waits}");
    let status = ok(&p.main, "person", &["status"]);
    assert!(
        status.contains("it waits its turn to merge: I-1 (rook) is being merged, for "),
        "{status}"
    );
    assert!(status.contains("1 merge is ahead of it"), "{status}");
    assert!(status.contains("2 merges are ahead of it"), "{status}");
    assert_eq!(p.waits("rook"), serde_json::Value::Null);

    // The checks of the two behind are let go first, the last asked
    // before the one asked ahead of it: nothing but the line holds
    // either back, and neither has run when the first is let go.
    p.go("finch", true);
    p.go("kite", true);
    assert_eq!(p.runs(), ["rook"]);
    p.go("rook", true);
    made(rook, "I-1");
    let (kite, finch) = (made(kite, "I-2"), made(finch, "I-3"));

    assert_eq!(p.runs(), SEATS);
    assert_eq!(p.landed(), ["feat: rook", "feat: kite", "feat: finch"]);
    let (kite, finch) = (err(&kite), err(&finch));
    assert!(
        kite.contains("I-2 waits its turn to merge: I-1 (rook) is being merged, for "),
        "{kite}"
    );
    assert!(kite.contains("and 1 merge is ahead of it; "), "{kite}");
    assert!(finch.contains("and 2 merges are ahead of it; "), "{finch}");
    assert!(
        kite.contains("the merge takes the commit it finds then"),
        "{kite}"
    );
}

#[test]
fn a_commit_changed_while_its_merge_waits_is_the_one_that_lands() {
    let p = Project::new("amended");
    let rook = p.merge("rook", "I-1");
    p.until_checking("rook");
    let kite = p.merge("kite", "I-2");
    p.until_waiting("kite", 1);

    let tree = p.tree("kite");
    fs::write(tree.join("later.txt"), "added while the merge waited\n").unwrap();
    git(&tree, &["add", "-A"]);
    git(&tree, &["commit", "-q", "--amend", "--no-edit"]);

    p.go("rook", true);
    p.go("kite", true);
    made(rook, "I-1");
    made(kite, "I-2");
    assert_eq!(
        git(&p.main, &["show", "phase/P-1:later.txt"]),
        "added while the merge waited\n"
    );
    assert_eq!(p.landed(), ["feat: rook", "feat: kite"]);
}

#[test]
fn a_branch_or_a_file_changed_while_the_checks_run_refuses_the_merge() {
    let p = Project::new("moved");
    let rook = p.merge("rook", "I-1");
    p.until_checking("rook");
    let kite = p.merge("kite", "I-2");
    p.until_waiting("kite", 1);

    // rook's commit is made again while its checks run: the same tree
    // under another message, so only the branch has moved.
    let [_, trailers] = message("rook", "I-1");
    git(
        &p.tree("rook"),
        &[
            "commit",
            "-q",
            "--amend",
            "-m",
            "feat: rook, again",
            "-m",
            &trailers,
        ],
    );
    p.go("rook", true);
    let rook = ended(rook);
    let said = err(&rook);
    assert!(!rook.status.success(), "{said}");
    assert!(
        said.contains("refused: your branch moved while I-1's checks ran"),
        "{said}"
    );
    assert!(
        said.contains("\n  next: run `ris done I-1` again"),
        "{said}"
    );
    assert_eq!(p.state("I-1"), "done");

    // The refusal took rook's merge out of the line, so kite's turn has
    // come. A file written while its checks run refuses it in turn.
    p.until_checking("kite");
    fs::write(p.tree("kite").join("stray.txt"), "not in the commit\n").unwrap();
    p.go("kite", true);
    let kite = ended(kite);
    let said = err(&kite);
    assert!(!kite.status.success(), "{said}");
    assert!(
        said.contains("refused: your worktree changed while I-2's checks ran (stray.txt)"),
        "{said}"
    );
    assert!(said.contains("\n  next: clear the changes"), "{said}");
    assert_eq!(p.landed(), [""; 0]);
}

#[test]
fn a_waiting_merge_whose_seats_work_is_ended_leaves_the_line_and_the_next_is_made() {
    let p = Project::new("ended");
    let rook = p.merge("rook", "I-1");
    p.until_checking("rook");
    let kite = p.merge("kite", "I-2");
    p.until_waiting("kite", 1);
    let finch = p.merge("finch", "I-3");
    p.until_waiting("finch", 2);

    let said = ok(&p.main, "person", &["down", "--now", "kite"]);
    assert!(said.contains("ris ends `ris merge I-2`"), "{said}");
    let kite = ended(kite);
    assert!(!kite.status.success(), "{}", err(&kite));

    // The leaving of kite's merge is recorded by whichever sees first
    // that its process is gone, the supervisor or the merge behind it;
    // either way the one behind it is made, and kite's is not.
    p.go("finch", true);
    p.go("rook", true);
    made(rook, "I-1");
    made(finch, "I-3");
    assert_eq!(p.runs(), ["rook", "finch"]);
    assert_eq!(p.landed(), ["feat: rook", "feat: finch"]);
    assert_eq!(p.state("I-2"), "done");
}

#[test]
fn a_merge_refused_says_what_to_do_next_whatever_refused_it() {
    let p = Project::new("refused");
    let refused = |seat: &str, item: &str| {
        let out = ended(p.merge(seat, item));
        assert!(!out.status.success(), "{}", err(&out));
        err(&out)
    };
    let next = "\n  next: ";

    // A file its commit does not hold, before the merge is asked for.
    let stray = p.tree("rook").join("stray.txt");
    fs::write(&stray, "not in the commit\n").unwrap();
    let said = refused("rook", "I-1");
    assert!(said.contains("your worktree holds changes"), "{said}");
    assert!(said.contains(next), "{said}");
    fs::remove_file(&stray).unwrap();

    // A check that fails.
    p.go("rook", false);
    let said = refused("rook", "I-1");
    assert!(said.contains("check(s) failed"), "{said}");
    assert!(said.contains(next), "{said}");

    // Two commits where the item lands as one.
    let tree = p.tree("kite");
    fs::write(tree.join("second.txt"), "a second commit\n").unwrap();
    git(&tree, &["add", "-A"]);
    let [_, trailers] = message("kite", "I-2");
    git(
        &tree,
        &["commit", "-q", "-m", "feat: more", "-m", &trailers],
    );
    let said = refused("kite", "I-2");
    assert!(said.contains(next), "{said}");

    // An item that is not done.
    ok(
        &p.main,
        "person",
        &["item", "add", "a fourth", "--check", "ok"],
    );
    let said = refused("finch", "I-4");
    assert!(said.contains(next), "{said}");

    // None of them is left in the line: nothing is ahead of a merge
    // asked for now, whose check runs at once.
    assert_eq!(p.landed(), [""; 0]);
    git(&tree, &["reset", "-q", "--hard", "HEAD~1"]);
    p.go("kite", true);
    made(p.merge("kite", "I-2"), "I-2");
}
