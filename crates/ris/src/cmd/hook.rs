//! `ris seat hook`: the command an agent tool runs before each tool
//! call of a seat it has no list of allowed commands for. The deciding
//! is `ris::hook`'s; this reads the call and prints the answer.

use std::io::Read;

use ris::hook::{self, Verdict};
use ris::render::Output;
use ris::schema;

/// `ris seat hook <limits>`: read one tool call from standard input and
/// answer it. It needs no project and no seat: the limits are its
/// argument. A call it cannot read is refused, as one outside the limits
/// is; a refusal is still a successful run, since the answer is what
/// the tool reads.
pub(crate) fn hook(limits: &str) -> Output {
    let mut call = String::new();
    let verdict = match std::io::stdin().read_to_string(&mut call) {
        Ok(_) => hook::respond(limits, &call),
        Err(_) => Verdict::Refused(
            "refused by osiris: the hook could not read the tool call it was given".into(),
        ),
    };
    answered(&verdict)
}

/// The hook's output: the answer as the tool reads it, which is nothing
/// for a call that is allowed.
fn answered(verdict: &Verdict) -> Output {
    let reason = match verdict {
        Verdict::Allowed => None,
        Verdict::Refused(reason) => Some(reason.clone()),
    };
    Output::of(
        hook::answer(verdict).map_or(String::new(), |a| a.to_string()),
        &schema::SeatHook {
            allowed: reason.is_none(),
            reason,
        },
    )
}
