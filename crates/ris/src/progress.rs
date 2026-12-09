//! The program's side of the progress window (`ris progress`): the
//! latest progress document, kept current as the work moves.
//!
//! The window answers the page's requests for data (`ris::follow`) with
//! [`Latest`]. A [`Follower`], on a thread of its own, keeps it current
//! as `ris watch` follows the store: it reads the log's head on an
//! interval, with the size of each running seat's output, and builds
//! the document again when either has moved. The store is read and
//! never written, and in its write-ahead log mode a read holds up no
//! seat's write.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ris_core::ids::{AgentName, Hash};

use crate::project::{CliError, Project};
use crate::schema;

/// How often the follower looks at the store and the seats' output.
pub const EVERY: Duration = Duration::from_millis(1000);

/// The longest a document stands unbuilt while nothing moves, so what
/// it says of time (how long a seat has been quiet, whether it looks
/// stuck, whether a run's process is gone) does not go stale.
pub const STALE: Duration = Duration::from_secs(30);

/// The latest document, as JSON: set by the follower, and read by the
/// window each time the page asks.
#[derive(Clone, Default)]
pub struct Latest(Arc<Mutex<String>>);

impl Latest {
    pub fn get(&self) -> String {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, doc: String) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = doc;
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

/// The document as the work stands, read as `ris summary` reads it, and
/// the seats running.
fn build(p: &Project) -> Result<(schema::Progress, Vec<AgentName>), CliError> {
    let l = p.load()?;
    let r = crate::status::reads(p, &l);
    let doc = crate::render::progress(&l, &r.running, r.seats, r.reviewed);
    Ok((doc, r.running))
}

/// Keeps the latest document for the window, building it again when the
/// work moves.
pub struct Follower {
    p: Project,
    latest: Latest,
    /// What was seen before the document was last built, and when.
    built: Option<(Signal, Instant)>,
    /// The seats running when it was last built, whose output is
    /// watched.
    running: Vec<AgentName>,
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            p,
            latest: Latest::default(),
            built: None,
            running: Vec::new(),
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest {
        self.latest.clone()
    }

    /// One look at the work, at `now`: the document is built again when
    /// it is [`due`], and the first look always builds it. The document
    /// built, or `None` when nothing had moved.
    ///
    /// What is seen is read before the build, so a change that lands
    /// while the document is being built is seen at the next look.
    pub fn look(&mut self, now: Instant) -> Result<Option<schema::Progress>, CliError> {
        let seen = signal(&self.p, &self.running)?;
        if let Some((last, at)) = &self.built
            && !due(last, &seen, now.saturating_duration_since(*at))
        {
            return Ok(None);
        }
        let (doc, running) = build(&self.p)?;
        self.latest
            .set(serde_json::to_string(&doc).expect("the document serialises"));
        self.built = Some((seen, now));
        self.running = running;
        Ok(Some(doc))
    }
}

/// Look at the work every `every` until `stop` is set. A look that
/// fails (the store busy past its wait, a file mid-write) is passed
/// over: the document stays as it was until a look succeeds.
pub fn follow(mut follower: Follower, every: Duration, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let _ = follower.look(Instant::now());
        std::thread::sleep(every);
    }
}

#[cfg(test)]
#[path = "tests/progress.rs"]
mod tests;
