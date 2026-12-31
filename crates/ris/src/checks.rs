//! Running checks and reading commits: the shell's side of `done` and
//! `merge`.
//!
//! A check is a shell command run in the project root; it passes on
//! exit status zero. Its combined output, with a header giving the
//! command and the status, is stored as evidence, and the log records
//! the run by evidence id. A commit's message must carry exactly one
//! `Item: I-n` trailer citing the item it merges.

use std::path::{Path, PathBuf};
use std::process::Command;

use ris_core::ids::{EvidenceId, ItemId};

use crate::config::CheckConfig;
use crate::evidence::EvidenceStore;
use crate::git::{git_bytes, short};
use crate::project::CliError;

/// One check's run.
pub struct CheckOutcome {
    pub name: String,
    pub passed: bool,
    pub evidence: EvidenceId,
}

/// Run `check` in `root`, with the variables `env` set beside those of
/// this process, store its output, and say whether it passed.
pub fn run_check(
    root: &Path,
    name: &str,
    check: &CheckConfig,
    env: &[(&str, PathBuf)],
    evidence: &EvidenceStore,
) -> Result<CheckOutcome, CliError> {
    let started = std::time::Instant::now();
    let out = Command::new("sh")
        .arg("-c")
        .arg(&check.command)
        .current_dir(root)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .output()?;
    let header = evidence_header(name, &check.command, out.status.code(), started.elapsed());
    let stderr: &[u8] = if out.stderr.is_empty() {
        &[]
    } else {
        b"\n--- stderr ---\n"
    };
    let blob = [header.as_bytes(), &out.stdout, stderr, &out.stderr].concat();
    let id = evidence.put(&blob)?;
    Ok(CheckOutcome {
        name: name.to_owned(),
        passed: out.status.success(),
        evidence: id,
    })
}

/// The lines a check's evidence opens with: the check, its command, its
/// exit status (`signal` when a signal ended it, so it has none) and
/// how long it ran, in seconds to a tenth, so that a slow check is read
/// from one line.
pub fn evidence_header(
    name: &str,
    command: &str,
    exit: Option<i32>,
    took: std::time::Duration,
) -> String {
    let status = exit.map_or_else(|| "signal".to_owned(), |c| c.to_string());
    format!(
        "check: {name}\ncommand: {command}\nexit: {status}\ntook: {:.1}s\n\n",
        took.as_secs_f64()
    )
}

/// The variables given to a build that the person's process runs on its
/// own, outside any sandbox, in the project at `root`, beside those of
/// the process that runs it: `CARGO_HOME`, a cargo home of the person's
/// runs' own (`crate::status::after_merge_cargo_home`), made fresh first
/// where ris did not make it (`crate::status::after_merge_cargo_mark`).
/// Three runs are the person's: the checks after merges (`ris
/// after-merge`), the closing checks of `ris phase close`, and the
/// `[install]` build of the person's `ris` (`crate::install::stage`),
/// which all take their variables from here, so that none builds a
/// dependency source a seat could have changed in the cargo home the
/// seats share (see `crate::runner::cargo_protected`). The Cargo Book's
/// "Cargo Home" page, read 2026-12-27: "You can alter the location of
/// the Cargo home by setting the `CARGO_HOME` environmental variable".
///
/// The three share the one home, and two of them can run at once: the
/// install build goes before a command of the person's while the
/// supervisor runs the checks after merges. Unchecked: no page of the
/// Cargo Book (the copy rustup installs with the stable toolchain, read
/// 2026-12-28) says whether two runs of cargo may use one home at once.
/// Every seat's build already relies on it, since the seats build at the
/// same time with the home they share, so a home apart for the install
/// build would remove no reliance the project does not already have,
/// and would download and unpack every dependency a second time.
pub fn persons_environment(root: &Path) -> std::io::Result<Vec<(&'static str, PathBuf)>> {
    let home = crate::status::after_merge_cargo_home(root);
    let mark = crate::status::after_merge_cargo_mark(root);
    remove_unmarked(&home, &mark)?;
    std::fs::create_dir_all(&home)?;
    std::fs::write(&mark, "")?;
    Ok(vec![("CARGO_HOME", home)])
}

/// Remove `dir`, a directory the person's checks use, where it is there
/// without `mark`, the file ris writes in it once it has made it, so
/// that it is made again: one made before seats were denied it may hold
/// what a seat planted there (in a worktree, its build cache, which `git
/// clean` keeps as ignored). Whether it was removed.
pub fn remove_unmarked(dir: &Path, mark: &Path) -> std::io::Result<bool> {
    let unmarked = dir.exists() && !mark.exists();
    if unmarked {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(unmarked)
}

/// Run `check` in `dir`, with the variables `env` set beside those of
/// this process, without recording anything: whether it passed, and its
/// combined output.
pub fn run_check_quietly(
    dir: &Path,
    check: &CheckConfig,
    env: &[(&str, PathBuf)],
) -> Result<(bool, String), CliError> {
    let (status, text) = run_sh(dir, &["-c".to_owned(), check.command.clone()], env)?;
    Ok((status.success(), text))
}

/// Run `sh` with `args` in `dir`, with the variables `env` set beside
/// those of this process and no input, recording nothing: how it exited,
/// and what it printed, its standard output and then its standard error.
pub fn run_sh(
    dir: &Path,
    args: &[String],
    env: &[(&str, PathBuf)],
) -> Result<(std::process::ExitStatus, String), CliError> {
    let out = Command::new("sh")
        .args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::null())
        .output()?;
    let text = [
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    ]
    .concat();
    Ok((out.status, text))
}

/// How a command run under a time limit ended.
#[derive(Debug)]
pub enum Limited {
    /// It ended within the limit: how it exited, and its combined
    /// output.
    Finished(std::process::ExitStatus, Vec<u8>),
    /// It ran past the limit and was stopped. `kill_fault` is what went
    /// wrong when stopping its process group, if anything did: with a
    /// fault, what the command started may still be running.
    TimedOut { kill_fault: Option<String> },
}

/// Send KILL to every process in the group `pgid`, with the `kill`
/// system call itself: the `kill` programs differ between systems in
/// how they read a group's negative id, and a program that misreads it
/// can exit zero having signalled something else. `None` when nothing
/// of the group is left running; otherwise why it may be.
pub fn kill_group(pgid: rustix::process::Pid) -> Option<String> {
    fault_of(
        pgid,
        rustix::process::kill_process_group(pgid, rustix::process::Signal::KILL),
    )
}

/// End `child`, which runs in a process group of its own, with everything
/// it started: KILL to its group ([`kill_group`]), so that a process it
/// started, which may hold its pipes open, goes too; then to it, and wait
/// for it, so that it is not left unreaped. What went wrong in killing
/// the group, as [`kill_group`] gives it.
// Mutable by interface: `std::process::Child` is killed and waited on, by `kill` and `wait`, through `&mut self`.
pub fn stop_group(child: &mut std::process::Child) -> Option<String> {
    let fault = kill_group(rustix::process::Pid::from_child(child));
    let _ = child.kill();
    let _ = child.wait();
    fault
}

/// What a failed kill of the group `pgid` means. No such group is not a
/// fault: every process in it has already ended, so nothing is left to
/// stop. Any other error leaves the group possibly running.
fn fault_of(pgid: rustix::process::Pid, sent: rustix::io::Result<()>) -> Option<String> {
    match sent {
        Ok(()) | Err(rustix::io::Errno::SRCH) => None,
        Err(e) => Some(format!("killing process group {pgid} failed: {e}")),
    }
}

/// Run `command` with `sh -c` in `dir`, as [`program_limited`] runs a
/// program.
pub fn run_limited(
    dir: &Path,
    command: &str,
    limit: std::time::Duration,
) -> Result<Limited, CliError> {
    program_limited(dir, "sh", &["-c", command], limit)
}

/// Run `program` with `args` in `dir`, with no input, for at most
/// `limit`. When it runs past the limit it is killed with everything it
/// started (it runs in a process group of its own), and what it printed
/// is dropped.
pub fn program_limited(
    dir: &Path,
    program: &str,
    args: &[&str],
    limit: std::time::Duration,
) -> Result<Limited, CliError> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    // Mutable by interface: `std::process::Child` gives up its pipes, by
    // `take`, and is waited on and killed, by `try_wait`, `kill` and
    // `wait`, through `&mut self`.
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    // Read both pipes as the command runs, so a command that prints a
    // lot does not stall on a full pipe and look like a hang.
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || -> Vec<u8> {
            pipe.map(|p| {
                std::io::BufReader::new(p)
                    .bytes()
                    .map_while(Result::ok)
                    .collect()
            })
            .unwrap_or_default()
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as _));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as _));
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if std::time::Instant::now() >= deadline {
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let Some(status) = status else {
        return Ok(Limited::TimedOut {
            kill_fault: stop_group(&mut child),
        });
    };
    let bytes = [
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ]
    .concat();
    Ok(Limited::Finished(status, bytes))
}

/// `git rev-parse HEAD` in `root`.
pub fn git_head(root: &Path) -> Result<String, CliError> {
    crate::git::head(root)
        .map_err(|_| CliError::Other("git rev-parse HEAD failed; pass --commit <hash>".into()))
}

/// The full message of `commit`.
pub fn commit_message(root: &Path, commit: &str) -> Result<String, CliError> {
    git_bytes(root, &["log", "-1", "--format=%B", commit])
        .map(|out| String::from_utf8_lossy(&out).into_owned())
        .map_err(|_| {
            CliError::Other(format!(
                "git does not know commit {commit}\n  next: commit the work first, with `Item: <id>` as a trailer"
            ))
        })
}

/// The values of the `key` trailers in a commit message, each trimmed.
/// A trailer is a line `Key: value`, as git's own trailers are written.
fn trailers<'m>(message: &'m str, key: &str) -> Vec<&'m str> {
    message
        .lines()
        .filter_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
        .map(str::trim)
        .collect()
}

/// The items cited by `Item:` trailers in a commit message.
pub fn item_trailers(message: &str) -> Vec<Result<ItemId, String>> {
    trailers(message, "Item")
        .into_iter()
        .map(|rest| rest.parse::<ItemId>().map_err(|_| rest.to_owned()))
        .collect()
}

/// The one item a commit message cites: its `Item:` trailers, read as
/// the merge reads them ([`require_trailer`]), are exactly one item id.
/// A message with none, several, or one that is no id cites no item.
pub fn named_item(message: &str) -> Option<ItemId> {
    match item_trailers(message).as_slice() {
        [Ok(item)] => Some(*item),
        _ => None,
    }
}

/// The item `commit`'s message in `dir` cites ([`named_item`]), or
/// `None` where git gives no message.
pub fn item_named_at(dir: &Path, commit: &str) -> Option<ItemId> {
    commit_message(dir, commit)
        .ok()
        .and_then(|message| named_item(&message))
}

/// The item whose work `commit` is: the item the log records as merged
/// at it, or else the item its message cites (`named`, by
/// [`named_item`]), where that item is merged. A message citing an item
/// not merged (a done commit in a seat's worktree) gives no item: its
/// work is not merged work, which is what an item that reworks it must
/// name.
pub fn item_of_commit(
    l: &crate::project::Loaded,
    commit: &str,
    named: Option<ItemId>,
) -> Option<ItemId> {
    use ris_core::primitives::ItemState;
    let merged_at = l
        .state
        .items
        .values()
        .find(|i| matches!(&i.state, ItemState::Merged { commit: c, .. } if c.0 == commit));
    merged_at.map(|i| i.id).or_else(|| {
        named.filter(|i| {
            l.state
                .items
                .get(i)
                .is_some_and(|item| matches!(item.state, ItemState::Merged { .. }))
        })
    })
}

/// Check that `message` cites exactly `item`, and nothing else.
pub fn require_trailer(message: &str, item: ItemId, commit: &str) -> Result<(), CliError> {
    let short = short(commit);
    let trailers = item_trailers(message);
    match trailers.as_slice() {
        [Ok(found)] if *found == item => Ok(()),
        [] => Err(CliError::Other(format!(
            "commit {short} has no `Item:` trailer\n  next: amend or recommit with `Item: {item}` as a trailer"
        ))),
        [Ok(found)] => Err(CliError::Other(format!(
            "commit {short} cites {found}, not {item}\n  next: merge {found}, or recommit with `Item: {item}`"
        ))),
        [Err(bad)] => Err(CliError::Other(format!(
            "commit {short} has an `Item:` trailer that is not an item id ({bad})\n  next: use `Item: {item}`"
        ))),
        _ => Err(CliError::Other(format!(
            "commit {short} cites more than one item; one commit merges one item\n  next: split the commit, or recommit with only `Item: {item}`"
        ))),
    }
}

/// Check that `message` carries exactly one `Agent:` trailer and that
/// it cites `agent`, the seat that did the item. This is how a commit
/// records co-authorship: by the agent's alias, with no address and no
/// model, so the message scan needs no exceptions.
pub fn require_agent_trailer(message: &str, agent: &str, commit: &str) -> Result<(), CliError> {
    let short = short(commit);
    let found = trailers(message, "Agent");
    match found.as_slice() {
        [one] if *one == agent => Ok(()),
        [] => Err(CliError::Other(format!(
            "commit {short} has no `Agent:` trailer\n  next: amend with `Agent: {agent}` beside the `Item:` trailer"
        ))),
        [one] => Err(CliError::Other(format!(
            "commit {short} cites agent {one}, but the item was done by {agent}\n  next: amend with `Agent: {agent}`"
        ))),
        _ => Err(CliError::Other(format!(
            "commit {short} cites more than one agent; one item has one author\n  next: amend with only `Agent: {agent}`"
        ))),
    }
}

#[cfg(test)]
#[path = "tests/checks.rs"]
mod tests;
