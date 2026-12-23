//! A project of a test's own, against a real store, for a test that
//! calls a command's function. No process runs: the log is changed
//! through the core's commands, as the shell changes it.

use std::path::PathBuf;

use ris::project::{CliError, Project};
use ris::render::Output;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, AgentName};

/// The seat named `name`, as the one who acts.
pub(crate) fn seat(name: &str) -> Actor {
    Actor::Agent(AgentName(name.to_owned()))
}

/// The error of a command the test expects to be refused.
pub(crate) fn error(result: Result<Output, CliError>) -> CliError {
    match result {
        Err(e) => e,
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

/// The words of a command the test expects to be refused in words
/// alone (`CliError::Other`), as a command refuses what the core does
/// not decide.
pub(crate) fn refused(result: Result<Output, CliError>) -> String {
    match error(result) {
        CliError::Other(why) => why,
        other => panic!("expected a refusal in words, got {other:?}"),
    }
}

/// A new project in a directory of the test's own, named in its
/// canonical form. `name` is the test's, and no other test's in this
/// program. Not a git repository: a test that asks git makes it one.
pub(crate) fn project(name: &str) -> Project {
    Project::init(&dir(name), false).expect("the project is made")
}

/// An empty directory of the test's own, named in its canonical form,
/// for a test that makes what is in it. `name` is as for [`project`].
pub(crate) fn dir(name: &str) -> PathBuf {
    scratch::dir(&format!("own-{name}"))
}

/// The directory of a test's own, from the file the library's tests
/// use too, so that both are stated once.
#[path = "../../tests/scratch.rs"]
mod scratch;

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

/// Record `command` in `p`'s log as a write that stands alone, as the
/// shell writes one (`cmd::supervise::record`).
pub(crate) fn run(p: &Project, command: &Command) {
    p.run(&ris::project::Appended::none(), command)
        .expect("the command applies");
}

/// The kind of event no build of ris has and the write that plants one
/// after a command's own, from the file the tests that run `ris` as a
/// process use too, so that both are stated once.
#[path = "../../tests/newer_kind.rs"]
mod newer_kind;

/// Have a newer ris write to `p`'s log right after the next event of
/// `event` that is stored there (`newer_kind::plant_after_next`): what a
/// command meets that writes `event` and then reads or writes again.
pub(crate) fn newer_writes_after(p: &Project, event: &str) {
    newer_kind::plant_after_next(&p.root.join(ris::project::DIR).join("store.sqlite"), event);
}

/// Hold that a command stopped at the event a newer ris wrote
/// ([`newer_writes_after`]) naming `events`, by kind and in order, as
/// what it had appended: how a command stops whose read or write was
/// given what its process had appended. One given an older record fails
/// as a command that has appended nothing does, which is handed to a
/// newer ris and run again from its start; that is a failure here.
pub(crate) fn stopped_having_appended<T>(result: Result<T, CliError>, events: &[&str]) {
    match result {
        Err(CliError::Interrupted { kind, recorded, .. }) => {
            assert_eq!(kind, newer_kind::KIND);
            let kinds: Vec<&str> = recorded
                .iter()
                .map(|named| named.split(' ').next().unwrap_or_default())
                .collect();
            assert_eq!(kinds, events, "{recorded:?}");
        }
        Err(e) => panic!("expected the command to stop naming what it appended, got {e:?}"),
        Ok(_) => panic!("expected the command to stop at the event a newer ris wrote"),
    }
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

/// A repository the machine's git configuration does not reach, from
/// the file the library's tests use too, so that both are stated once.
#[path = "../../tests/git_apart.rs"]
mod apart;

/// Make `p`'s directory a git repository, on `main`, with no commit,
/// which the machine's hooks, template and excludes file do not reach.
pub(crate) fn git_repo(p: &Project) {
    apart::repository(|args| ris::git::git(&p.root, args));
}

/// What [`git_repo`] keeps out, where a test can plant it without the
/// machine's configuration: a new repository takes no file from a
/// template, and a commit runs no hook of the repository's own hooks
/// directory, which is where git looks unless `core.hooksPath` names
/// another, so the path is named and the machine's is not read.
#[test]
fn a_repository_of_a_test_takes_no_template_and_its_commits_run_no_hook() {
    use std::os::unix::fs::PermissionsExt;
    let p = project("own-apart");
    git_repo(&p);
    // The file a template gives a repository for its own excludes.
    assert!(!p.root.join(".git/info/exclude").exists());
    let hook = p.root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(p.root.join("a.txt"), "a\n").unwrap();
    // `commit` fails the test where git refuses the commit.
    commit(&p, &["a.txt"], "a commit a hook would refuse");
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// The machine's excludes file is not read in a repository
/// [`git_repo`] made: the repository's own configuration names one, and
/// git takes the repository's before the machine's. Only the machine's
/// configuration could plant such a file, so what is held is the name.
#[test]
fn a_repository_of_a_test_names_its_own_excludes_file() {
    let p = project("own-apart-excludes");
    git_repo(&p);
    assert_eq!(
        ris::git::git(
            &p.root,
            &["config", "--local", "--get", "core.excludesFile"]
        ),
        Ok(apart::NOWHERE.to_owned())
    );
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// The tests' fixed git identity, from the file the integration tests
/// use too, so that both are stated once.
#[path = "../../tests/git_identity.rs"]
mod identity;

/// Commit `files` in `p`'s worktree, which is its main checkout unless
/// the test opened it in another, with `message`, by the tests' fixed
/// identity, which the command names, and unsigned: the commit's full
/// hash. The repository is one [`git_repo`] made, so the machine's hooks
/// and excludes file do not reach the commit either.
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
