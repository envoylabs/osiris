//! A project of a test's own, against a real store, for a test that
//! calls a command's function. No process runs: the log is changed
//! through the core's commands, as the shell changes it.

use std::path::PathBuf;

use ris::project::Project;
use ris_core::command::{Command, Tag};

/// A new project in a directory of the test's own, named in its
/// canonical form. `name` is the test's, and no other test's in this
/// program. Not a git repository: a test that asks git makes it one.
pub(crate) fn project(name: &str) -> Project {
    Project::init(&dir(name), false).expect("the project is made")
}

/// An empty directory of the test's own, named in its canonical form,
/// for a test that makes what is in it. `name` is as for [`project`].
pub(crate) fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-own-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's directory is made");
    std::fs::canonicalize(&dir).expect("the directory has a canonical name")
}

/// `p` opened again with `seats`, a configuration's `[agents.<name>]`
/// tables, as its seats in place of those `ris init` writes.
pub(crate) fn seated(p: &Project, seats: &str) -> Project {
    std::fs::write(
        p.root.join(".osiris/config.toml"),
        format!("denylist = [\"example client\"]\ndocs_item = false\n{seats}"),
    )
    .expect("the configuration is written");
    Project::open(&p.root).expect("the project opens")
}

/// Record `command` in `p`'s log, through the project opened for this
/// write alone, as the shell writes (`cmd::supervise::record`): the
/// project's way to append takes it mutably.
pub(crate) fn run(p: &Project, command: &Command) {
    Project::open(&p.root)
        .expect("the project opens")
        .run(command)
        .expect("the command applies");
}

/// `ris phase open <goal>` in `p`.
pub(crate) fn open(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    );
}

/// Make `p`'s directory a git repository, on `main`, with no commit.
pub(crate) fn git_repo(p: &Project) {
    ris::git::git(&p.root, &["init", "-q", "-b", "main"]).expect("git makes the repository");
}

/// The tests' fixed git identity, from the file the integration tests
/// use too, so that both are stated once.
#[path = "../../tests/git_identity.rs"]
mod identity;

/// Commit `files` in `p`'s worktree, which is its main checkout unless
/// the test opened it in another, with `message`, by the tests' fixed
/// identity, which the command names, so that nothing depends on the
/// machine's git configuration: the commit's full hash.
pub(crate) fn commit(p: &Project, files: &[&str], message: &str) -> String {
    let git = |args: &[&str]| {
        ris::git::git(&p.work, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    };
    git(&[&["add", "--"][..], files].concat());
    let (name, email) = (
        format!("user.name={}", identity::NAME),
        format!("user.email={}", identity::EMAIL),
    );
    git(&[
        "-c",
        &name,
        "-c",
        &email,
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "-m",
        message,
    ]);
    git(&["rev-parse", "HEAD"])
}

/// I-<item> claimed by heron, done and merged at `commit`, as the
/// hand-over's work and the merge record it.
pub(crate) fn merged(p: &Project, item: u32, commit: &str) {
    use ris_core::ids::{AgentName, CommitHash, ItemId};
    let heron = AgentName("heron".to_owned());
    let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
    for command in [
        Command::Claim {
            item: ItemId(item),
            agent: heron.clone(),
        },
        Command::Done {
            item: ItemId(item),
            by: heron.clone(),
            evidence: vec![evidence],
        },
        Command::Merge {
            item: ItemId(item),
            commit: CommitHash(commit.to_owned()),
        },
    ] {
        run(p, &command);
    }
}

/// `ris item add <goal>` in `p`, in the open phase.
pub(crate) fn add(p: &Project, goal: &str) {
    add_for(p, goal, Tag::Open);
}

/// `ris item add <goal>` in `p`, tagged as `tag` says.
pub(crate) fn add_for(p: &Project, goal: &str, tag: Tag) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    );
}
