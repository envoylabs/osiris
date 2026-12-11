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

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ris_core::event::Structure;
use ris_core::ids::{Hash, PhaseId};

use crate::progress::{Followed, Latest};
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

/// The document for the work as `l` has it, built at `built_at`: the
/// open phase's map with what it was computed from, or with no phase
/// open the form that says so.
pub fn document(p: &Project, l: &Loaded, built_at: u64) -> Result<schema::MapLive, CliError> {
    let Some(open) = l.state.open_phase() else {
        return Ok(schema::MapLive {
            open: false,
            map: None,
            tip_item: None,
            tip_merged_at: None,
            judged_at: None,
            built_at,
            look_error: None,
        });
    };
    let range = crate::map::range(p, l, Some(open.id))?;
    let map = crate::map::build(p, l, &range)?;
    let merge = merged_at(l, &map.tip);
    Ok(schema::MapLive {
        open: true,
        tip_item: merge.map(|(item, _)| item),
        tip_merged_at: merge.map(|(_, at)| at),
        judged_at: judged_at(l, open.id),
        map: Some(map),
        built_at,
        look_error: None,
    })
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
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            p,
            latest: Latest::default(),
            read: None,
            built: None,
        }
    }

    /// What the window hands the page: the latest document.
    pub fn latest(&self) -> Latest<schema::MapLive> {
        self.latest.clone()
    }

    /// One look at the work: the document is built again when what it
    /// shows has changed, and the first look always builds it. Whether
    /// it was built. A look that fails, or a build, leaves the document
    /// as it was, naming why, until a look succeeds.
    pub fn look(&mut self) -> Result<bool, CliError> {
        let looked = self.look_at();
        match &looked {
            Ok(true) => {}
            Ok(false) => self.latest.succeeded(),
            Err(e) => self.latest.failed(e.to_string()),
        }
        looked
    }

    /// What is seen is read before the build, so a change that lands
    /// while the map is being built is seen at the next look. A build
    /// that fails is not counted as built: the next look tries again.
    fn look_at(&mut self) -> Result<bool, CliError> {
        let seen = self.seen()?;
        if self.built.as_ref() == Some(&seen) {
            return Ok(false);
        }
        let doc = document(&self.p, &self.p.load()?, crate::project::now_millis())?;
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

/// Look at the work every `every` until `stop` is set. A look that
/// fails is passed over: the document stays as it was, naming why,
/// until a look succeeds.
pub fn follow(mut follower: Follower, every: Duration, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let _ = follower.look();
        std::thread::sleep(every);
    }
}
