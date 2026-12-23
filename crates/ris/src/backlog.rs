//! The program's side of the window's Backlog view (`ris ui`): the
//! latest backlog document (`crate::render::backlog`), kept current as
//! the log moves by a follower of a document built from the log alone
//! ([`crate::log_follower`]).

use crate::log_follower::Follower;
use crate::progress::{Followed, STALE_AFTER};
use crate::project::Project;
use crate::schema;

/// What the page asks the window for to follow the backlog, relative
/// to the page's address: the window serves the document at this path
/// with a leading slash.
pub const ASKS: &str = "backlog";

impl Followed for schema::Backlog {
    fn with_look_error(self, look_error: Option<String>) -> Self {
        Self { look_error, ..self }
    }
}

/// The document a first build that failed is carried in: no items, and
/// a line that says none could be read.
fn unread(built_at: u64) -> schema::Backlog {
    schema::Backlog {
        open: None,
        line: "the items outside the open phase could not be read".to_owned(),
        items: Vec::new(),
        groups: Vec::new(),
        built_at,
        stale_after_seconds: STALE_AFTER.as_secs(),
        look_error: None,
    }
}

/// A follower of the project `p`'s backlog, which it keeps to itself.
/// Its tests are the generic follower's (`crate::log_follower`).
pub fn follower(p: Project) -> Follower<schema::Backlog> {
    Follower::new(p, crate::render::backlog, unread)
}
