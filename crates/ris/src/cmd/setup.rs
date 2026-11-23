//! Setting a project up: `ris init`, a seat's worktree, the schema, and
//! what the seats would lack to run the checks.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;

use super::git::git;

/// `ris init`: create `.osiris/` in `cwd`, and say what to set next.
pub(crate) fn init(cwd: &Path, local: bool) -> Result<Output, CliError> {
    let p = Project::init(cwd, local)?;
    let text = if local {
        "initialised .osiris with the rules inside it; nothing tracked changed\n  \
         (.osiris/ and CLAUDE.local.md are excluded in .git/info/exclude;\n   \
         CLAUDE.local.md imports .osiris/OSIRIS.md unless it already existed)\n  \
         next: set the denylist and seats in .osiris/config.toml and checks in .osiris/checks.toml,\n        \
         then `ris phase open <goal>`"
    } else {
        "initialised .osiris and wrote OSIRIS.md (the agents' rules)\n  \
         next: point your agents' rules file at OSIRIS.md (for example `@OSIRIS.md` in CLAUDE.md),\n        \
         set the denylist and seats in .osiris/config.toml and checks in .osiris/checks.toml,\n        \
         then `ris phase open <goal>`"
    };
    Ok(Output::of(
        text,
        &schema::Init {
            root: p.root.to_string_lossy().into_owned(),
            local,
        },
    ))
}

/// `ris schema`. The contract is the program's, not a project's: it
/// prints anywhere, for anyone.
pub(crate) fn schema() -> Output {
    Output::of(schema::text().trim_end(), &schema::document())
}

/// `ris worktree <seat>`: make the seat's worktree and say where it is.
pub(crate) fn worktree(p: &Project, seat: &str) -> Result<Output, CliError> {
    let path = make_worktree(p, seat)?;
    Ok(Output::of(
        format!(
            "worktree for {seat} at {}\n  next: cd there and start the agent with RIS_AGENT={seat}",
            path.display()
        ),
        &schema::Worktree {
            seat: seat.to_owned(),
            path: path.to_string_lossy().into_owned(),
        },
    ))
}

/// Create a writing seat's worktree where `worktrees` in the
/// configuration puts it (by default beside the repository), on its own
/// branch, with the rules imported. Its path.
pub(crate) fn make_worktree(p: &Project, seat: &str) -> Result<PathBuf, CliError> {
    if !p.config.agents.contains_key(seat) {
        return Err(CliError::UnknownAgent(seat.to_owned()));
    }
    let path = p.config.worktree_path(&p.root, seat);
    if path.exists() {
        return Err(CliError::Other(format!(
            "{} already exists\n  next: start the agent there, or remove it with `git worktree remove`",
            shown_beside(p, &path)
        )));
    }
    // Inside the main checkout, the worktree would show there as
    // untracked, and the main checkout must be clean to open or close
    // a phase.
    if let Ok(inside) = path.strip_prefix(ris::config::normalize(&p.root)) {
        let pattern = format!("/{}/", inside.to_string_lossy().replace('\\', "/"));
        ris::project::exclude_locally(&p.root, &[&pattern])?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let has_branch = git(
        &p.root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{seat}"),
        ],
    )
    .is_ok();
    let target = path.to_string_lossy().into_owned();
    // A new seat branch starts from the phase's work, not from whatever
    // the main checkout is on.
    let base = ris::status::phase_branch(p, &p.load()?);
    let mut args: Vec<&str> = if has_branch {
        vec!["worktree", "add", "--quiet", &target, seat]
    } else {
        vec!["worktree", "add", "--quiet", "-b", seat, &target]
    };
    if let (false, Some(b)) = (has_branch, base.as_deref()) {
        args.push(b);
    }
    git(&p.root, &args).map_err(|e| CliError::Other(format!("git worktree add: {e}")))?;
    ris::project::exclude_locally(&p.root, &[ris::project::LOCAL_IMPORT_FILE])?;
    let import = path.join(ris::project::LOCAL_IMPORT_FILE);
    if !import.exists() {
        std::fs::write(&import, format!("@{}\n", p.rules_path().display()))?;
    }
    Ok(path)
}

/// What the writing seats would lack to run the project's checks, read
/// from the configuration (`ris::preflight`); empty when the preflight
/// is off. PATH is the person's, which a seat inherits behind the
/// directory of `ris` itself.
pub(crate) fn preflight(p: &Project) -> Vec<ris::preflight::Missing> {
    if !p.config.runner.preflight {
        return Vec::new();
    }
    let path = std::env::var("PATH").ok();
    ris::preflight::check(&p.checks, &p.config.runner, path.as_deref())
}

/// A path beside the repository, shown relative to its parent.
pub(crate) fn shown_beside(p: &Project, path: &Path) -> String {
    ris::config::relative(&p.root, path).display().to_string()
}
