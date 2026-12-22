//! A git repository of a test's own that the git configuration of the
//! machine does not reach, stated once for the tests of the library and
//! those of the program. What a person's configuration can change in a
//! repository a test makes and commits to: the hooks a commit runs
//! (`core.hooksPath`), the hooks and excludes a new repository is given
//! (`init.templateDir`), and the files git ignores
//! (`core.excludesFile`). Who a commit is by is `git_identity.rs`'s.

/// What the repository's own configuration names where the machine's
/// could name a path: the empty device, which holds no hook and
/// excludes nothing.
pub const NOWHERE: &str = "/dev/null";

/// Make the directory `git` runs in a repository on `main`, with no
/// commit, from no template, and with no hooks and no excludes file but
/// its own `.gitignore` in every later command run in it: the
/// repository's own configuration names the empty device for both, and
/// stands before the machine's. `git` runs git with the arguments given
/// in that directory.
pub fn repository(git: impl Fn(&[&str]) -> Result<String, String>) {
    for args in [
        &["init", "-q", "-b", "main", "--template="][..],
        &["config", "core.hooksPath", NOWHERE],
        &["config", "core.excludesFile", NOWHERE],
    ] {
        git(args).unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    }
}
