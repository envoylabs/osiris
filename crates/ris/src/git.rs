//! Git as ris asks it: one call in a directory, and its answer.

use std::path::Path;

/// Run git with `args` in `dir`: what it printed, as bytes, or its
/// trimmed stderr as the error.
pub fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Run git with `args` in `dir`: its trimmed stdout, or its trimmed
/// stderr as the error.
pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_bytes(dir, args).map(|out| String::from_utf8_lossy(&out).trim().to_owned())
}

/// The full hash of the commit `name` names in the repository at `dir`
/// (a branch, a tag, a hash, or any of them with `^1` and the like
/// after it); an error where it names none.
pub fn commit(dir: &Path, name: &str) -> Result<String, String> {
    git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    )
}

/// The records of what git printed with `-z`: each ended by a NUL, the
/// empty ones left out, and bytes that are not UTF-8 replaced.
pub fn records(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| String::from_utf8_lossy(record).into_owned())
        .collect()
}
