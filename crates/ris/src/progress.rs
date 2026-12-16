//! The program's side of the window's Progress view (`ris ui`): the
//! latest progress document, kept current as the work moves.
//!
//! The window answers the page's requests for data (`ris::follow`) with
//! [`Latest`]. A [`Follower`], on a thread of its own, keeps it current
//! as `ris watch` follows the store: it reads the log's head on an
//! interval, with the size of each running seat's output, and builds
//! the document again when either has moved. The store is read and
//! never written, and in its write-ahead log mode a read holds up no
//! seat's write.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ris_core::ids::{AgentName, Hash};

use crate::project::{CliError, ConfigText, Project};
use crate::schema;

/// How often the follower looks at the store and the seats' output.
pub const EVERY: Duration = Duration::from_millis(1000);

/// What the progress page asks the window for, relative to the page's
/// address: the window serves the document at this path with a leading
/// slash.
pub const ASKS: &str = "progress";

/// The longest a document stands unbuilt while nothing moves, so what
/// it says of time (how long a seat has been quiet, whether it looks
/// stuck, whether a run's process is gone) does not go stale.
pub const STALE: Duration = Duration::from_secs(30);

/// How old a document may be before the page says it is stale: twice
/// [`STALE`], which a follower that is still looking never reaches, so
/// a document this old says the follower has stopped.
pub const STALE_AFTER: Duration = Duration::from_secs(2 * STALE.as_secs());

/// A document a follower keeps for a page: it carries, beside what it
/// says, why the follower's latest look failed.
pub trait Followed: serde::Serialize {
    /// Where the document carries that error.
    fn look_error(&mut self) -> &mut Option<String>;
}

impl Followed for schema::Progress {
    fn look_error(&mut self) -> &mut Option<String> {
        &mut self.look_error
    }
}

/// The latest document, as JSON: set by the follower, and read by the
/// window each time the page asks. Empty until the first is built.
pub struct Latest<D = schema::Progress>(Arc<Mutex<Kept<D>>>);

impl<D> Clone for Latest<D> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<D> Default for Latest<D> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Kept {
            doc: None,
            error: None,
            json: String::new(),
        })))
    }
}

/// The latest document built, the error of the latest look while no
/// look since has succeeded, and the two as the JSON the page is given.
struct Kept<D> {
    doc: Option<D>,
    error: Option<String>,
    json: String,
}

impl<D: Followed> Kept<D> {
    /// The JSON again, from the document and the error as they are now.
    fn write(&mut self) {
        if let Some(doc) = &mut self.doc {
            doc.look_error().clone_from(&self.error);
            self.json = serde_json::to_string(doc).expect("the document serialises");
        }
    }
}

impl<D: Followed> Latest<D> {
    pub fn get(&self) -> String {
        self.kept().json.clone()
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept<D>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The document that stands, as it was built; `None` until one is.
    pub fn document(&self) -> Option<D>
    where
        D: Clone,
    {
        self.kept().doc.clone()
    }

    /// With no document built yet, `first` stands as one, so a failure
    /// has a document to be carried in.
    pub(crate) fn begin(&self, first: impl FnOnce() -> D) {
        let mut kept = self.kept();
        if kept.doc.is_none() {
            kept.doc = Some(first());
            kept.write();
        }
    }

    /// A document just built: no look has failed since.
    pub(crate) fn set(&self, doc: D) {
        let mut kept = self.kept();
        kept.doc = Some(doc);
        kept.error = None;
        kept.write();
    }

    /// A look failed: the document stays, naming why.
    pub(crate) fn failed(&self, error: String) {
        let mut kept = self.kept();
        kept.error = Some(error);
        kept.write();
    }

    /// A look succeeded with nothing to build: a failure before it no
    /// longer stands.
    pub(crate) fn succeeded(&self) {
        let mut kept = self.kept();
        if kept.error.take().is_some() {
            kept.write();
        }
    }

    /// Change the document that stands, with `change`, and what the page
    /// is given with it. Nothing while no document has been built.
    pub(crate) fn amend(&self, change: impl FnOnce(&mut D)) {
        let mut kept = self.kept();
        if let Some(doc) = &mut kept.doc {
            change(doc);
            kept.write();
        }
    }
}

/// What says the work may have moved since the document was built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// The log's length and head.
    pub log: (u64, Hash),
    /// Each watched seat with the size of its latest run's output.
    pub outputs: Vec<(String, u64)>,
}

/// The signal now, with the output of the seats in `running`: the log's
/// head and the sizes of their run files. Reads no more than those.
pub fn signal(p: &Project, running: &[AgentName]) -> Result<Signal, CliError> {
    let runs = p.root.join(crate::project::DIR).join("runs");
    let outputs = running
        .iter()
        .map(|seat| {
            let size = crate::runner::latest_run(&runs, &seat.0)
                .and_then(|file| std::fs::metadata(file).ok())
                .map_or(0, |m| m.len());
            (seat.0.clone(), size)
        })
        .collect();
    Ok(Signal {
        log: p.head()?,
        outputs,
    })
}

/// Whether to build the document again: what was seen when it was last
/// built differs from what is seen now (the log moved, a running seat's
/// output grew, or which seats run changed), or it was built `age` ago
/// and that is [`STALE`].
pub fn due(last: &Signal, now: &Signal, age: Duration) -> bool {
    last != now || age >= STALE
}

/// A moment by two clocks: the monotonic one the follower times its
/// looks by, and the wall clock (`wall`, milliseconds since the Unix
/// epoch) that a document's `built_at` is read from and the page ages
/// the document by.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub mono: Instant,
    pub wall: u64,
}

impl Moment {
    /// Now, by both clocks.
    pub fn now() -> Self {
        Self {
            mono: Instant::now(),
            wall: crate::project::now_millis(),
        }
    }

    /// How long after `earlier` this is: the longer of the two clocks'
    /// spans, neither less than nothing. The page ages a document by the
    /// wall clock, which runs ahead of the monotonic one when it is set
    /// forward, and on a system whose monotonic clock does not count time
    /// asleep, across a sleep; a document is as old as either says.
    pub fn since(self, earlier: Moment) -> Duration {
        let mono = self.mono.saturating_duration_since(earlier.mono);
        let wall = Duration::from_millis(self.wall.saturating_sub(earlier.wall));
        mono.max(wall)
    }
}

impl std::ops::Add<Duration> for Moment {
    type Output = Moment;

    /// `span` later by both clocks.
    fn add(self, span: Duration) -> Moment {
        Moment {
            mono: self.mono + span,
            wall: self.wall + span.as_millis() as u64,
        }
    }
}

/// What a follower last read of the project's configuration and checks
/// file, so that it takes in a change to either without being made
/// again, and whether that read parsed.
pub struct Reread {
    /// The files' contents as last read; `None` where they could not be
    /// read as text.
    seen: Option<ConfigText>,
    /// The files as last read could not be read or do not parse, and
    /// the project keeps the configuration it had before.
    pub unreadable: bool,
}

impl Reread {
    /// What `p` was opened with, as the files now read.
    pub fn new(p: &Project) -> Self {
        let seen = ConfigText::read(&p.root).ok();
        Self {
            unreadable: seen.is_none(),
            seen,
        }
    }

    /// Read the files again, and where their contents have changed
    /// since the last read, take them into `p`, or, where they cannot be
    /// read as text or do not parse, leave `p` as it was and mark them
    /// unreadable. Whether that changed what the follower shows.
    pub fn look(&mut self, p: &mut Project) -> bool {
        match ConfigText::read(&p.root) {
            Ok(now) => self.take(p, now),
            Err(_) => self.not_read(),
        }
    }

    /// [`Reread::look`] with the files' contents given.
    pub fn take(&mut self, p: &mut Project, now: ConfigText) -> bool {
        if self.seen.as_ref() == Some(&now) {
            return false;
        }
        self.unreadable = p.reconfigure(&now).is_err();
        self.seen = Some(now);
        true
    }

    /// [`Reread::look`] where the files could not be read: the project
    /// keeps what it had, marked unreadable. Whether that is news.
    pub fn not_read(&mut self) -> bool {
        let news = self.seen.is_some() || !self.unreadable;
        self.seen = None;
        self.unreadable = true;
        news
    }
}

/// The document as the work stands, read as `ris summary` reads it,
/// built at `wall` (milliseconds since the Unix epoch), and the seats
/// running.
fn build(p: &Project, wall: u64) -> Result<(schema::Progress, Vec<AgentName>), CliError> {
    let l = p.load()?;
    let r = crate::status::reads(p, &l);
    let doc = crate::render::progress(&l, &r.running, r.seats, r.reviewed, wall);
    Ok((doc, r.running))
}

/// Keeps the latest document for the window, building it again when the
/// work moves.
pub struct Follower {
    p: Project,
    latest: Latest,
    /// What was seen before the document was last built, and when.
    built: Option<(Signal, Moment)>,
    /// The seats running when it was last built, whose output is
    /// watched.
    running: Vec<AgentName>,
    /// The configuration as last read; `None` until the first look.
    config: Option<Reread>,
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            p,
            latest: Latest::default(),
            built: None,
            running: Vec::new(),
            config: None,
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest {
        self.latest.clone()
    }

    /// One look at the work, at `now`: the document is built again when
    /// it is [`due`], its age by the longer of the two clocks' spans
    /// ([`Moment::since`]), and the first look always builds it. The
    /// document built, or `None` when nothing had moved. A look that
    /// fails leaves the document as it was, naming why, until a look
    /// succeeds.
    ///
    /// What is seen is read before the build, so a change that lands
    /// while the document is being built is seen at the next look.
    pub fn look(&mut self, now: Moment) -> Result<Option<schema::Progress>, CliError> {
        let looked = self.look_at(now);
        match &looked {
            Ok(Some(_)) => {}
            Ok(None) => self.latest.succeeded(),
            Err(e) => self.latest.failed(e.to_string()),
        }
        looked
    }

    fn look_at(&mut self, now: Moment) -> Result<Option<schema::Progress>, CliError> {
        let reconfigured = match &mut self.config {
            Some(config) => config.look(&mut self.p),
            None => {
                self.config = Some(Reread::new(&self.p));
                false
            }
        };
        let seen = signal(&self.p, &self.running)?;
        if let Some((last, at)) = &self.built
            && !reconfigured
            && !due(last, &seen, now.since(*at))
        {
            return Ok(None);
        }
        let (mut doc, running) = build(&self.p, now.wall)?;
        doc.config_unreadable = self.config.as_ref().is_some_and(|c| c.unreadable);
        self.latest.set(doc.clone());
        self.built = Some((seen, now));
        self.running = running;
        Ok(Some(doc))
    }
}

/// Look at the work when the log changes or a run starts, and at least
/// every `every`, which is when a running seat's output that grew is
/// seen, until `stop` is set. A look that fails (the
/// store busy past its wait, a file mid-write) is passed over: the
/// document stays as it was, naming why, until a look succeeds. Should
/// the looks stop altogether, the document's age says so on the page.
pub fn follow(follower: Follower, every: Duration, stop: &AtomicBool) {
    let paths = crate::wake::paths(&follower.p);
    crate::wake::follow(&paths, every, stop, follower, |mut follower| {
        let _ = follower.look(Moment::now());
        follower
    });
}

#[cfg(test)]
#[path = "tests/progress.rs"]
mod tests;
