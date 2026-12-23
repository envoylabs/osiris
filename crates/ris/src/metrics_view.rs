//! The program's side of the window's Metrics view (`ris ui`): the
//! latest document of what the work cost and how it went
//! (`crate::render::metrics::view`), kept current as the log moves by a
//! follower of a document built from the log alone
//! ([`crate::log_follower`]).

use crate::log_follower::Follower;
use crate::progress::{Followed, STALE_AFTER};
use crate::project::Project;
use crate::schema;

/// What the page asks the window for to follow the measurements,
/// relative to the page's address: the window serves the document at
/// this path with a leading slash.
pub const ASKS: &str = "metrics";

impl Followed for schema::MetricsView {
    fn with_look_error(self, look_error: Option<String>) -> Self {
        Self { look_error, ..self }
    }
}

/// The document a first build that failed is carried in: no phases,
/// and a line that says none could be read.
fn unread(built_at: u64) -> schema::MetricsView {
    schema::MetricsView {
        line: "the measurements could not be read".to_owned(),
        opens_on: None,
        phases: Vec::new(),
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// A follower of the project `p`'s measurements, which it keeps to
/// itself.
pub fn follower(p: Project) -> Follower<schema::MetricsView> {
    Follower::new(p, crate::render::metrics::view, unread)
}
