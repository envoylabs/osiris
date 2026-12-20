//! A project built once in a test program and shared by the tests that
//! start from it. Building a project runs git and `ris` several times
//! before a test's first assertion; where the tests of a file each start
//! from the same project, it is built the first time one asks
//! ([`Keyed`]), and each test is given that one directory to read
//! ([`Build::shared`]) or a copy of it made by copying files, with no
//! process ([`Build::copy_to`]).
//!
//! A copy is the same project only where nothing in it names the
//! directory it was built in, and a project in which a file holds that
//! directory's path is not copied ([`Build::copyable`]). Git names it in
//! three places a build may leave, and these are said by name: a
//! worktree, whose `.git` file names its git directory by an absolute
//! path; a repository with worktrees, whose `.git/worktrees` names each
//! worktree by one; and a repository with a remote, whose URL for a
//! repository on the same disk is its path. Any other file that holds
//! the path, as one would where `ris` came to record the project's root,
//! is refused as that file.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::once::Keyed;
use super::{Run, panic_text, ris_command};

/// `git <args>` in `dir`, as a build runs it, with an identity for the
/// commits it makes: what it printed, trimmed. The build fails where git
/// does.
pub fn git(dir: &Path, args: &[&str]) -> String {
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
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// What most builds start with in `dir`: a repository on `main` whose one
/// commit holds a README, and a project made in it by `ris init --local`.
pub fn repository(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("README"), "base\n").unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "base"]);
    person(dir, &["init", "--local"]);
}

/// A project the tests of a file start from: its name, unique in the
/// test program, and what builds it in an empty directory it is given.
pub struct Build {
    pub name: &'static str,
    pub make: fn(&Path),
}

/// Where a build was made, or why it failed: kept, so that every test
/// that asks sees the one outcome and the build is not made again.
type Outcome = Result<PathBuf, String>;

impl Build {
    /// The directory the project was built in, built the first time any
    /// test in this program asks. For a test that only reads it: a test
    /// that writes to it changes what every other test reads.
    pub fn shared(&self) -> PathBuf {
        static BUILT: Keyed<&'static str, Outcome> = Keyed::new();
        BUILT
            .get(&self.name, || self.build())
            .unwrap_or_else(|why| panic!("the build of `{}` failed: {why}", self.name))
    }

    /// A copy of the project at `to`, which is made and must hold nothing:
    /// files copied, with no process, so that what the test writes there
    /// no other test sees. The test fails where the project is not one
    /// that can be copied ([`Build::copyable`]).
    pub fn copy_to(&self, to: &Path) -> PathBuf {
        let built = self.shared();
        if let Err(why) = copyable(&built) {
            panic!("the project `{}` cannot be copied: {why}", self.name);
        }
        copy_tree(&built, to)
            .unwrap_or_else(|e| panic!("copying `{}` to {}: {e}", self.name, to.display()));
        to.to_path_buf()
    }

    /// Whether the project can be copied by its files: why not, where
    /// something in it names the directory it was built in.
    pub fn copyable(&self) -> Result<(), String> {
        copyable(&self.shared())
    }

    /// Build the project in a directory of its own, named in its
    /// canonical form. A build that panics is a failure kept as the
    /// outcome, with what it said.
    fn build(&self) -> Outcome {
        let dir =
            std::env::temp_dir().join(format!("ris-built-{}-{}", self.name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("making {}: {e}", dir.display()))?;
        let dir = fs::canonicalize(&dir).map_err(|e| e.to_string())?;
        // `make` is a function with no state of its own, so a panic in it
        // leaves nothing half-changed but the directory, which is not used.
        catch_unwind(AssertUnwindSafe(|| (self.make)(&dir))).map_err(panic_text)?;
        Ok(dir)
    }
}

/// Why the tree at `dir` cannot be copied by its files, as the module
/// says: the first place in it that names the directory by its path,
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

/// What git keeps at `path` that names a directory by its absolute path,
/// said as a reason; `None` where it keeps nothing of the kind there.
fn names_its_place(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?.file_name()?.to_str()?;
    let at = path.display();
    match (parent, name) {
        (_, ".git") if path.is_file() => {
            Some(format!("{at} is a worktree's, naming its git directory"))
        }
        (".git", "worktrees") => Some(format!("{at} names the repository's worktrees")),
        (".git", "config") => fs::read_to_string(path)
            .ok()
            .filter(|text| text.lines().any(|l| l.trim_start().starts_with("[remote ")))
            .map(|_| format!("{at} names a remote, by its path")),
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
/// it names.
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
