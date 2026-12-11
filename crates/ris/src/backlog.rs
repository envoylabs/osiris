//! The program's side of the window's Backlog view (`ris ui`): the
//! latest backlog document (`crate::render::backlog`), kept current as
//! the log moves.
//!
//! A [`Follower`], on a thread of its own, keeps it as the progress
//! follower keeps its own ([`crate::progress::Latest`]), and the window
//! answers the page's requests with it. The document is built from the
//! log alone, so it is built again only when the log's head has moved,
//! and otherwise once every [`STALE`], so that its age on the page says
//! the window is still following.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ris_core::ids::Hash;

use crate::progress::{Followed, Latest, Moment, STALE, STALE_AFTER};
use crate::project::{CliError, Project};
use crate::schema;

/// What the page asks the window for to follow the backlog, relative
/// to the page's address: the window serves the document at this path
/// with a leading slash.
pub const ASKS: &str = "backlog";

impl Followed for schema::Backlog {
    fn look_error(&mut self) -> &mut Option<String> {
        &mut self.look_error
    }
}

/// The document a first build that failed is carried in: no items, and
/// a line that says none could be read.
fn unread(built_at: u64) -> schema::Backlog {
    schema::Backlog {
        open: None,
        line: "the items outside the open phase could not be read".to_owned(),
        items: Vec::new(),
        groups: Vec::new(),
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// Whether to build the document again: the log's head, `head`, is not
/// the one it was built at, or it was built `age` ago and that is
/// [`STALE`]. The first look always builds it.
pub fn due(built: Option<&(u64, Hash)>, head: &(u64, Hash), age: Duration) -> bool {
    built != Some(head) || age >= STALE
}

/// Keeps the latest backlog document for a window, building it again
/// when the log moves.
pub struct Follower {
    p: Project,
    latest: Latest<schema::Backlog>,
    /// The log's head when the document was last built, and when.
    built: Option<((u64, Hash), Moment)>,
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            p,
            latest: Latest::default(),
            built: None,
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest<schema::Backlog> {
        self.latest.clone()
    }

    /// One look at the log, at `now`: the document is built again when
    /// it is [`due`], its age by the longer of the two clocks' spans
    /// ([`Moment::since`]). Whether it was built. A look that fails
    /// leaves the document as it was, naming why, until a look succeeds.
    ///
    /// The head is read before the build, so a change that lands while
    /// the document is being built is seen at the next look.
    pub fn look(&mut self, now: Moment) -> Result<bool, CliError> {
        let looked = self.look_at(now);
        match &looked {
            Ok(true) => {}
            Ok(false) => self.latest.succeeded(),
            Err(e) => {
                self.latest.begin(|| unread(now.wall));
                self.latest.failed(e.to_string());
            }
        }
        looked
    }

    fn look_at(&mut self, now: Moment) -> Result<bool, CliError> {
        let head = self.p.head()?;
        let age = self
            .built
            .as_ref()
            .map_or(Duration::MAX, |(_, at)| now.since(*at));
        if !due(self.built.as_ref().map(|(h, _)| h), &head, age) {
            return Ok(false);
        }
        let doc = crate::render::backlog(&self.p.load()?, now.wall);
        self.latest.set(doc);
        self.built = Some((head, now));
        Ok(true)
    }
}

/// Look at the log every `every` until `stop` is set. A look that fails
/// is passed over: the document stays as it was, naming why, until a
/// look succeeds.
pub fn follow(mut follower: Follower, every: Duration, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let _ = follower.look(Moment::now());
        std::thread::sleep(every);
    }
}

#[cfg(test)]
#[path = "tests/backlog.rs"]
mod tests;
