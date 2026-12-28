//! A project built once in a test program and shared by the tests that
//! start from it. Building a project runs git and `ris` several times
//! before a test's first assertion; where the tests of a file each start
//! from the same project, it is built the first time one asks
//! ([`Keyed`]), and each test is given that one directory to read
//! ([`Build::shared`]) or a copy of it made by copying files, with no
//! process ([`Build::copy_to`]).
//!
//! A copy is the same project only where nothing in it gives the path
//! of the directory it was built in, and a project in which a file holds
//! that path is not copied ([`Build::copyable`]). Git gives it in
//! three places a build may leave, and these are said by name: a
//! worktree, whose `.git` file gives its git directory by an absolute
//! path; a repository with worktrees, whose `.git/worktrees` gives each
//! worktree by one; and a repository with a remote, whose URL for a
//! repository on the same disk is its path. Any other file that holds
//! the path, as one would where `ris` came to record the project's root,
//! is refused as that file. Whether a build can be copied is worked out
//! once, when it is made, and kept with it.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::once::Keyed;
use super::{GIT_IDENTITY, Run, panic_text, passed, ris_command, scratch};

/// git in `dir` with [`GIT_IDENTITY`] for the commits it makes, so that
/// nothing depends on the machine's git configuration: the command, for
/// a test that reads how git ended.
pub fn git_command(dir: &Path) -> Command {
    // Mutable by interface: `std::process::Command` takes each change to
    // a command through `&mut self`.
    let mut command = Command::new("git");
    command.current_dir(dir).envs(GIT_IDENTITY);
    command
}

/// `git <args>` in `dir`, as a build or a test runs it ([`git_command`]):
/// what it printed, trimmed. The build or the test fails where git does.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir).args(args).run();
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `ris <args>` in `dir` as the person, as a build runs it, with a home
/// that holds nothing, so that nothing of the machine's reaches the
/// project: what it printed. The build fails where `ris` does.
pub fn person(dir: &Path, args: &[&str]) -> String {
    let out = ris_command(dir, Some("person"))
        .args(args)
        .env("HOME", dir.join("no-home"))
        .run();
    String::from_utf8_lossy(&passed(args, out).stdout).into_owned()
}

/// Where a project keeps its configuration, from its root.
pub const CONFIG_FILE: &str = ".osiris/config.toml";

/// Where a project keeps its checks, from its root.
pub const CHECKS_FILE: &str = ".osiris/checks.toml";

/// A checks file whose one check, `ok`, passes: for a project whose
/// items need a check to cite and nothing of what it runs.
pub const CHECK_OK: &str = "[checks.ok]\ncommand = \"true\"\n";

/// What a test project's configuration says before its own lines: a
/// denylist, as a phase opens only with one, and no docs item, so that
/// the project's items are the test's own.
pub const CONFIG: &str = "denylist = [\"example client\"]\ndocs_item = false\n";

/// Write the configuration of the project at `dir`: [`CONFIG`], then
/// `more`, the seats and the tables the test's project has.
pub fn configure(dir: &Path, more: &str) {
    fs::write(dir.join(CONFIG_FILE), format!("{CONFIG}{more}")).unwrap();
}

/// Give the configuration `ris init` wrote at `dir` what [`CONFIG`]
/// says in place of its empty denylist, and keep the rest of it.
pub fn denylist(dir: &Path) {
    reconfigure(dir, |written| {
        written.replace("denylist = []", CONFIG.trim_end())
    });
}

/// Write the configuration of the project at `dir` again, as `change`
/// makes it from what is written there.
pub fn reconfigure(dir: &Path, change: impl FnOnce(&str) -> String) {
    let config = dir.join(CONFIG_FILE);
    let written = fs::read_to_string(&config).unwrap();
    fs::write(&config, change(&written)).unwrap();
}

/// The trailers the commit of an item's work carries: the item, and the
/// seat whose work it is.
pub fn trailers(item: &str, agent: &str) -> String {
    format!("Item: {item}\nAgent: {agent}")
}

/// Commit what is staged in `dir` as `agent`'s work on `item`, under
/// `summary`, with the item's [`trailers`].
pub fn commit_staged(dir: &Path, summary: &str, item: &str, agent: &str) {
    git(
        dir,
        &["commit", "-q", "-m", summary, "-m", &trailers(item, agent)],
    );
}

/// Commit everything in the tree at `dir` as `agent`'s work on `item`
/// ([`commit_staged`]).
pub fn commit_item(dir: &Path, summary: &str, item: &str, agent: &str) {
    git(dir, &["add", "-A"]);
    commit_staged(dir, summary, item, agent);
}

/// `s` as a TOML string, quoted and escaped as the `toml` crate writes
/// one, for a value a test writes into a project's configuration or its
/// checks file.
pub fn toml_string(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// The one file most builds commit: a README.
pub const README: &[(&str, &str)] = &[("README", "base\n")];

/// How [`repository`] makes the project: `ris init --local`, which
/// changes nothing git tracks, or `ris init`, which writes its rules into
/// the tree.
pub enum Init {
    Local,
    Tracked,
}

/// A repository in `dir` on `main` whose one commit, `base`, holds
/// `files`, each a path under `dir` and its text.
pub fn committed(dir: &Path, files: &[(&str, &str)]) {
    git(dir, &["init", "-q", "-b", "main"]);
    files
        .iter()
        .for_each(|(path, text)| written(dir, path, text));
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "base"]);
}

/// `text` written at `path` under `dir`, with the directories it is in.
pub fn written(dir: &Path, path: &str, text: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// What builds start with in `dir`: a repository whose one commit holds
/// `files` ([`committed`]), and a project made in it as `init` says.
pub fn repository(dir: &Path, files: &[(&str, &str)], init: Init) {
    committed(dir, files);
    match init {
        Init::Local => person(dir, &["init", "--local"]),
        Init::Tracked => person(dir, &["init"]),
    };
}

/// A project the tests of a file start from: its name, unique in the
/// test program, and what builds it in an empty directory it is given.
pub struct Build {
    pub name: &'static str,
    pub make: fn(&Path),
}

/// A project as it was built: the directory, and whether it can be
/// copied by its files ([`copyable`]), worked out once when the build is
/// made, since nothing a test may do to the shared build changes it.
#[derive(Clone)]
struct Built {
    dir: PathBuf,
    copyable: Result<(), String>,
}

/// The build, or why it failed: kept, so that every test that asks sees
/// the one outcome and the build is not made again.
type Outcome = Result<Built, String>;

impl Build {
    /// The directory the project was built in, built the first time any
    /// test in this program asks. For a test that only reads it: a test
    /// that writes to it changes what every other test reads.
    pub fn shared(&self) -> PathBuf {
        self.built().dir
    }

    /// A copy of the project at `to`, which is made and must hold nothing:
    /// files copied, with no process, so that what the test writes there
    /// no other test sees. The test fails where the project is not one
    /// that can be copied ([`Build::copyable`]).
    pub fn copy_to(&self, to: &Path) -> PathBuf {
        let built = self.built();
        if let Err(why) = built.copyable {
            panic!("the project `{}` cannot be copied: {why}", self.name);
        }
        copy_tree(&built.dir, to)
            .unwrap_or_else(|e| panic!("copying `{}` to {}: {e}", self.name, to.display()));
        to.to_path_buf()
    }

    /// Whether the project can be copied by its files: why not, where
    /// something in it gives the path of the directory it was built in.
    pub fn copyable(&self) -> Result<(), String> {
        self.built().copyable
    }

    /// The project as built, built the first time any test in this
    /// program asks.
    fn built(&self) -> Built {
        static BUILT: Keyed<&'static str, Outcome> = Keyed::new();
        BUILT
            .get(&self.name, || self.build())
            .unwrap_or_else(|why| panic!("the build of `{}` failed: {why}", self.name))
    }

    /// Build the project in a directory of its own, named in its
    /// canonical form, and work out whether it can be copied. A build
    /// that panics is a failure kept as the outcome, with what it said.
    fn build(&self) -> Outcome {
        // `make` is a function with no state of its own, so a panic in it
        // leaves nothing half-changed but the directory, which is not used.
        let dir = catch_unwind(AssertUnwindSafe(|| {
            let dir = scratch(&format!("built-{}", self.name));
            (self.make)(&dir);
            dir
        }))
        .map_err(panic_text)?;
        Ok(Built {
            copyable: copyable(&dir),
            dir,
        })
    }
}

/// Why the tree at `dir` cannot be copied by its files, as the module
/// says: the first place in it that gives the directory by its path,
/// said as git's where it is one of git's.
fn copyable(dir: &Path) -> Result<(), String> {
    entries(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .iter()
        .find_map(|path| names_its_place(path).or_else(|| holds_the_path(path, dir)))
        .map_or(Ok(()), Err)
}

/// Whether the file at `path`, or the link, holds the path of `dir` as
/// bytes, said as a reason; `None` where it does not, and for a
/// directory.
fn holds_the_path(path: &Path, dir: &Path) -> Option<String> {
    let kind = fs::symlink_metadata(path).ok()?.file_type();
    let held = if kind.is_symlink() {
        fs::read_link(path)
            .ok()?
            .into_os_string()
            .into_encoded_bytes()
    } else if kind.is_file() {
        fs::read(path).ok()?
    } else {
        return None;
    };
    let needle = dir.as_os_str().as_encoded_bytes();
    held.windows(needle.len())
        .any(|w| w == needle)
        .then(|| format!("{} holds the path it was built in", path.display()))
}

/// What git keeps at `path` that gives a directory by its absolute path,
/// said as a reason; `None` where it keeps nothing of the kind there.
fn names_its_place(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?.file_name()?.to_str()?;
    let at = path.display();
    match (parent, name) {
        (_, ".git") if path.is_file() => {
            Some(format!("{at} is a worktree's, giving its git directory"))
        }
        (".git", "worktrees") => Some(format!("{at} lists the repository's worktrees")),
        (".git", "config") => fs::read_to_string(path)
            .ok()
            .filter(|text| text.lines().any(|l| l.trim_start().starts_with("[remote ")))
            .map(|_| format!("{at} gives a remote, by its path")),
        _ => None,
    }
}

/// Every file, directory and link under `dir`, at any depth.
fn entries(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    fs::read_dir(dir)?
        .map(|entry| {
            let entry = entry?;
            let path = entry.path();
            let below = if entry.file_type()?.is_dir() {
                entries(&path)?
            } else {
                Vec::new()
            };
            Ok(std::iter::once(path).chain(below).collect::<Vec<_>>())
        })
        .collect::<std::io::Result<Vec<_>>>()
        .map(|nested| nested.into_iter().flatten().collect())
}

/// Copy the tree at `from` to `to`, making `to`: each directory made,
/// each file copied with its permissions, each link made again to what
/// it points at.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    fs::read_dir(from)?.try_for_each(|entry| {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&source, &target)
        } else if kind.is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(&source)?, &target)
        } else {
            fs::copy(&source, &target).map(|_| ())
        }
    })
}
