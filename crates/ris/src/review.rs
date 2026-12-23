//! `ris phase review`: the person's review step before closing a
//! phase. It shows the phase's state, walks the open decisions as
//! `ris decide` does, shows the change set ranked by risk (what
//! `ris map --list` prints), and records that the phase was reviewed at
//! the tip of its work. `ris phase close` refuses a tip that has not
//! been reviewed, unless told to close unreviewed.

use std::io::Write;

use crate::project::{Appended, CliError, Loaded, Project};
use crate::render::Output;
use crate::schema;
use ris_core::command::Command;
use ris_core::ids::{Actor, CommitHash, PhaseId};
use ris_core::refusal::Refusal;

/// The commit at the head of the open phase's work, as `ris map` reads
/// it: the phase's branch, or the checkout when there is none. `None`
/// when it cannot be read, as in a project that is not in git.
pub fn tip(p: &Project, l: &Loaded) -> Option<CommitHash> {
    let phase = l.state.open_phase()?.id;
    crate::map::range(p, l, Some(phase))
        .ok()
        .map(|r| CommitHash(r.tip))
}

/// Whether the open phase's latest review stands at `now`, the tip of
/// its work as [`tip`] reads it: what the summary says and the close
/// asks for, so the two agree.
pub fn stands(l: &Loaded, now: Option<&CommitHash>) -> bool {
    l.state
        .open_phase()
        .is_some_and(|p| unreviewed(l, p.id, now).is_none())
}

/// Why the open phase may not close unreviewed, or `None` when its
/// latest review stands at the tip of its work now.
pub fn unreviewed(l: &Loaded, phase: PhaseId, now: Option<&CommitHash>) -> Option<String> {
    let flag = "`ris phase close --unreviewed` closes it without one";
    match l.state.reviews.get(&phase) {
        Some(r) if r.tip.as_ref() == now => None,
        Some(r) => Some(format!(
            "refused: {phase} was reviewed at {}, and its work has moved since\n  \
             next: `ris phase review` reviews it again; {flag}",
            r.tip.as_ref().map_or("no commit", |c| short(&c.0))
        )),
        None => Some(format!(
            "refused: {phase} has not been reviewed: its change set is closed unread\n  \
             next: `ris phase review` shows its state, its open decisions and its change set, \
             and records the review; {flag}"
        )),
    }
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(12)]
}

/// Run the review. `state` is the phase's state as `ris summary` gives
/// it, printed first; `out` is where the review writes as it goes, and
/// `styling` how the decisions it walks are written there. With `walk` false (the `--json` form), the decisions are not walked:
/// those open are listed in the data.
pub fn run(
    p: &Project,
    actor: &Actor,
    state: &str,
    walk: bool,
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    out: &mut dyn Write,
    styling: crate::style::Styling,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Refused(Refusal::ReviewIsForThePerson));
    }
    let l = p.load()?;
    let phase = l.state.open_phase().ok_or(Refusal::NoOpenPhase)?.id;
    if walk {
        writeln!(out, "{state}\n")?;
    }
    // How the queue is written, before the person starts on it.
    let decisions_written = crate::render::metrics::decisions_written(&l, phase);
    let decisions_unread: Vec<schema::UnreadDecision> = crate::standard::unread(&l)
        .into_iter()
        .map(crate::render::unread_json)
        .collect();
    let decisions_failed: Vec<schema::FailedReading> = crate::standard::failed(&l)
        .into_iter()
        .map(crate::render::failed_json)
        .collect();
    if walk {
        writeln!(
            out,
            "{}\n",
            crate::render::decisions_written(
                phase,
                &decisions_written,
                &decisions_unread,
                &decisions_failed
            )
        )?;
    }
    // The decisions, as `ris decide` walks them.
    let before = crate::decide::queue(&l);
    // What the process has appended in taking decisions.
    let appended = if walk && !before.is_empty() {
        writeln!(out, "the open decisions, one at a time:")?;
        let (walked, appended) = crate::decide::walk_stdin_to(p, actor, out, styling)?;
        writeln!(out, "{}\n", walked.text.trim())?;
        appended
    } else {
        Appended::none()
    };
    // The change set, ranked by risk.
    let l = p.load_after(&appended)?;
    let open = crate::decide::queue(&l);
    let taken = before.into_iter().filter(|d| !open.contains(d)).collect();
    let (map, tip, list) = match crate::map::range(p, &l, Some(phase)) {
        Ok(range) => {
            let map = crate::map::build(p, &l, &range, &crate::colour::Syntaxes::load())?;
            // The one-step marks as a count: `ris map --list --steps`
            // names each, and the list's last lines say so.
            let list =
                crate::map::output(map.clone(), crate::map::Show::List { steps: false })?.text;
            (Some(Box::new(map)), Some(CommitHash(range.tip)), list)
        }
        Err(e) => (
            None,
            None,
            format!("no change set to show: {}", e.to_string().trim()),
        ),
    };
    let (_, _, appended) = p.run_after(
        &appended,
        &Command::PhaseReview {
            by: actor.clone(),
            tip: tip.clone(),
        },
    )?;
    let at = tip
        .as_ref()
        .map_or(String::new(), |c| format!(" at {}", short(&c.0)));
    let l = p.load_after(&appended)?;
    let reviews = crate::reviews::standing(&l, phase);
    let raised = crate::reviews::raised(&l, phase);
    let spot_check = crate::spot::standing(&l, phase);
    let after_merge =
        crate::after_merge::standing(&l, phase, &p.checks.after_merge(), tip.as_ref());
    let (spot_checks, spot_findings) = crate::render::spot_review(&l, phase)?;
    let picks: String = spot_checks
        .iter()
        .map(|pick| format!("\n{}", crate::render::spot_pick(pick)))
        .collect();
    let findings: String = spot_findings
        .iter()
        .map(|finding| {
            let destination = finding
                .phase
                .map_or_else(|| "backlog".into(), |p| p.to_string());
            format!(
                "\n  pick {} place {}: {} in {destination}: {}",
                finding.pick, finding.place, finding.item, finding.goal
            )
        })
        .collect();
    let still_open = if open.is_empty() {
        String::new()
    } else {
        format!(
            "; {} substantive decision(s) still open: `ris decide` takes them",
            open.len()
        )
    };
    // Where the closing merge is left to the git server, the close
    // waits for it: say which branch to push. Nothing is pushed here.
    let to_push = (!p.config.merge_on_close)
        .then(|| crate::status::phase_branch(p, &l))
        .flatten();
    let text = format!(
        "{list}\n\n{}\n{}\n{}\nreviewed {phase}{at}{picks}{findings}{still_open}{}",
        crate::reviews::block(&reviews, &raised),
        spot_check.line(),
        crate::render::after_merge::lines(&after_merge)
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>(),
        next(phase, to_push.as_deref(), &p.config.main_line)
    );
    Ok(Output::of(
        text,
        &schema::PhaseReviewed {
            spot_checks,
            spot_findings,
            phase,
            tip: tip.map(|c| c.0),
            taken,
            open,
            map,
            spot_check,
            reviews,
            raised,
            after_merge,
            decisions_written,
            decisions_unread,
            decisions_failed,
        },
    ))
}

/// The review's last line: the close, and where the closing merge is
/// left to the git server, `to_push`, the branch to push first and have
/// merged into `main` there.
pub fn next(phase: PhaseId, to_push: Option<&str>, main: &str) -> String {
    match to_push {
        Some(branch) => format!(
            "\n  next: push {branch}, have it merged into {main} on the git server, pull {main}, \
             then `ris phase close`, which closes {phase} once its work is on {main}; \
             a merge here before then moves the phase on, and the close asks for the review again"
        ),
        None => "\n  next: `ris phase close`; a merge before then moves the phase on, \
                 and the close asks for the review again"
            .to_owned(),
    }
}

#[cfg(test)]
#[path = "tests/review.rs"]
mod tests;
