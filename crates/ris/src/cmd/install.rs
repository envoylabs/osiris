//! The person's `ris` kept at the last merged build: `ris install`, and
//! the catch-up before each of the person's commands (D-48).

use ris::install::{CaughtUp, InstallConfig, Installed, UnderWork};
use ris::project::{CliError, Project};
use ris::render::Output;
use ris::schema;
use ris_core::ids::Actor;

/// `ris install`: the person's, outside any sandbox (D-48).
pub(crate) fn install(p: &Project, actor: &Actor) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "refused: installing ris is the person's; a seat's ris runs in its sandbox and never writes the person's PATH\n  \
             next: merge the item; the person's next command installs the build"
                .into(),
        ));
    }
    let Some(cfg) = &p.config.install else {
        return Err(CliError::Other(
            "nothing to install: config.toml has no [install]\n  \
             next: add [install] with build, artifact and to (the template shows an example)"
                .into(),
        ));
    };
    let l = p.load()?;
    let Some((item, commit)) = ris::install::last_merged(&l.log) else {
        return Err(CliError::Other(
            "nothing to install: no item has been merged yet\n  next: `ris merge` an item first"
                .into(),
        ));
    };
    let commit = match ris::install::install(&p.root, cfg, &commit, UnderWork::Replace)? {
        Installed::Replaced(full) => full,
        Installed::Waits(..) => unreachable!("an install asked for by name replaces under work"),
    };
    let installed = format!(
        "installed ris from {} ({item}, the last merge) to {}",
        ris::install::short(&commit),
        cfg.to
    );
    let text = match ris::install::installed_under(&ris::install::running_items(&p.root)) {
        Some(line) => format!("{installed}\n{line}"),
        None => installed,
    };
    Ok(Output::of(
        text,
        &schema::Installed {
            item,
            commit: commit.clone(),
            to: cfg.to.clone(),
        },
    ))
}

/// D-48: the person's ris catches up with the last merge before it
/// does anything else. A seat's never does: it runs in a sandbox.
/// `closing` says the command is `ris phase close`, which is refused
/// unless the program running is the installed build, current.
pub(crate) fn catch_up(p: &Project, cfg: &InstallConfig, closing: bool) -> Result<(), CliError> {
    let l = p.load()?;
    match ris::install::catch_up(&p.root, cfg, &l.log) {
        Some(CaughtUp::Installed(line)) => {
            eprintln!("{line}");
            // The program running is older than the one just
            // installed. A close commits to the main line (the
            // closing merge, and the rules file rendered into it
            // from the rules this program holds), so it is made by
            // the build the phase's checks passed, never an older
            // one. Nothing has been touched: running it again is
            // the whole cost.
            if closing {
                return Err(CliError::Other(
                    "refused: this ris was older than the last merge, whose build has only now been installed; \
                     the phase is closed by that build, since the closing merge carries what ris itself renders\n  \
                     next: run `ris phase close` again"
                        .into(),
                ));
            }
        }
        Some(CaughtUp::Failed(warning)) => eprintln!("{warning}"),
        Some(CaughtUp::Waits(line)) => {
            eprintln!("{line}");
            // The installed build is not the last merge's, and a close
            // is made by that build.
            if closing {
                return Err(CliError::Other(
                    "refused: the installed ris is older than the last merge, whose build waits for the work running; \
                     the phase is closed by that build, since the closing merge carries what ris itself renders\n  \
                     next: run `ris phase close` again once the work ends, or `ris install` first"
                        .into(),
                ));
            }
        }
        None => {}
    }
    // The installed build being current says nothing about the
    // program running: another ris (an older one earlier on PATH,
    // one built by hand) would render the rules file from its own
    // rules. A close is made by the installed program itself.
    if closing
        && ris::install::is_installed(&p.root, cfg, std::env::current_exe().ok().as_deref())
            == Some(false)
    {
        return Err(CliError::Other(format!(
            "refused: this ris is not the installed one, and the phase is closed by the installed build, \
             since the closing merge carries what ris itself renders\n  \
             next: run `ris phase close` with the ris at {}",
            cfg.to
        )));
    }
    Ok(())
}
