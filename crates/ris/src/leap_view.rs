//! The program's side of the window's Leap view (`ris ui`): the latest
//! document of the person's latest leap in the open phase
//! (`crate::render::leap::view`), kept current as the log moves by a
//! follower of the log ([`crate::log_follower`]).
//!
//! A leap is costly to read back: its places' code and what ris holds
//! about each are read from a survey of the whole tree at the commit it
//! was drawn at (`crate::leap::read`), and most of what the log records
//! does not change it. So it is read again only when what the document
//! shows can have changed ([`Shown`]): a leap was drawn, a phase opened
//! or closed, a risk judgement was recorded or a spot check drew its
//! places. Any other change to the log gives the document as last read,
//! at the new time.

use ris_core::ids::PhaseId;

use crate::colour::Syntaxes;
use crate::log_follower::{Build, Follower};
use crate::progress::followed;
use crate::project::{CliError, Loaded, Project};
use crate::schema;

/// What the page asks the window for to follow the leap, relative to
/// the page's address: the window serves the document at this path with
/// a leading slash.
pub const ASKS: &str = "leap";

followed!(schema::LeapView);

/// What the document shows, as far as says whether one read earlier
/// still stands: two logs that give the same would give the same
/// document.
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
    let read = crate::leap::latest(l)
        .map(|(phase, draw)| {
            let (leap, survey) = crate::leap::read(p, l, phase, draw)?;
            let colours = crate::leap::colours(&survey, &leap.places, syntaxes);
            Ok::<_, CliError>((leap, colours))
        })
        .transpose()?;
    let open = l.state.open_phase().map(|p| p.id);
    Ok(crate::render::leap::view(open, read, built_at))
}

/// The document a first build that failed is carried in: no leap, and a
/// line that says none could be read.
fn unread(built_at: u64) -> schema::LeapView {
    schema::LeapView {
        line: "the leap could not be read".to_owned(),
        ..crate::render::leap::view(None, None, built_at)
    }
}

/// Builds the Leap view's document, keeping the last one read with what
/// it shows, and reading the leap back only when that has changed.
pub struct Reader {
    /// The syntax definitions the code is coloured by, loaded once and
    /// read by every build.
    syntaxes: Syntaxes,
    /// What the document last read shows, and that document.
    read: Option<(Shown, schema::LeapView)>,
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
    fn build(self, p: &Project, l: &Loaded, at: u64) -> (Self, Result<schema::LeapView, CliError>) {
        let seen = shown(l);
        if let Some((was, doc)) = &self.read
            && *was == seen
        {
            let doc = schema::LeapView {
                built_at: at,
                ..doc.clone()
            };
            return (self, Ok(doc));
        }
        match document(p, l, at, &self.syntaxes) {
            Ok(doc) => {
                let read = Some((seen, doc.clone()));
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
