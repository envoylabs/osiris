//! A document kept current for a window's view as the log moves: those
//! built from the log alone, the Backlog view's (`crate::backlog`), the
//! Decisions view's (`crate::decisions`) and the Metrics view's
//! (`crate::metrics_view`); and the Leap view's (`crate::leap_view`),
//! which the log says when to build and git is read for.
//!
//! A [`Follower`], on a thread of its own, keeps the latest document as
//! the progress follower keeps its own ([`crate::progress::Latest`]),
//! and the window answers the page's requests with it. Such a document
//! changes only when the log does, so it is built again when the log's
//! head has moved, and otherwise once every [`crate::progress::STALE`],
//! so that its age on the page says the window is still following.

use std::sync::Arc;

use ris_core::ids::Hash;

use crate::progress::{Followed, Latest, Looks, Moment, due_at};
use crate::project::{CliError, Loaded, Project};

/// What builds a followed document, each time the log has moved or the
/// document is due: from the project `p` and its log `l`, at `at`, in
/// milliseconds since the Unix epoch. It gives itself back as the build
/// left it, so one that reads more than the log (the Leap view's reads
/// git) can keep what it read for the next build. The log is shared, so
/// a document may hold it to answer from later (`crate::records`).
pub trait Build<D>: Sized {
    fn build(self, p: &Project, l: &Arc<Loaded>, at: u64) -> (Self, Result<D, CliError>);
}

/// A document built from the log alone, by a function of it.
pub type FromLog<D> = fn(&Loaded, u64) -> D;

impl<D> Build<D> for FromLog<D> {
    fn build(self, _: &Project, l: &Arc<Loaded>, at: u64) -> (Self, Result<D, CliError>) {
        let doc = self(l, at);
        (self, Ok(doc))
    }
}

/// Keeps the latest document for a window, building it again when the
/// log moves.
pub struct Follower<D, B = FromLog<D>> {
    p: Project,
    latest: Latest<D>,
    /// Builds the document.
    build: B,
    /// The document a first build that failed is carried in, at a time.
    unread: fn(u64) -> D,
    /// The log's head when the document was last built, and when.
    built: Option<((u64, Hash), Moment)>,
}

impl<D: Followed> Follower<D> {
    /// A follower of the project `p`, which it keeps to itself, building
    /// each document from the log alone with `build`, and with `unread`
    /// the one a first build that failed is carried in.
    pub fn new(p: Project, build: FromLog<D>, unread: fn(u64) -> D) -> Self {
        Self::building(p, build, unread)
    }
}

impl<D: Followed, B: Build<D>> Follower<D, B> {
    /// A follower of the project `p`, which it keeps to itself, building
    /// each document with `build`, and with `unread` the one a first
    /// build that failed is carried in.
    pub fn building(p: Project, build: B, unread: fn(u64) -> D) -> Self {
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
    /// it is due, the log's head being what is seen ([`due_at`]).
    /// Whether it was built. A look that fails
    /// leaves the document as it was, naming why, until a look succeeds;
    /// a first look that fails leaves the unread document, naming why.
    ///
    /// The head is read before the build, so a change that lands while
    /// the document is being built is seen at the next look.
    ///
    /// The follower as it is after the look, with what the look gave.
    pub fn looked(self, now: Moment) -> (Self, Result<bool, CliError>) {
        let read = self.p.head().and_then(|head| {
            let due = due_at(self.built.as_ref(), &head, now);
            Ok((head, due.then(|| self.p.load()).transpose()?))
        });
        match read {
            Ok((head, Some(l))) => self.built_at(head, &Arc::new(l), now),
            Ok((_, None)) => {
                self.latest.succeeded();
                (self, Ok(false))
            }
            Err(e) => self.failed(now, e),
        }
    }

    /// Build the document from the log `l`, read at its head `head`, and
    /// hand it to what the window is given. A build that fails is not
    /// counted as built: the next look tries again.
    fn built_at(
        self,
        head: (u64, Hash),
        l: &Arc<Loaded>,
        now: Moment,
    ) -> (Self, Result<bool, CliError>) {
        let (build, doc) = self.build.build(&self.p, l, now.wall);
        let follower = Self { build, ..self };
        match doc {
            Ok(doc) => {
                follower.latest.set(doc);
                let built = Some((head, now));
                (Self { built, ..follower }, Ok(true))
            }
            Err(e) => follower.failed(now, e),
        }
    }

    /// A look that failed with `e`: the document stays, naming why, and
    /// with none built yet the unread one stands to name it.
    fn failed(self, now: Moment, e: CliError) -> (Self, Result<bool, CliError>) {
        self.latest.begin(|| (self.unread)(now.wall));
        self.latest.failed(e.to_string());
        (self, Err(e))
    }
}

impl<D: Followed, B: Build<D>> Looks for Follower<D, B> {
    fn project(&self) -> &Project {
        &self.p
    }

    fn look(self, now: Moment) -> Self {
        self.looked(now).0
    }
}

#[cfg(test)]
#[path = "tests/log_follower.rs"]
mod tests;
