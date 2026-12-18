//! What ris says of a phase's push it recorded.

use ris_core::primitives::PushSource;

use crate::schema::PushRecorded;
use crate::status::ago;

/// One line: the phase, how long after its close its work was pushed,
/// and how that was learned.
pub fn recorded(r: &PushRecorded) -> String {
    let when = match r.after_close_ms {
        Some(ms) => format!("{} after its close", ago(ms / 1000)),
        None => "before its close was recorded".to_owned(),
    };
    let to = r
        .branch
        .as_deref()
        .map(|b| format!(" to {}", b.strip_prefix("refs/remotes/").unwrap_or(b)))
        .unwrap_or_default();
    let how = match r.source {
        PushSource::Pushed => "pushed from this checkout",
        PushSource::Fetched => "seen by a fetch",
        PushSource::FirstSeen => {
            "recorded by an earlier ris when it first saw the work there, as the reflog no longer showed when it arrived"
        }
        PushSource::ByHand => "recorded by hand",
    };
    format!("recorded {}'s push{to}, {when}: {how}", r.phase)
}

/// One line saying the remote-tracking branch could not be read.
pub fn not_read(why: &str) -> String {
    format!("no push recorded: {why}")
}
