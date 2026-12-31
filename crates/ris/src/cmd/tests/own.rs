//! A project of a test's own, against a real store, for a test that
//! calls a command's function. No process runs: the log is changed
//! through the core's commands, as the shell changes it.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::starter_check;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName};

/// The seat named `name`, as the one who acts.
pub(crate) fn seat(name: &str) -> Actor {
    Actor::Agent(AgentName(name.to_owned()))
}

/// What `ris --json show <id>` gives of `id` in `p`, read by the person.
pub(crate) fn shown(p: &Project, id: &str) -> serde_json::Value {
    ris::render::show(
        &p.load().unwrap(),
        id,
        &Actor::Person,
        ris::style::Styling::PLAIN,
    )
    .unwrap()
    .json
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
    writes::init(&dir(name))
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
    with_file(
        p,
        "config.toml",
        &format!("denylist = [\"example client\"]\ndocs_item = false\n{seats}"),
    )
}

#[path = "../../tests/project_writes.rs"]
mod writes;
pub(crate) use writes::{add, add_for, finish, in_phase, open, run, with_file};

/// Reopen with passing build and test checks.
pub(crate) fn with_build_and_test(p: &Project) -> Project {
    with_file(
        p,
        "checks.toml",
        "[checks.build]\ncommand = \"true\"\n\n[checks.test]\ncommand = \"true\"\n",
    )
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
    newer_kind::plant_after_next(
        &p.root
            .join(ris::project::DIR)
            .join(ris::project::STORE_FILE),
        event,
    );
}

/// Hold that a command stopped at the event a newer ris wrote
/// ([`newer_writes_after`]) listing `events`, by kind and in order, as
/// what it had appended: how a command stops whose read or write was
/// given what its process had appended. One given an older record fails
/// as a command that has appended nothing does, which is handed to a
/// newer ris and run again from its start; that is a failure here.
pub(crate) fn stopped_having_appended<T>(result: Result<T, CliError>, events: &[&str]) {
    match result {
        Err(CliError::Interrupted {
            unknown, recorded, ..
        }) => {
            assert_eq!(
                unknown,
                ris_core::unknown::Unknown::Kind(newer_kind::KIND.into())
            );
            let kinds: Vec<&str> = recorded
                .iter()
                .map(|named| named.split(' ').next().unwrap_or_default())
                .collect();
            assert_eq!(kinds, events, "{recorded:?}");
        }
        Err(e) => panic!("expected the command to stop listing what it appended, got {e:?}"),
        Ok(_) => panic!("expected the command to stop at the event a newer ris wrote"),
    }
}

/// A repository the machine's git configuration does not reach, from
/// the file the library's tests use too, so that both are stated once.
#[path = "../../tests/git_apart.rs"]
mod apart;

/// Make `p`'s directory a git repository, on `main`, with no commit,
/// which the machine's hooks, template and excludes file do not reach.
pub(crate) fn git_repo(p: &Project) {
    repository(&p.root);
}

/// Make `dir` a git repository as [`git_repo`] makes a project's, for a
/// test whose repository is there before its project is.
pub(crate) fn repository(dir: &Path) {
    apart::repository(|args| ris::git::git(dir, args));
}

/// What [`git_repo`] keeps out, where a test can plant it without the
/// machine's configuration: a new repository takes no file from a
/// template, and a commit runs no hook of the repository's own hooks
/// directory, which is where git looks unless `core.hooksPath` gives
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
/// [`git_repo`] made: the repository's own configuration gives one, and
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

/// Give the repository of `p` the tests' fixed identity, and have its
/// commits unsigned, for a test whose commits ris makes itself, by the
/// identity git has in the repository, as it makes a checkpoint's.
pub(crate) fn identified(p: &Project) {
    for (key, value) in [
        ("user.name", identity::NAME),
        ("user.email", identity::EMAIL),
        ("commit.gpgsign", "false"),
    ] {
        ris::git::git(&p.root, &["config", key, value])
            .unwrap_or_else(|e| panic!("git config {key}: {e}"));
    }
}

/// Commit `files` in `p`'s worktree, which is its main checkout unless
/// the test opened it in another, with `message`, by the tests' fixed
/// identity, which the command gives, and unsigned: the commit's full
/// hash. The repository is one [`git_repo`] made, so the machine's hooks
/// and excludes file do not reach the commit either.
pub(crate) fn commit(p: &Project, files: &[&str], message: &str) -> String {
    let git = |args: &[&str]| {
        ris::git::git(&p.work, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    };
    git(&[&["add", "--"][..], files].concat());
    as_tests(p, &["commit", "-q", "-m", message]).unwrap_or_else(|e| panic!("git commit: {e}"));
    git(&["rev-parse", "HEAD"])
}

/// Run git with `args` in `p`'s worktree by the tests' fixed identity,
/// and unsigned, for a command that writes a commit: what git prints,
/// or what it said where it failed.
pub(crate) fn as_tests(p: &Project, args: &[&str]) -> Result<String, String> {
    as_tests_in(&p.work, args)
}

/// Run git with `args` in `dir` as [`as_tests`] runs it in a project's
/// worktree.
pub(crate) fn as_tests_in(dir: &Path, args: &[&str]) -> Result<String, String> {
    let (name, email) = (
        format!("user.name={}", identity::NAME),
        format!("user.email={}", identity::EMAIL),
    );
    let fixed = ["-c", &name, "-c", &email, "-c", "commit.gpgsign=false"];
    ris::git::git(dir, &[&fixed[..], args].concat())
}

/// I-<item> claimed by heron, done and merged at `commit`, as the
/// hand-over's work and the merge record it.
pub(crate) fn merged(p: &Project, item: u32, commit: &str) {
    use ris_core::ids::{AgentName, CommitHash, ItemId};
    let heron = AgentName("heron".to_owned());
    let item = ItemId(item);
    run(
        p,
        &Command::Claim {
            item,
            agent: heron.clone(),
        },
    );
    finish(p, item, heron);
    run(
        p,
        &Command::Merge {
            item,
            commit: CommitHash(commit.to_owned()),
            lines: None,
        },
    );
}
