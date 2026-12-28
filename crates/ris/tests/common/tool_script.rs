//! A script under `tools/`, one of this repository's tools, run against
//! a stand-in for cargo, so that a test of it builds nothing.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::Run as _;

/// A directory of the test's own, in its canonical form, with a `bin`
/// directory in it for the stand-in cargo.
pub fn tool_scratch(name: &str) -> PathBuf {
    let dir = super::fresh(name);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    dir
}

/// The committed `script` given to `shell` as the tool's declaration
/// gives it, run in `dir` with `args`, with `dir/bin` first on PATH.
pub fn tool_script(shell: &str, script: &str, dir: &Path, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new(shell)
        .arg(script)
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .run()
}
