//! The open phase's map as a document kept current, for a page to draw.
//!
//! A [`Follower`], on a thread of its own, keeps the latest document
//! ([`crate::progress::Latest`]) as the progress follower keeps its
//! own, and a window answers a page's requests with it, so no map is
//! ever built on the thread that answers the page.
//!
//! A map is costly to build (it reads every source file and the phase's
//! diff from git), and most of what happens in a phase does not change
//! it. So it is built again only when what it shows can have changed
//! ([`Shown`]): the phase's branch moved, which is a merge; a risk
//! judgement was recorded, which a map built at the last merge would
//! otherwise never show; or a phase opened or closed. A claim, a
//! message and a seat's output rebuild nothing.
//!
//! Each look reads the log's head, and the log itself only when the
//! head has moved, to learn which phase is open and its latest
//! judgement; and asks git for the commit at the branch's tip, which a
//! merge moves by a ref update that the log records in a separate step.
//! A change to the project's configuration, which names the main line
//! and the map's settings, builds it again too.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ris_core::event::Structure;
use ris_core::ids::{Hash, PhaseId};

use crate::progress::{Followed, Latest, Moment, Reread, STALE, STALE_AFTER};
use crate::project::{CliError, Loaded, Project};
use crate::schema;

impl Followed for schema::MapLive {
    fn look_error(&mut self) -> &mut Option<String> {
        &mut self.look_error
    }
}

/// What a map shows, as far as says whether one built earlier is still
/// the map: two looks that see the same would build the same map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The open phase; `None` with none open.
    pub phase: Option<PhaseId>,
    /// The commit the phase's work is at: the tip of its branch, or of
    /// the checkout for a phase with no branch of its own. `None` with
    /// no phase open, or where git names no commit.
    pub tip: Option<String>,
    /// The event that recorded the phase's latest risk judgement.
    pub judged: Option<u64>,
}

/// What the log says of the open phase, read when the log has moved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Phase {
    id: Option<PhaseId>,
    /// Its branch, whether or not the branch exists.
    branch: Option<String>,
    judged: Option<u64>,
}

/// What the log `l` says of the open phase.
fn phase_of(l: &Loaded) -> Phase {
    let Some(open) = l.state.open_phase() else {
        return Phase::default();
    };
    Phase {
        id: Some(open.id),
        branch: Some(l.phase_branch(open)),
        judged: l
            .state
            .risks
            .get(&open.id)
            .and_then(|seqs| seqs.last().copied()),
    }
}

/// The commit the open phase's work is at, as `crate::map::range` finds
/// it for an open phase: the tip of its branch while the branch exists,
/// and otherwise the checkout's.
fn tip_of(p: &Project, branch: &str) -> Option<String> {
    let commit = |name: &str| {
        let name = format!("{name}^{{commit}}");
        crate::map::git_line(&p.work, &["rev-parse", "--verify", "--quiet", &name]).ok()
    };
    commit(&format!("refs/heads/{branch}")).or_else(|| commit("HEAD"))
}

/// What a page asks the window for to follow the map, relative to the
/// page's address: the window serves the document at this path with a
/// leading slash.
pub const ASKS: &str = "map";

/// The document that holds no map, built at `built_at`: the form for no
/// phase open, and what a first build that failed is carried in.
fn no_map(built_at: u64) -> schema::MapLive {
    schema::MapLive {
        open: false,
        map: None,
        tip_item: None,
        tip_merged_at: None,
        judged_at: None,
        built_at,
        looked_at: built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// The document for the work as `l` has it, built at `built_at`: the
/// open phase's map with what it was computed from, or with no phase
/// open the form that says so.
pub fn document(p: &Project, l: &Loaded, built_at: u64) -> Result<schema::MapLive, CliError> {
    let mut doc = no_map(built_at);
    let Some(open) = l.state.open_phase() else {
        return Ok(doc);
    };
    let range = crate::map::range(p, l, Some(open.id))?;
    let map = crate::map::build(p, l, &range)?;
    let merge = merged_at(l, &map.tip);
    doc.open = true;
    doc.tip_item = merge.map(|(item, _)| item);
    doc.tip_merged_at = merge.map(|(_, at)| at);
    doc.judged_at = judged_at(l, open.id);
    doc.map = Some(map);
    Ok(doc)
}

/// The item whose merge the log records at `commit`, and when it was
/// recorded: the latest, were there two.
fn merged_at(l: &Loaded, commit: &str) -> Option<(ris_core::ids::ItemId, u64)> {
    l.log.iter().rev().find_map(|e| match &e.structure {
        Structure::ItemMerged { item, commit: at } if at.0 == commit => Some((*item, e.at)),
        _ => None,
    })
}

/// When the latest of `phase`'s risk judgements that the map carries was
/// recorded. One whose text has been removed is not on the map
/// (`crate::map::judgements`), and is passed over here.
fn judged_at(l: &Loaded, phase: PhaseId) -> Option<u64> {
    l.state
        .risks
        .get(&phase)?
        .iter()
        .rev()
        .filter(|seq| l.log_text(**seq, "path").is_some() && l.log_text(**seq, "why").is_some())
        .find_map(|seq| l.event(*seq))
        .map(|e| e.at)
}

/// Keeps the latest map document for a window, building it again when
/// what the map shows has changed.
pub struct Follower {
    p: Project,
    latest: Latest<schema::MapLive>,
    /// The log's head when the log was last read, and what it said of
    /// the open phase.
    read: Option<((u64, Hash), Phase)>,
    /// What the document last built shows.
    built: Option<Shown>,
    /// When the document last said it had been looked at.
    said: Option<Moment>,
    /// The configuration as last read, which names the main line and
    /// the map's settings; taken in when it changes.
    config: Reread,
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            config: Reread::new(&p),
            p,
            latest: Latest::default(),
            read: None,
            built: None,
            said: None,
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest<schema::MapLive> {
        self.latest.clone()
    }

    /// One look at the work, at `now`: the document is built again when
    /// what it shows has changed, and the first look always builds it.
    /// Whether it was built. A look that fails, or a build, leaves the
    /// document as it was, naming why, until a look succeeds.
    ///
    /// A look that finds the document still the map says so in it
    /// (`looked_at`), though no oftener than every [`STALE`]: the page
    /// is handed a changed document each time, and has nothing to draw
    /// again for it. A document whose `looked_at` is older than
    /// [`STALE_AFTER`] then says the looks have stopped, or are failing.
    ///
    /// The time since it last said so is the longer of the two clocks'
    /// ([`Moment::since`]), as the page reads the document's age by the
    /// wall clock.
    pub fn look(&mut self, now: Moment) -> Result<bool, CliError> {
        let looked = self.look_at(now);
        match &looked {
            Ok(true) => self.said = Some(now),
            Ok(false) => {
                self.latest.succeeded();
                if self.said.is_none_or(|at| now.since(at) >= STALE) {
                    self.latest.amend(|doc| doc.looked_at = now.wall);
                    self.said = Some(now);
                }
            }
            Err(e) => {
                // A first build that fails still leaves a document, with
                // no map, to say why.
                self.latest.begin(|| no_map(now.wall));
                self.latest.failed(e.to_string());
            }
        }
        looked
    }

    /// What is seen is read before the build, so a change that lands
    /// while the map is being built is seen at the next look. A build
    /// that fails is not counted as built: the next look tries again.
    /// A changed configuration is taken in and builds the map again;
    /// one that cannot be read or parsed leaves the last good one.
    fn look_at(&mut self, now: Moment) -> Result<bool, CliError> {
        if self.config.look(&mut self.p) {
            self.built = None;
        }
        let seen = self.seen()?;
        if self.built.as_ref() == Some(&seen) {
            return Ok(false);
        }
        let doc = document(&self.p, &self.p.load()?, now.wall)?;
        self.latest.set(doc);
        self.built = Some(seen);
        Ok(true)
    }

    /// What a map built now would show. The log is read only when its
    /// head has moved since it was last read.
    fn seen(&mut self) -> Result<Shown, CliError> {
        let head = self.p.head()?;
        if self.read.as_ref().map(|(at, _)| at) != Some(&head) {
            let phase = phase_of(&self.p.load()?);
            self.read = Some((head, phase));
        }
        let phase = self
            .read
            .as_ref()
            .map(|(_, p)| p.clone())
            .unwrap_or_default();
        Ok(Shown {
            phase: phase.id,
            tip: phase.branch.as_deref().and_then(|b| tip_of(&self.p, b)),
            judged: phase.judged,
        })
    }
}

/// Look at the work when the log changes, and at least every `every`,
/// until `stop` is set. A look that fails is passed over: the document
/// stays as it was, naming why, until a look succeeds. A merge moves
/// the branch's tip before the log records it; the log's change brings
/// the look that sees both.
pub fn follow(follower: Follower, every: Duration, stop: &AtomicBool) {
    let paths = crate::wake::paths(&follower.p);
    crate::wake::follow(&paths, every, stop, follower, |mut follower| {
        let _ = follower.look(Moment::now());
        follower
    });
}
