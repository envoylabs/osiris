//! The program's side of the window's Leap view (`ris ui`): the latest
//! document of the person's latest leap in the open phase
//! (`crate::render::leap::view`), kept current as the log moves by a
//! follower of the log ([`crate::log_follower`]).
//!
//! A leap is costly to read back: its places' code and what ris holds
//! about each are read from a survey of the whole tree at the commit it
//! was drawn at (`crate::leap::read`), and most of what the log records
//! does not change it. So it is read again only when what was read can
//! have changed ([`Shown`]): a leap was drawn, a phase opened or closed,
//! a risk judgement was recorded or a spot check drew its places. Any
//! other change to the log gives the leap as last read, at the new
//! time. What the person has answered at its places is in the log
//! alone, and is read from it for every document.

use std::collections::BTreeMap;

use ris_core::ids::PhaseId;

use crate::colour::{LineColours, Syntaxes};
use crate::log_follower::{Build, Follower};
use crate::progress::followed;
use crate::project::{CliError, Loaded, Project};
use crate::schema;

/// What the page asks the window for to follow the leap, relative to
/// the page's address: the window serves the document at this path with
/// a leading slash.
pub const ASKS: &str = "leap";

followed!(schema::LeapView);

/// What the document shows of what is read from the repository, as far
/// as says whether a leap read back earlier still stands: two logs that
/// give the same would give the same leap read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The open phase; `None` with none open.
    open: Option<PhaseId>,
    /// The leap shown, by the event that drew it.
    leap: Option<u64>,
    /// The event that recorded the open phase's latest risk judgement,
    /// which a place's risk carries.
    judged: Option<u64>,
    /// How many spot checks have drawn places, in every phase: a place
    /// says which drew it.
    picks: usize,
}

/// What the document built from the log `l` shows.
pub fn shown(l: &Loaded) -> Shown {
    let open = l.state.open_phase().map(|p| p.id);
    Shown {
        open,
        leap: crate::leap::latest(l).map(|(_, draw)| draw),
        judged: open
            .and_then(|phase| l.state.risks.get(&phase))
            .and_then(|seqs| seqs.last().copied()),
        picks: l.state.spot_picks.values().map(Vec::len).sum(),
    }
}

/// The document for the work as `l` has it, built at `built_at`: the
/// latest leap of the open phase, read back from the repository with
/// its code coloured by `syntaxes`, or the form that says there is
/// none.
pub fn document(
    p: &Project,
    l: &Loaded,
    built_at: u64,
    syntaxes: &Syntaxes,
) -> Result<schema::LeapView, CliError> {
    Ok(of_read(l, read_back(p, l, syntaxes)?, built_at))
}

/// A leap read back from the repository, with the colours of its code.
type ReadBack = (schema::LeapDrawn, BTreeMap<String, LineColours>);

/// The latest leap of the open phase as `l` has it, read back from the
/// repository with its code coloured by `syntaxes`; none where no leap
/// was drawn in it.
fn read_back(p: &Project, l: &Loaded, syntaxes: &Syntaxes) -> Result<Option<ReadBack>, CliError> {
    crate::leap::latest(l)
        .map(|(phase, draw)| {
            let (leap, survey) = crate::leap::read(p, l, phase, draw)?;
            let colours = crate::leap::colours(&survey, &leap.places, syntaxes);
            Ok((leap, colours))
        })
        .transpose()
}

/// The document built at `built_at` for the leap `read`, read back
/// earlier or just now, with what the log `l` holds of the person's
/// answers at its places.
fn of_read(l: &Loaded, read: Option<ReadBack>, built_at: u64) -> schema::LeapView {
    let open = l.state.open_phase().map(|p| p.id);
    let answers = read
        .as_ref()
        .map_or_else(Vec::new, |(leap, _)| crate::leap::answered(l, leap));
    crate::render::leap::view(open, read, &answers, built_at)
}

/// The document a first build that failed is carried in: no leap, and a
/// line that says none could be read.
fn unread(built_at: u64) -> schema::LeapView {
    schema::LeapView {
        line: "the leap could not be read".to_owned(),
        ..crate::render::leap::view(None, None, &[], built_at)
    }
}

/// Builds the Leap view's document, keeping the leap last read back
/// with what it shows, and reading it back only when that has changed.
pub struct Reader {
    /// The syntax definitions the code is coloured by, loaded once and
    /// read by every build.
    syntaxes: Syntaxes,
    /// What the leap last read back shows, and that leap.
    read: Option<(Shown, Option<ReadBack>)>,
}

impl Reader {
    /// A reader that has read nothing yet.
    pub fn new() -> Self {
        Self {
            syntaxes: Syntaxes::load(),
            read: None,
        }
    }
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Build<schema::LeapView> for Reader {
    fn build(
        self,
        p: &Project,
        l: &std::sync::Arc<Loaded>,
        at: u64,
    ) -> (Self, Result<schema::LeapView, CliError>) {
        let seen = shown(l);
        if let Some((was, read)) = &self.read
            && *was == seen
        {
            let doc = of_read(l, read.clone(), at);
            return (self, Ok(doc));
        }
        match read_back(p, l, &self.syntaxes) {
            Ok(read) => {
                let doc = of_read(l, read.clone(), at);
                let read = Some((seen, read));
                (Self { read, ..self }, Ok(doc))
            }
            Err(e) => (self, Err(e)),
        }
    }
}

/// A follower of the project `p`'s latest leap, which it keeps to
/// itself.
pub fn follower(p: Project) -> Follower<schema::LeapView, Reader> {
    Follower::building(p, Reader::new(), unread)
}

#[cfg(test)]
#[path = "tests/leap_view.rs"]
mod tests;
