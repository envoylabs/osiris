//! The program's side of the window's Decisions view (`ris ui`): the
//! latest document of the decisions waiting to be taken and of those
//! taken (`crate::render::decisions`),
//! kept current as the log moves by a follower of a document built from
//! the log alone ([`crate::log_follower`]).

use crate::log_follower::Follower;
use crate::progress::{STALE_AFTER, followed};
use crate::project::Project;
use crate::schema;

/// What the page asks the window for to follow the decisions, relative
/// to the page's address: the window serves the document at this path
/// with a leading slash.
pub const ASKS: &str = "decisions";

followed!(schema::Decisions);

/// The document a first build that failed is carried in: no decisions,
/// and a line that says none could be read.
fn unread(built_at: u64) -> schema::Decisions {
    schema::Decisions {
        line: "the decisions could not be read".to_owned(),
        waiting: Vec::new(),
        follow_ups: 0,
        decisions: Vec::new(),
        sent_back: Vec::new(),
        retire_requests: Vec::new(),
        retire_line: String::new(),
        retire_answers: crate::render::retire::ANSWERS.to_owned(),
        phases: Vec::new(),
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// A follower of the project `p`'s decisions, which it keeps to itself.
pub fn follower(p: Project) -> Follower<schema::Decisions> {
    Follower::new(p, crate::render::decisions, unread)
}
