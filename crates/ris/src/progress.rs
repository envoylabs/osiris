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
    /// The document carrying `error` as that error.
    fn with_look_error(self, error: Option<String>) -> Self;
}

/// [`Followed`] for each document type named, a struct whose
/// `look_error` field carries the error.
macro_rules! followed {
    ($($doc:ty),+ $(,)?) => {
        $(impl $crate::progress::Followed for $doc {
            fn with_look_error(self, look_error: Option<String>) -> Self {
                Self { look_error, ..self }
            }
        })+
    };
}
pub(crate) use followed;

followed!(schema::Progress);

/// A follower a window runs on a thread of its own ([`follow`]).
pub trait Looks {
    /// The project it follows, whose changes wake it.
    fn project(&self) -> &Project;
    /// The follower as one look at the work, at `now`, leaves it.
    fn look(self, now: Moment) -> Self;
}

/// Look with `follower` now, when the log changes or a run starts, and
/// at least every `every`, until `stop` says to. A look that fails (the
/// store busy past its wait, a file mid-write) is passed over: the
/// document stays as it was, naming why, until a look succeeds. Should
/// the looks stop altogether, the document's age says so on the page.
pub fn follow(follower: impl Looks, every: Duration, stop: impl Fn() -> bool) {
    let paths = crate::wake::paths(follower.project());
    crate::wake::follow(&paths, every, stop, follower, |follower| {
        follower.look(Moment::now())
    });
}

/// The latest document, as JSON: set by the follower, and read by the
/// window each time the page asks. Empty until the first is built.
// Mutable by interface: `wry::WebViewBuilder::with_custom_protocol`
// takes the window's answer to the page as an `Fn` that is `Send` and
// `Sync` (wry 0.57.3, `src/lib.rs`), so what a follower builds on a
// thread of its own reaches that answer only through a lock the two
// threads share.
pub struct Latest<D = schema::Progress>(Arc<Mutex<Kept<D>>>);

impl<D> Clone for Latest<D> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<D> Default for Latest<D> {
    fn default() -> Self {
        // Mutable by interface: `wry::WebViewBuilder::with_custom_protocol`
        // reads, through an `Fn`, what a follower's thread writes
        // ([`Latest`]).
        Self(Arc::new(Mutex::new(Kept::default())))
    }
}

/// The latest document built, the error of the latest look while no
/// look since has succeeded, and the two as the JSON the page is given.
struct Kept<D> {
    doc: Option<D>,
    error: Option<String>,
    json: String,
}

impl<D> Default for Kept<D> {
    fn default() -> Self {
        Self {
            doc: None,
            error: None,
            json: String::new(),
        }
    }
}

impl<D: Followed> Kept<D> {
    /// The document `doc` carrying `error`, and the two as JSON. With no
    /// document, there is no JSON yet.
    fn of(doc: Option<D>, error: Option<String>) -> Self {
        let doc = doc.map(|d| d.with_look_error(error.clone()));
        let json = doc.as_ref().map_or_else(String::new, |d| {
            serde_json::to_string(d).expect("the document serialises")
        });
        Self { doc, error, json }
    }
}

impl<D: Followed> Latest<D> {
    pub fn get(&self) -> String {
        self.kept().json.clone()
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept<D>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Put in place of what is kept what `change` makes of it: the one
    /// place a document the window is handed changes.
    fn change(&self, change: impl FnOnce(Kept<D>) -> Kept<D>) {
        // Mutable by interface: `wry::WebViewBuilder::with_custom_protocol`
        // reads, through an `Fn`, what a follower's thread writes
        // ([`Latest`]), so what is kept is changed behind the lock they
        // share.
        let mut kept = self.kept();
        let was = std::mem::take(&mut *kept);
        *kept = change(was);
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
        self.change(|kept| match kept.doc {
            None => Kept::of(Some(first()), kept.error),
            Some(_) => kept,
        });
    }

    /// A document just built: no look has failed since.
    pub(crate) fn set(&self, doc: D) {
        self.change(|_| Kept::of(Some(doc), None));
    }

    /// A look failed: the document stays, naming why.
    pub(crate) fn failed(&self, error: String) {
        self.change(|kept| Kept::of(kept.doc, Some(error)));
    }

    /// A look succeeded with nothing to build: a failure before it no
    /// longer stands.
    pub(crate) fn succeeded(&self) {
        self.change(|kept| match kept.error {
            Some(_) => Kept::of(kept.doc, None),
            None => kept,
        });
    }

    /// Put in place of the document that stands what `change` makes of
    /// it, and what the page is given with it. Nothing while no document
    /// has been built.
    pub(crate) fn amend(&self, change: impl FnOnce(D) -> D) {
        self.change(|kept| match kept.doc {
            Some(doc) => Kept::of(Some(change(doc)), kept.error),
            None => Kept { doc: None, ..kept },
        });
    }
}

/// What says the work may have moved since the document was built: the
/// log moved, a running seat's output grew, which seats run changed, or
/// the supervisor started or ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// The log's length and head.
    pub log: (u64, Hash),
    /// Each watched seat with the size of its latest run's output.
    pub outputs: Vec<(String, u64)>,
    /// Whether the supervisor is alive: one that ends with no record
    /// moves nothing else here.
    pub supervised: bool,
}

/// The signal now, with the output of the seats in `running`: the log's
/// head, the sizes of their run files and whether the supervisor's lock
/// is owned. Reads no more than those.
pub fn signal(p: &Project, running: &[AgentName]) -> Result<Signal, CliError> {
    let runs = p.runs_dir();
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
        supervised: crate::status::supervisor_alive(p),
    })
}

/// Whether to build a document again: what was seen when it was last
/// built, `last`, differs from what is seen `now`, or it was built `age`
/// ago and that is [`STALE`]. With none built yet, it is due.
pub fn due<S: PartialEq>(last: Option<&S>, now: &S, age: Duration) -> bool {
    last != Some(now) || age >= STALE
}

/// Whether a document is [`due`] at `now`, what is seen being `seen`,
/// where `built` is what was seen when it was last built and when: its
/// age by the longer of the two clocks' spans ([`Moment::since`]).
pub fn due_at<S: PartialEq>(built: Option<&(S, Moment)>, seen: &S, now: Moment) -> bool {
    let age = built.map_or(Duration::MAX, |(_, at)| now.since(*at));
    due(built.map(|(last, _)| last), seen, age)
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
    /// unreadable. What the files now read, the project with them, and
    /// whether that changed what the follower shows.
    pub fn looked(self, p: Project) -> (Self, Project, bool) {
        match ConfigText::read(&p.root) {
            Ok(now) => self.taken(p, now),
            Err(_) => {
                let (reread, news) = self.not_read();
                (reread, p, news)
            }
        }
    }

    /// [`Reread::looked`] with the files' contents given.
    pub fn taken(self, p: Project, now: ConfigText) -> (Self, Project, bool) {
        if self.seen.as_ref() == Some(&now) {
            return (self, p, false);
        }
        let (p, parsed) = p.reconfigured(&now);
        let reread = Self {
            seen: Some(now),
            unreadable: parsed.is_err(),
        };
        (reread, p, true)
    }

    /// [`Reread::looked`] where the files could not be read: the project
    /// keeps what it had, marked unreadable. Whether that is news.
    pub fn not_read(self) -> (Self, bool) {
        let news = self.seen.is_some() || !self.unreadable;
        let reread = Self {
            seen: None,
            unreadable: true,
        };
        (reread, news)
    }
}

/// The document as the work stands, read as `ris summary` reads it,
/// built at `wall` (milliseconds since the Unix epoch), and the seats
/// running.
fn build(p: &Project, wall: u64) -> Result<(schema::Progress, Vec<AgentName>), CliError> {
    let l = p.load()?;
    let r = crate::status::reads(p, &l);
    let doc = crate::render::progress(
        &l,
        &r.running,
        r.seats,
        r.reviewed,
        &r.after_merge,
        &r.supervisor,
        wall,
    );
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
    ///
    /// The follower as it is after the look, with what the look gave.
    pub fn looked(self, now: Moment) -> (Self, Result<Option<schema::Progress>, CliError>) {
        let (follower, looked) = self.looked_at(now);
        match &looked {
            Ok(Some(_)) => {}
            Ok(None) => follower.latest.succeeded(),
            Err(e) => follower.latest.failed(e.to_string()),
        }
        (follower, looked)
    }

    fn looked_at(self, now: Moment) -> (Self, Result<Option<schema::Progress>, CliError>) {
        let Self {
            p,
            latest,
            built,
            running,
            config,
        } = self;
        let (config, p, reconfigured) = match config {
            Some(config) => config.looked(p),
            None => (Reread::new(&p), p, false),
        };
        let follower = Self {
            p,
            latest,
            built,
            running,
            config: Some(config),
        };
        let seen = match signal(&follower.p, &follower.running) {
            Ok(seen) => seen,
            Err(e) => return (follower, Err(e)),
        };
        if !reconfigured && !due_at(follower.built.as_ref(), &seen, now) {
            return (follower, Ok(None));
        }
        let (doc, running) = match build(&follower.p, now.wall) {
            Ok(built) => built,
            Err(e) => return (follower, Err(e)),
        };
        let doc = schema::Progress {
            config_unreadable: follower.config.as_ref().is_some_and(|c| c.unreadable),
            ..doc
        };
        follower.latest.set(doc.clone());
        let follower = Self {
            built: Some((seen, now)),
            running,
            ..follower
        };
        (follower, Ok(Some(doc)))
    }
}

/// Followed by [`follow`]: a running seat's output that grew is seen at
/// the next look on the interval, as no change to it wakes the follower.
impl Looks for Follower {
    fn project(&self) -> &Project {
        &self.p
    }

    fn look(self, now: Moment) -> Self {
        self.looked(now).0
    }
}

#[cfg(test)]
#[path = "tests/progress.rs"]
mod tests;
