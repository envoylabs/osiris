//! The three reviews an auditor does once in a phase, each over the
//! phase's whole change set and each following a skill osiris ships:
//! the code review, the simplify pass and the security review. An
//! auditor records one with `ris audit --review <kind>`, and `ris phase
//! close` is refused while a kind has none recorded, unless the close
//! skips it. A review stays once an item merges after it: each kind is
//! asked for once in a phase.
//!
//! What is here has no effect: it reads the loaded state and says what
//! stands, what is missing and what a refusal holds.

use std::collections::BTreeSet;

use ris_core::ids::{ItemId, PhaseId};
use ris_core::primitives::{ItemState, PhaseState, ReviewKind};

use crate::config::{Config, Role};
use crate::git::short;
use crate::project::Loaded;
use crate::schema;

/// The skill a review of `kind` follows, by the name `ris skill` takes.
/// The spot check follows none, and has its own words in the place.
pub fn skill(kind: ReviewKind) -> &'static str {
    match kind {
        ReviewKind::Code => crate::skills::REVIEW,
        ReviewKind::Simplify => crate::skills::SIMPLIFY,
        ReviewKind::Security => crate::skills::SECURITY,
        ReviewKind::SpotCheck => "spot check",
    }
}

/// The kind in words, as a line of output calls it.
pub fn said(kind: ReviewKind) -> &'static str {
    match kind {
        ReviewKind::Code => "code review",
        ReviewKind::Simplify => "simplify pass",
        ReviewKind::Security => "security review",
        ReviewKind::SpotCheck => "spot check",
    }
}

/// The flag of `ris phase close` that closes without `kind`.
pub fn skip_flag(kind: ReviewKind) -> &'static str {
    match kind {
        ReviewKind::Code => "--skip-code-review",
        ReviewKind::Simplify => "--skip-simplify",
        ReviewKind::Security => "--skip-security-review",
        ReviewKind::SpotCheck => "--skip-spot-check",
    }
}

/// The flag that closes without any of the three.
pub const SKIP_ALL: &str = "--skip-reviews";

/// The kinds a close's flags skip: all of them with `all`, or each
/// whose own flag was given, in the order of [`ReviewKind::ALL`].
pub fn skipped(all: bool, each: [bool; 3]) -> Vec<ReviewKind> {
    ReviewKind::ALL
        .into_iter()
        .zip(each)
        .filter(|(_, given)| all || *given)
        .map(|(kind, _)| kind)
        .collect()
}

/// The kinds the project asks for ([`Loaded::reviews`]) that `phase` has
/// no review recorded for, in the order of [`ReviewKind::ALL`]. A kind
/// the configuration turns off is never missing. Every place that asks
/// which reviews a phase still wants asks it here.
pub fn missing(l: &Loaded, phase: PhaseId) -> Vec<ReviewKind> {
    let asked = asked_by_configuration(l);
    l.state
        .reviews_missing(phase)
        .into_iter()
        .filter(|kind| asked.contains(kind))
        .collect()
}

/// The kinds the close of `phase` still asks for: those missing
/// ([`missing`]) that `skip` does not hold.
pub fn asked(l: &Loaded, phase: PhaseId, skip: &[ReviewKind]) -> Vec<ReviewKind> {
    missing(l, phase)
        .into_iter()
        .filter(|kind| !skip.contains(kind))
        .collect()
}

/// The kinds a close given `skip` goes without: those skipped that are
/// missing. A kind that was done, or that the configuration turns off,
/// is not recorded as skipped.
pub fn gone_without(l: &Loaded, phase: PhaseId, skip: &[ReviewKind]) -> Vec<ReviewKind> {
    missing(l, phase)
        .into_iter()
        .filter(|kind| skip.contains(kind))
        .collect()
}

/// What the close of `phase` holds the reviews to: the kinds it goes
/// without, recorded with it, or its refusal while a kind with no
/// review recorded is not skipped. `skip` is the kinds its flags skip,
/// `skip_spot` whether `--skip-spot-check` was given, and `auditors` the
/// project's auditor seats, which the refusal lists. The spot check is
/// asked for while it is due ([`Loaded::spot_check_due`]); a kind that
/// was done is never recorded as skipped.
pub fn for_close(
    l: &Loaded,
    phase: PhaseId,
    skip: &[ReviewKind],
    skip_spot: bool,
    auditors: &[&str],
) -> Result<Vec<ReviewKind>, String> {
    let spot_due = l.spot_check_due == Some(phase);
    let missing: Vec<ReviewKind> = asked(l, phase, skip)
        .into_iter()
        .chain((spot_due && !skip_spot).then_some(ReviewKind::SpotCheck))
        .collect();
    if !missing.is_empty() {
        return Err(refusal(phase, &missing, auditors));
    }
    Ok(gone_without(l, phase, skip)
        .into_iter()
        .chain(spot_due.then_some(ReviewKind::SpotCheck))
        .collect())
}

/// The line a close gives for the kinds it went without, or nothing
/// where it went without none.
pub fn closed_without(kinds: &[ReviewKind]) -> String {
    if kinds.is_empty() {
        return String::new();
    }
    let said: Vec<&str> = kinds.iter().map(|k| said(*k)).collect();
    format!(
        "\nclosed without, as its flags said: {}; the checks ran all the same",
        said.join(", ")
    )
}

/// The kinds an auditor has to do now: those the open phase is missing
/// ([`missing`]), once every item of the phase has merged. Empty
/// before then, with no phase open, and for a phase with no items. An
/// item added afterwards, such as one a review raised, does not bring a
/// recorded kind back.
pub fn due(l: &Loaded) -> Vec<ReviewKind> {
    let Some(phase) = l.state.open_phase().map(|p| p.id) else {
        return Vec::new();
    };
    let live: Vec<&ItemState> = l
        .state
        .items
        .values()
        .filter(|i| i.phase == Some(phase))
        .map(|i| &i.state)
        .filter(|s| !s.is_withdrawn())
        .collect();
    let all_merged = !live.is_empty() && live.iter().all(|s| matches!(s, ItemState::Merged { .. }));
    if all_merged {
        missing(l, phase)
    } else {
        Vec::new()
    }
}

/// What an auditor is told for each kind in `due`: the skill to read
/// and the command that records the review.
pub fn due_lines(due: &[ReviewKind]) -> Vec<String> {
    due.iter()
        .map(|kind| {
            format!(
                "{} of the phase's whole change set: `ris skill {}` says how, \
                 `ris audit --review {}` records it",
                said(*kind),
                skill(*kind),
                kind.as_str()
            )
        })
        .collect()
}

/// The auditor seats of the project, by name, in name order.
pub fn auditors(config: &Config) -> Vec<&str> {
    config
        .agents
        .iter()
        .filter(|(_, seat)| seat.role == Role::Auditor)
        .map(|(name, _)| name.as_str())
        .collect()
}

/// The command that starts an auditor: the project's first, or how to
/// add one where it has none.
pub fn start(auditors: &[&str]) -> String {
    match auditors.first() {
        Some(seat) => format!("`ris up {seat}` starts the auditor, which does each and records it"),
        None => "the project has no auditor seat: `ris seat add <name> --role auditor`, \
                 then `ris up <name>`, starts one, which does each and records it"
            .into(),
    }
}

/// The refusal of a close while `missing` have no review recorded.
pub fn refusal(phase: PhaseId, missing: &[ReviewKind], auditors: &[&str]) -> String {
    let kinds: Vec<&str> = missing.iter().map(|k| said(*k)).collect();
    let flags: Vec<&str> = missing.iter().map(|k| skip_flag(*k)).collect();
    format!(
        "refused: {phase} has had no {}\n  \
         next: {}; `ris phase close {}` closes it without ({SKIP_ALL} for all reviews and the spot check)",
        kinds.join(", no "),
        start(auditors),
        flags.join(" "),
    )
}

/// Where each kind stands for `phase`, in the order of
/// [`ReviewKind::ALL`]: the latest review recorded, or none.
pub fn standing(l: &Loaded, phase: PhaseId) -> Vec<schema::KindReview> {
    ReviewKind::ALL
        .into_iter()
        .map(|kind| standing_of(l, phase, kind))
        .collect()
}

/// Where the spot check stands for `phase`, as [`standing`] gives each
/// of the three reviews: recorded, skipped at the close, or neither,
/// which is a phase still open or one whose project had it off.
pub fn spot_check(l: &Loaded, phase: PhaseId) -> schema::KindReview {
    standing_of(l, phase, ReviewKind::SpotCheck)
}

/// Where `kind` stands for `phase`: the latest review recorded, or none.
fn standing_of(l: &Loaded, phase: PhaseId, kind: ReviewKind) -> schema::KindReview {
    let done = l.state.kind_review(phase, kind);
    let skipped = l.state.skipped_reviews.get(&phase);
    schema::KindReview {
        kind,
        skill: skill(kind).to_owned(),
        done: done.is_some(),
        seat: done.map(|r| r.seat.0.clone()),
        tip: done.and_then(|r| r.tip.as_ref().map(|c| c.0.clone())),
        merged_since: done.map(|r| r.merged_since),
        skipped: skipped.is_some_and(|s| s.contains(&kind)),
        off: !asked_of(l, phase).contains(&kind),
        off_from: off_from(l, phase),
    }
}

/// The kinds the project's configuration, as it was read, asks of a
/// phase: each of the three reviews `reviews` holds, in the order of
/// [`ReviewKind::ALL`], then the spot check unless `[spot_check] scope`
/// is `off`. A kind left out is turned off. What a close records with
/// [`ris_core::command::Command::AskReviews`].
pub fn asked_by_configuration(l: &Loaded) -> Vec<ReviewKind> {
    ReviewKind::ALL
        .into_iter()
        .filter(|kind| l.reviews.contains(kind))
        .chain((l.spot_scope != crate::config::SpotScope::Off).then_some(ReviewKind::SpotCheck))
        .collect()
}

/// The kinds asked of `phase`: those its close recorded, or, where it
/// recorded none, those the configuration asks for now
/// ([`asked_by_configuration`]).
fn asked_of(l: &Loaded, phase: PhaseId) -> Vec<ReviewKind> {
    l.state
        .asked_reviews
        .get(&phase)
        .cloned()
        .unwrap_or_else(|| asked_by_configuration(l))
}

/// Where [`asked_of`] reads the kinds asked of `phase` from.
fn off_from(l: &Loaded, phase: PhaseId) -> schema::OffFrom {
    let closed = l
        .state
        .phases
        .get(&phase)
        .is_some_and(|p| matches!(p.state, PhaseState::Closed { .. }));
    match (l.state.asked_reviews.contains_key(&phase), closed) {
        (true, _) => schema::OffFrom::Close,
        (false, false) => schema::OffFrom::Configuration,
        (false, true) => schema::OffFrom::ConfigurationAfterClose,
    }
}

/// The items the reviews recorded for `phase` raised, each once, in id
/// order, with the kinds that raised it.
pub fn raised(l: &Loaded, phase: PhaseId) -> Vec<schema::RaisedByReview> {
    let recorded = || l.state.kind_reviews.get(&phase).into_iter().flatten();
    let items: BTreeSet<ItemId> = recorded().flat_map(|r| r.raised.iter().copied()).collect();
    items
        .into_iter()
        .filter_map(|id| l.state.items.get(&id))
        .map(|item| schema::RaisedByReview {
            item: item.id,
            kinds: ReviewKind::ALL
                .into_iter()
                .chain([ReviewKind::SpotCheck])
                .filter(|kind| recorded().any(|r| r.kind == *kind && r.raised.contains(&item.id)))
                .collect(),
            state: crate::render::shown_state(l, item).to_owned(),
            phase: item.phase,
        })
        .collect()
}

/// One line for each item the reviews raised: the kinds that raised it
/// and where it stands.
pub fn raised_lines(raised: &[schema::RaisedByReview]) -> Vec<String> {
    raised
        .iter()
        .map(|r| {
            let kinds: Vec<&str> = r.kinds.iter().map(|k| said(*k)).collect();
            let place = r
                .phase
                .map_or("in the backlog".to_owned(), |p| format!("in {p}"));
            format!(
                "{} {}, {place}: raised by the {}",
                r.item,
                r.state,
                kinds.join(", ")
            )
        })
        .collect()
}

/// What `ris phase review` says of the reviews: where each kind stands,
/// then the items they raised.
pub fn block(standing: &[schema::KindReview], raised: &[schema::RaisedByReview]) -> String {
    let head = std::iter::once("the reviews of the phase's change set:".to_owned());
    let kinds = lines(standing).into_iter().map(|l| format!("  {l}"));
    let items: Vec<String> = match raised {
        [] => vec!["  they raised no items".to_owned()],
        some => std::iter::once("  the items they raised:".to_owned())
            .chain(raised_lines(some).into_iter().map(|l| format!("    {l}")))
            .collect(),
    };
    head.chain(kinds)
        .chain(items)
        .collect::<Vec<_>>()
        .join("\n")
}

/// One line for each kind: done, by whom and where, and how many items
/// have merged since; skipped at the close; turned off in the
/// configuration; or not done.
pub fn lines(standing: &[schema::KindReview]) -> Vec<String> {
    standing
        .iter()
        .map(|r| {
            let name = said(r.kind);
            match (&r.seat, r.done) {
                (Some(seat), true) => {
                    let at = r
                        .tip
                        .as_deref()
                        .map_or(String::new(), |c| format!(" at {}", short(c)));
                    let since = match r.merged_since.unwrap_or(0) {
                        0 => String::new(),
                        n => format!("; {n} item(s) merged since"),
                    };
                    format!("{name}: done by {seat}{at}{since}")
                }
                _ if r.skipped => format!("{name}: skipped at the close"),
                _ if r.off => format!("{name}: {}", turned_off(r.off_from)),
                _ => format!("{name}: not done"),
            }
        })
        .collect()
}

/// How a kind turned off is said, by where that was read from.
fn turned_off(from: schema::OffFrom) -> &'static str {
    match from {
        schema::OffFrom::Close => "turned off in the configuration at the close",
        schema::OffFrom::Configuration => "turned off in the configuration",
        schema::OffFrom::ConfigurationAfterClose => {
            "turned off in the configuration as it reads now; the close recorded none"
        }
    }
}

/// The one line `ris summary` and `ris status` give for the open phase:
/// which kinds are done and which are missing.
pub fn line(standing: &[schema::KindReview]) -> String {
    format!("reviews: {}", lines(standing).join("; "))
}

#[cfg(test)]
#[path = "tests/reviews.rs"]
mod tests;
