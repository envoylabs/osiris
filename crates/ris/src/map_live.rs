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

use crate::colour::Syntaxes;
use crate::progress::{Followed, Latest, Moment, Reread, STALE, STALE_AFTER};
use crate::project::{CliError, Loaded, Project};
use crate::schema;

impl Followed for schema::MapLive {
    // Not yet in line with the rule on mutation: the trait
    // `crate::progress::Followed`, this code's own, hands out where the
    // document carries its error through `&mut self`. The place changes
    // with that trait.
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
/// open the form that says so. The map's code is coloured by
/// `syntaxes`, which the caller loads once for every document it builds.
pub fn document(
    p: &Project,
    l: &Loaded,
    built_at: u64,
    syntaxes: &Syntaxes,
) -> Result<schema::MapLive, CliError> {
    let Some(open) = l.state.open_phase() else {
        return Ok(no_map(built_at));
    };
    let range = crate::map::range(p, l, Some(open.id))?;
    let map = crate::map::build(p, l, &range, syntaxes)?;
    let merge = merged_at(l, &map.tip);
    Ok(schema::MapLive {
        open: true,
        tip_item: merge.map(|(item, _)| item),
        tip_merged_at: merge.map(|(_, at)| at),
        judged_at: judged_at(l, open.id),
        map: Some(map),
        ..no_map(built_at)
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
    /// When the document last said it had been looked at.
    said: Option<Moment>,
    /// The configuration as last read, which names the main line and
    /// the map's settings; taken in when it changes.
    config: Reread,
    /// The syntax definitions the map's code is coloured by, loaded
    /// once when the follower is made and read by every build.
    syntaxes: Syntaxes,
}

impl Follower {
    /// A follower of the project `p`, which it keeps to itself.
    pub fn new(p: Project) -> Self {
        Self {
            config: Reread::new(&p),
            syntaxes: Syntaxes::load(),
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
    /// The follower as it is after the look, and whether the document
    /// was built. A look that fails, or a build, leaves the document as
    /// it was, naming why, until a look succeeds.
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
    pub fn looked(self, now: Moment) -> (Self, Result<bool, CliError>) {
        let (follower, looked) = self.looked_at(now);
        let said = match &looked {
            Ok(true) => Some(now),
            Ok(false) => {
                follower.latest.succeeded();
                let due = follower.said.is_none_or(|at| now.since(at) >= STALE);
                if due {
                    // Not yet in line with the rule on mutation:
                    // `crate::progress::Latest::amend`, this code's own,
                    // hands the document it keeps to the change through
                    // `&mut`. The place changes with that function.
                    follower.latest.amend(|doc| doc.looked_at = now.wall);
                }
                due.then_some(now).or(follower.said)
            }
            Err(e) => {
                // A first build that fails still leaves a document, with
                // no map, to say why.
                follower.latest.begin(|| no_map(now.wall));
                follower.latest.failed(e.to_string());
                follower.said
            }
        };
        (Self { said, ..follower }, looked)
    }

    /// What is seen is read before the build, so a change that lands
    /// while the map is being built is seen at the next look. A build
    /// that fails is not counted as built: the next look tries again.
    /// A changed configuration is taken in and builds the map again;
    /// one that cannot be read or parsed leaves the last good one.
    fn looked_at(self, now: Moment) -> (Self, Result<bool, CliError>) {
        // Not yet in line with the rule on mutation:
        // `crate::progress::Reread::look`, this code's own, takes itself
        // and the project through `&mut`, and takes a changed
        // configuration into both. The place changes with that function.
        let (mut config, mut p) = (self.config, self.p);
        let changed = config.look(&mut p);
        let follower = Self {
            config,
            p,
            built: self.built.filter(|_| !changed),
            ..self
        };
        let read = match follower.read() {
            Ok(read) => read,
            Err(e) => return (follower, Err(e)),
        };
        let seen = follower.seen(&read.1);
        let follower = Self {
            read: Some(read),
            ..follower
        };
        if follower.built.as_ref() == Some(&seen) {
            return (follower, Ok(false));
        }
        let built = follower
            .p
            .load()
            .and_then(|l| document(&follower.p, &l, now.wall, &follower.syntaxes));
        match built {
            Ok(doc) => {
                follower.latest.set(doc);
                let built = Some(seen);
                (Self { built, ..follower }, Ok(true))
            }
            Err(e) => (follower, Err(e)),
        }
    }

    /// The log's head, and what the log says of the open phase: as last
    /// read while the head has not moved since, and read again when it
    /// has.
    fn read(&self) -> Result<((u64, Hash), Phase), CliError> {
        let head = self.p.head()?;
        match &self.read {
            Some((at, phase)) if *at == head => Ok((head, phase.clone())),
            _ => Ok((head, phase_of(&self.p.load()?))),
        }
    }

    /// What a map built now would show, the log saying `phase` of the
    /// open phase.
    fn seen(&self, phase: &Phase) -> Shown {
        Shown {
            phase: phase.id,
            tip: phase.branch.as_deref().and_then(|b| tip_of(&self.p, b)),
            judged: phase.judged,
        }
    }
}

/// Look at the work when the log changes, and at least every `every`,
/// until `stop` is set. A look that fails is passed over: the document
/// stays as it was, naming why, until a look succeeds. A merge moves
/// the branch's tip before the log records it; the log's change brings
/// the look that sees both.
// Not yet in line with the rule on mutation: `crate::wake::follow`, this
// code's own, is told to stop through an `AtomicBool`, which another
// thread sets. The place changes with that function.
pub fn follow(follower: Follower, every: Duration, stop: &AtomicBool) {
    let paths = crate::wake::paths(&follower.p);
    crate::wake::follow(&paths, every, stop, follower, |follower| {
        follower.looked(Moment::now()).0
    });
}
