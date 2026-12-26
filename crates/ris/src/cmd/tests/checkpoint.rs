//! What `ris checkpoint take` puts in a seat's worktree and records,
//! against a real store and a repository of the test's own
//! (`cmd::own`), with the checkpoints made as the stop of a run makes
//! them (`cmd::seat::checkpointed`). Who may take one in is the core's
//! and is tested there.

use std::path::{Path, PathBuf};

use ris::project::{Appended, CliError, Project};
use ris::runner::RunEnd;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::refusal::Refusal;

use super::take_into;
use crate::cmd::own::{self, add, open, run, seat};

/// The seats of these tests, each a builder.
const SEATS: &str = "[agents.rook]\nrole = \"builder\"\n[agents.wren]\nrole = \"builder\"\n\
                     [agents.kite]\nrole = \"builder\"\n[agents.heron]\nrole = \"lead\"\n";

/// A project named `name` in a repository of its own with one commit,
/// which is given back, an open phase and I-1.
fn project(name: &str) -> (Project, String) {
    let p = own::seated(&own::project(name), SEATS);
    own::git_repo(&p);
    own::identified(&p);
    write(&p.root, "base.txt", "base\n");
    let base = own::commit(&p, &["base.txt"], "base");
    open(&p, "limits");
    add(&p, "the runner");
    (p, base)
}

/// Git in `dir`, failing the test with what git said.
fn git(dir: &Path, args: &[&str]) -> String {
    ris::git::git(dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
}

/// Write `text` to `file` in `dir`.
fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).expect("the file is written");
}

/// What `file` holds in `dir`, or `None` where it is not there.
fn held(dir: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(file)).ok()
}

/// A worktree of `p`'s repository for the seat `name`, on a branch of
/// its own that starts at `base`.
fn worktree(p: &Project, name: &str, base: &str) -> PathBuf {
    let dir = own::dir(&format!(
        "{}-{name}",
        p.root.file_name().unwrap().to_string_lossy()
    ));
    git(
        &p.root,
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

/// Remove `p`'s repository with its `worktrees`.
fn removed(p: &Project, worktrees: &[&Path]) {
    for dir in worktrees {
        git(
            &p.root,
            &["worktree", "remove", "--force", &dir.to_string_lossy()],
        );
        let _ = std::fs::remove_dir_all(dir);
    }
    std::fs::remove_dir_all(&p.root).expect("the test's directory is removed");
}

/// `name` claims I-1 in `p`.
fn claims(p: &Project, name: &str) {
    run(
        p,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName(name.to_owned()),
        },
    );
}

/// The run of `name`, which holds I-1 in its worktree `dir`, ends on its
/// usage limit: ris makes the checkpoint as the stop of a run does,
/// passes the item on, and puts the worktree back on `base`.
fn stops_on_its_limit(p: &Project, name: &str, dir: &Path, base: &str) {
    let limit = RunEnd::UsageLimit {
        resets: None,
        resets_at: None,
    };
    let name = AgentName(name.to_owned());
    crate::cmd::seat::checkpointed(
        p,
        &Actor::Person,
        &Appended::none(),
        &name,
        dir,
        Some(&limit),
    );
    run(
        p,
        &Command::PassOn {
            item: ItemId(1),
            seat: name,
            actor: Actor::Person,
            resets_at: None,
            files: None,
            words: None,
        },
    );
    ris::pass_on::put_back(dir, base).expect("the worktree is put back");
}

/// The checkpoint that stands for I-1 in `p`.
fn standing(p: &Project) -> ris::schema::Checkpoint {
    ris::checkpoint::standing(&p.load().unwrap(), ItemId(1)).expect("a checkpoint stands")
}

/// An item passed on three times. The second seat does not take the
/// first's checkpoint in, so its own keeps it; the third takes both in
/// with the one command, changes the second seat's file and removes one
/// of the first's; its checkpoint, made of a worktree the log says holds
/// the standing one, keeps nothing, and the fourth seat takes that one
/// in alone and holds the work as the third left it. The command run
/// again takes nothing in, another seat's is refused by the core, and
/// nothing is left in git's stash, which the worktrees share.
#[test]
fn a_seat_that_takes_a_checkpoint_in_holds_its_work_and_its_own_checkpoint_keeps_nothing() {
    let (p, base) = project("checkpoint-take");
    let item = ItemId(1);
    let [rook, wren, kite, heron] =
        ["rook", "wren", "kite", "heron"].map(|name| worktree(&p, name, &base));
    let (a, b, c) = (
        "the first seat's work\n",
        "the second seat's work\n",
        "the third seat's work\n",
    );

    claims(&p, "rook");
    write(&rook, "a.txt", a);
    write(&rook, "dropped.txt", "work the third seat removes\n");
    stops_on_its_limit(&p, "rook", &rook, &base);
    let earlier = standing(&p);
    assert_eq!(earlier.keeps, None);

    claims(&p, "wren");
    write(&wren, "b.txt", b);
    stops_on_its_limit(&p, "wren", &wren, &base);
    let later = standing(&p);
    assert_eq!(later.keeps.as_ref(), Some(&earlier.commit));

    claims(&p, "kite");
    assert_eq!(
        own::error(take_into(&p, &seat("rook"), item, &rook)).to_string(),
        CliError::Refused(Refusal::NotTheClaimant {
            item,
            holder: AgentName("kite".to_owned()),
        })
        .to_string()
    );
    assert_eq!(held(&rook, "b.txt"), None);
    let took = take_into(&p, &seat("kite"), item, &kite).expect("kite takes both in");
    assert_eq!(
        took.text,
        format!(
            "I-1: took in checkpoint {}, {}; its work is in your worktree, uncommitted\n  \
             next: carry the work on; the item still lands as one commit of yours",
            ris::git::short(&later.commit.0),
            ris::git::short(&earlier.commit.0)
        )
    );
    assert_eq!(
        took.json,
        serde_json::json!({
            "item": "I-1", "stands": true, "conflicts": [], "left": [],
            "taken": [later.commit.0, earlier.commit.0],
        })
    );
    assert_eq!(held(&kite, "a.txt").as_deref(), Some(a));
    assert_eq!(held(&kite, "b.txt").as_deref(), Some(b));
    assert_eq!(git(&kite, &["rev-parse", "HEAD"]), base);
    let again = take_into(&p, &seat("kite"), item, &kite).expect("the command runs again");
    assert_eq!(
        again.text,
        "I-1: the log says your worktree holds its checkpoint's work already; nothing taken in"
    );
    assert_eq!(again.json["taken"], serde_json::json!([]));

    let edited = "the second seat's work, as the third seat changed it\n";
    write(&kite, "b.txt", edited);
    write(&kite, "c.txt", c);
    std::fs::remove_file(kite.join("dropped.txt")).expect("the third seat removes the file");
    stops_on_its_limit(&p, "kite", &kite, &base);
    let whole = standing(&p);
    assert_eq!(whole.keeps, None);

    claims(&p, "heron");
    let took = take_into(&p, &seat("heron"), item, &heron).expect("heron takes it in");
    assert_eq!(took.json["taken"], serde_json::json!([whole.commit.0]));
    for (file, text) in [("a.txt", a), ("b.txt", edited), ("c.txt", c)] {
        assert_eq!(held(&heron, file).as_deref(), Some(text), "{file}");
    }
    assert_eq!(held(&heron, "dropped.txt"), None);
    assert_eq!(git(&p.root, &["stash", "list"]), "");

    removed(&p, &[&rook, &wren, &kite, &heron]);
}

/// A checkpoint whose work conflicts with the worktree's branch is taken
/// in with its conflicts marked and recorded as taken, and the command
/// says what is left: the files to put right, and the checkpoint it
/// keeps, taken when the command is run again. Over unmerged paths the
/// command is refused, and it writes nothing. With no checkpoint, there
/// is nothing to take, and the person is no seat.
#[test]
fn a_take_that_meets_conflicts_says_so_and_goes_on_when_run_again() {
    let (p, base) = project("checkpoint-take-conflicts");
    let item = ItemId(1);
    let [rook, wren, kite] = ["rook", "wren", "kite"].map(|name| worktree(&p, name, &base));

    claims(&p, "rook");
    assert_eq!(
        take_into(&p, &seat("rook"), item, &rook).unwrap().text,
        "I-1 has no checkpoint: nothing to take in"
    );
    assert_eq!(
        own::refused(take_into(&p, &Actor::Person, item, &rook)),
        "this command is an agent's: set RIS_AGENT=<name>"
    );
    write(&rook, "a.txt", "the first seat's work\n");
    stops_on_its_limit(&p, "rook", &rook, &base);
    let earlier = standing(&p);
    claims(&p, "wren");
    write(&wren, "b.txt", "as the second seat wrote it\n");
    stops_on_its_limit(&p, "wren", &wren, &base);
    let later = standing(&p);

    // kite's branch has the second seat's file already, written another
    // way.
    write(&kite, "b.txt", "as the branch has it\n");
    git(&kite, &["add", "b.txt"]);
    own::as_tests(
        &Project::open_in(&p.root, &kite).unwrap(),
        &["commit", "-q", "-m", "the branch moves"],
    )
    .expect("the commit is made");
    claims(&p, "kite");

    // A merge kite began by hand left unmerged paths: nothing is taken
    // in over them, and nothing is written.
    assert!(ris::git::git(&kite, &["merge", "--squash", &later.commit.0]).is_err());
    let length = || p.read_from(0).unwrap().len();
    let before = length();
    assert_eq!(
        own::refused(take_into(&p, &seat("kite"), item, &kite)),
        "your worktree has unmerged paths, so I-1's checkpoint is not taken in\n  next: put \
         right the paths `git status` shows unmerged, `git add` them, and run `ris checkpoint \
         take I-1` again"
    );
    assert_eq!(length(), before);
    git(&kite, &["reset", "-q", "--hard"]);

    let took = take_into(&p, &seat("kite"), item, &kite).expect("the take ends with conflicts");
    assert_eq!(
        took.text,
        format!(
            "I-1: took in checkpoint {}; its work is in your worktree, uncommitted\n  next: \
             put right b.txt, which git could not merge and left with its conflict markers, \
             then run `ris checkpoint take I-1` again for {}",
            ris::git::short(&later.commit.0),
            ris::git::short(&earlier.commit.0)
        )
    );
    assert_eq!(
        took.json,
        serde_json::json!({
            "item": "I-1", "stands": true, "conflicts": ["b.txt"],
            "taken": [later.commit.0], "left": [earlier.commit.0],
        })
    );
    assert!(held(&kite, "b.txt").unwrap().contains("<<<<<<<"));
    assert_eq!(held(&kite, "a.txt"), None);

    write(&kite, "b.txt", "as the third seat put it right\n");
    let rest = take_into(&p, &seat("kite"), item, &kite).expect("the rest is taken in");
    assert_eq!(
        rest.json,
        serde_json::json!({
            "item": "I-1", "stands": true, "conflicts": [],
            "taken": [earlier.commit.0], "left": [],
        })
    );
    assert_eq!(
        held(&kite, "a.txt").as_deref(),
        Some("the first seat's work\n")
    );
    assert_eq!(
        held(&kite, "b.txt").as_deref(),
        Some("as the third seat put it right\n")
    );
    assert_eq!(git(&p.root, &["stash", "list"]), "");

    removed(&p, &[&rook, &wren, &kite]);
}
