//! A document built from the log alone, kept current for a window's
//! view as the log moves: the Backlog view's (`crate::backlog`), the
//! Decisions view's (`crate::decisions`) and the Metrics view's
//! (`crate::metrics_view`).
//!
//! A [`Follower`], on a thread of its own, keeps the latest document as
//! the progress follower keeps its own ([`crate::progress::Latest`]),
//! and the window answers the page's requests with it. Such a document
//! changes only when the log does, so it is built again when the log's
//! head has moved, and otherwise once every [`STALE`], so that its age
//! on the page says the window is still following.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ris_core::ids::Hash;

use crate::progress::{Followed, Latest, Moment, STALE};
use crate::project::{CliError, Loaded, Project};

/// Whether to build the document again: the log's head, `head`, is not
/// the one it was built at, or it was built `age` ago and that is
/// [`STALE`]. The first look always builds it.
pub fn due(built: Option<&(u64, Hash)>, head: &(u64, Hash), age: Duration) -> bool {
    built != Some(head) || age >= STALE
}

/// Keeps the latest document for a window, building it again when the
/// log moves.
pub struct Follower<D> {
    p: Project,
    latest: Latest<D>,
    /// Builds the document from the log at a time, in milliseconds since
    /// the Unix epoch.
    build: fn(&Loaded, u64) -> D,
    /// The document a first build that failed is carried in, at a time.
    unread: fn(u64) -> D,
    /// The log's head when the document was last built, and when.
    built: Option<((u64, Hash), Moment)>,
}

impl<D: Followed> Follower<D> {
    /// A follower of the project `p`, which it keeps to itself, building
    /// each document with `build`, and with `unread` the one a first
    /// build that failed is carried in.
    pub fn new(p: Project, build: fn(&Loaded, u64) -> D, unread: fn(u64) -> D) -> Self {
        Self {
            p,
            latest: Latest::default(),
            build,
            unread,
            built: None,
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest<D> {
        self.latest.clone()
    }

    /// One look at the log, at `now`: the document is built again when
    /// it is [`due`], its age by the longer of the two clocks' spans
    /// ([`Moment::since`]). Whether it was built. A look that fails
    /// leaves the document as it was, naming why, until a look succeeds;
    /// a first look that fails leaves the unread document, naming why.
    ///
    /// The head is read before the build, so a change that lands while
    /// the document is being built is seen at the next look.
    pub fn look(&mut self, now: Moment) -> Result<bool, CliError> {
        let looked = self.look_at(now);
        match &looked {
            Ok(true) => {}
            Ok(false) => self.latest.succeeded(),
            Err(e) => {
                let unread = self.unread;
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
        let doc = (self.build)(&self.p.load()?, now.wall);
        self.latest.set(doc);
        self.built = Some((head, now));
        Ok(true)
    }
}

/// Look at the log when it changes, and at least every `every`, until
/// `stop` is set. A look that fails is passed over: the document stays
/// as it was, naming why, until a look succeeds.
pub fn follow<D: Followed>(follower: Follower<D>, every: Duration, stop: &AtomicBool) {
    let paths = crate::wake::paths(&follower.p);
    crate::wake::follow(&paths, every, stop, follower, |mut follower| {
        let _ = follower.look(Moment::now());
        follower
    });
}

#[cfg(test)]
#[path = "tests/log_follower.rs"]
mod tests;
