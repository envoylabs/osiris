//! `ris done` and `ris merge` as a seat runs them: the command starts
//! the work apart from itself, or joins the work already running for
//! the item, waits for it, and prints what it printed with its exit code
//! (`ris::work`, D-229).

use std::io::Write;

use ris::project::{CliError, Loaded, Project};
use ris::render::Output;
use ris::schema;
use ris::work::{self, Kind, Stands};
use ris_core::ids::{Actor, ItemId};
use ris_core::primitives::ItemState;

/// Run the work of `kind` on `item` apart from this command, or join it
/// where it runs, and end as it ended. A merge asked for again once it
/// has landed, with none running, gives the merge the log records.
pub(crate) fn apart(
    p: &Project,
    actor: &Actor,
    item: ItemId,
    kind: Kind,
) -> Result<Output, CliError> {
    let dir = work::dir(&p.root, item, kind);
    if kind == Kind::Merge && work::stands(&dir) != Stands::Running {
        let l = p.load()?;
        if let Some(out) = landed(&l, item) {
            return Ok(out);
        }
        // A merge is not started by a seat paused at its commit; one
        // already running is joined, and lands.
        if let Actor::Agent(seat) = actor {
            ris_core::command::merge_may_start(&l.state, seat, item).map_err(CliError::Refused)?;
        }
    }
    let seat = match actor {
        Actor::Agent(name) => name.0.clone(),
        Actor::Person => ris::project::PERSON.to_owned(),
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    work::start(&dir, &std::env::current_dir()?, &seat, &args)?;
    match work::wait(&dir, err_as_it_comes)? {
        Some(code) => relay(&dir, code),
        None => {
            replay(&dir);
            Err(died(item, kind))
        }
    }
}

/// Print a piece of the work's error output as the work prints it.
fn err_as_it_comes(fresh: &[u8]) {
    // A reader that has gone takes nothing more; the work goes on.
    let _ = std::io::stderr()
        .write_all(fresh)
        .and_then(|()| std::io::stderr().flush());
}

/// The merge of `item` the log records, as `ris merge` prints one, when
/// the item is merged.
fn landed(l: &Loaded, item: ItemId) -> Option<Output> {
    let Some(ItemState::Merged { commit, .. }) = l.state.items.get(&item).map(|i| &i.state) else {
        return None;
    };
    let commit = commit.0.clone();
    Some(Output::of(
        format!("{item} merged at {commit}"),
        &schema::Merged { item, commit },
    ))
}

/// The work's end when its worker left no exit code. Its process ended
/// before it recorded one, by `ris down`, a kill, a failure to start or
/// a panic; which of these is not known here, so none is named, and what
/// it printed, printed before this, is where its cause shows.
fn died(item: ItemId, kind: Kind) -> CliError {
    let command = kind.word();
    CliError::Other(format!(
        "the work of `ris {command} {item}` ended without an outcome: its process ended before \
         it recorded one; what it printed, if anything, is above\n  next: run `ris {command} \
         {item}` again once what stopped it is dealt with"
    ))
}

/// Print what the work in `dir` printed to its standard output, and exit
/// with its code; its error output was printed as it came.
fn relay(dir: &std::path::Path, code: u8) -> ! {
    replay(dir);
    std::process::exit(i32::from(code))
}

/// Print what the work in `dir` printed to its standard output, as it
/// printed it.
fn replay(dir: &std::path::Path) {
    // A reader that has gone takes nothing more; the outcome stands.
    let _ = std::io::stdout()
        .write_all(&work::printed(dir))
        .and_then(|()| std::io::stdout().flush());
}
