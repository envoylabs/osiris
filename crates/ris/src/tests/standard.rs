//! How the decisions put to the person stand against the standard, on
//! logs the test writes: a decision read and passed, one failed and then
//! replaced and passed, one never read and one with no case fall in
//! their counts for the right seat and phase, and `ris audit`, `ris
//! metrics` and `ris phase review` give them.

use ris_core::command::Command;
use ris_core::ids::{Actor, PhaseId};
use ris_core::primitives::DecisionClass;
use ris_core::standard::{Point, ReaderPoint};
use serde_json::{Value, json};

use super::*;
use crate::render;
use crate::style::Styling;
use crate::written::{after, agent, explain, loaded, open, raise, read, seat};

const P1: PhaseId = PhaseId(1);
const P2: PhaseId = PhaseId(2);

/// A substantive decision `by` raises about no item, as the standard
/// has it written.
fn asks(by: &str) -> Command {
    raise(
        agent(by),
        None,
        DecisionClass::Substantive,
        "Does the merge wait for the person?",
        &["It waits, as it does now", "It goes on"],
    )
}

/// P-1 as heron and rook raised into it and wren read it. heron's D-1
/// passed at once. heron's D-2 failed. rook's D-3 has its case and is
/// not read, and rook was refused one decision as it raised it.
fn first_phase() -> Loaded {
    loaded([
        open("measure the decisions"),
        asks("heron"),
        explain(1, agent("heron")),
        read(1, "wren", &[]),
        asks("heron"),
        explain(2, agent("heron")),
        read(
            2,
            "wren",
            &[ReaderPoint::OptionsSeen, ReaderPoint::OneThing],
        ),
        asks("rook"),
        explain(3, agent("rook")),
        Command::RaiseRefused {
            by: agent("rook"),
            points: vec![Point::NoId],
        },
    ])
}

/// [`first_phase`], then heron replaces D-2's case.
fn replaced() -> Loaded {
    after(first_phase(), [explain(2, agent("heron"))])
}

/// [`replaced`] with D-2 read again and passed, P-1 closed, and P-2
/// open with one decision of heron's that has no case.
fn second_phase() -> Loaded {
    after(
        replaced(),
        [
            read(2, "wren", &[]),
            Command::PhaseClose,
            open("the next"),
            asks("heron"),
        ],
    )
}

fn ids<T>(decisions: &[T], id: impl Fn(&T) -> u32) -> Vec<u32> {
    decisions.iter().map(id).collect()
}

fn unread_ids(l: &Loaded) -> Vec<u32> {
    ids(&unread(l), |(d, _)| d.id.0)
}

fn failed_ids(l: &Loaded) -> Vec<u32> {
    ids(&failed(l), |(d, _, _)| d.id.0)
}

/// What `ris metrics P-n --json` gives of how decisions were written.
fn measured(l: &Loaded, phase: PhaseId) -> Value {
    render::metrics::phase(l, phase).json["decisions_written"].clone()
}

#[test]
fn a_failed_decision_is_listed_as_failed_until_its_case_is_replaced_and_then_as_unread() {
    let l = first_phase();
    assert_eq!(failed_ids(&l), [2]);
    assert_eq!(unread_ids(&l), [3]);
    let (_, raiser, reading) = &failed(&l)[0];
    assert_eq!(**raiser, seat("heron"));
    assert_eq!(reading.by, seat("wren"));
    assert_eq!(
        reading.failed,
        [ReaderPoint::OptionsSeen, ReaderPoint::OneThing]
    );

    // The reading was of the case it replaced.
    let l = replaced();
    assert_eq!(failed_ids(&l), [] as [u32; 0]);
    assert_eq!(unread_ids(&l), [2, 3]);

    // Read again and passed, it is in neither list; one with no case is
    // unread, and is not yet an auditor's to read.
    let l = second_phase();
    assert_eq!(failed_ids(&l), [] as [u32; 0]);
    assert_eq!(unread_ids(&l), [3, 4]);
    assert_eq!(ids(&to_read_by(&l, &seat("wren")), |(d, _)| d.id.0), [3]);
}

#[test]
fn a_seat_is_not_given_its_own_decision_to_read() {
    let l = first_phase();
    assert_eq!(
        ids(&to_read_by(&l, &seat("rook")), |(d, _)| d.id.0),
        [] as [u32; 0]
    );
    assert_eq!(ids(&to_read_by(&l, &seat("wren")), |(d, _)| d.id.0), [3]);
}

#[test]
fn the_person_s_own_decision_and_a_mechanical_one_are_not_counted() {
    let l = loaded([
        open("measure the decisions"),
        raise(
            Actor::Person,
            None,
            DecisionClass::Substantive,
            "Does the merge wait?",
            &["It waits", "It goes on"],
        ),
        raise(
            agent("heron"),
            None,
            DecisionClass::Mechanical,
            "Does the merge wait?",
            &["It waits", "It goes on"],
        ),
    ]);
    assert_eq!(unread_ids(&l), [] as [u32; 0]);
    assert_eq!(measured(&l, P1), json!({}));
}

#[test]
fn each_decision_falls_in_its_count_for_the_seat_that_raised_it_and_the_phase_it_was_raised_in() {
    let l = second_phase();
    assert_eq!(
        measured(&l, P1),
        json!({
            "heron": {
                "raised": 2,
                "passed_first_reading": 1,
                "case_replaced": 1,
                "refused_at_raising": 0
            },
            "rook": {
                "raised": 1,
                "passed_first_reading": 0,
                "case_replaced": 0,
                "refused_at_raising": 1
            }
        })
    );
    // D-2 passed its second reading, which is not its first.
    assert_eq!(
        measured(&l, P2),
        json!({
            "heron": {
                "raised": 1,
                "passed_first_reading": 0,
                "case_replaced": 0,
                "refused_at_raising": 0
            }
        })
    );
    assert_eq!(
        render::metrics::decisions_written(&l, P1),
        DecisionsWritten {
            raised: 3,
            passed_first_reading: 1,
            case_replaced: 1,
            refused_at_raising: 1,
        }
    );
    let text = render::metrics::phase(&l, P1).text;
    assert!(
        text.contains(
            "decisions written\n  heron\n    case replaced: 1\n    passed first reading: 1\n    \
             raised: 2\n    refused at raising: 0\n  rook"
        ),
        "{text}"
    );
}

/// What `ris phase review` writes before the person starts on the
/// queue, for the open phase `phase`.
fn review_says(l: &Loaded, phase: PhaseId) -> String {
    let unread: Vec<_> = unread(l).into_iter().map(render::unread_json).collect();
    let failed: Vec<_> = failed(l).into_iter().map(render::failed_json).collect();
    render::decisions_written(
        phase,
        &render::metrics::decisions_written(l, phase),
        &unread,
        &failed,
    )
}

#[test]
fn the_review_gives_the_figures_in_one_line_and_lists_the_unread_and_the_failed() {
    assert_eq!(
        review_says(&first_phase(), P1),
        "decisions written in P-1: 3 raised by seats, 1 passed the auditor's reading at the \
         first attempt, 0 had the case replaced, 1 refused by ris at raising\n  \
         D-3 (raised by rook): not read by an auditor as it stands\n  \
         D-2 (raised by heron): failed by wren: Each option says what the person will see \
         happen, and which one is what happens today. It asks one thing."
    );
    // A decision of an earlier phase still in the queue is listed; the
    // figures are the open phase's.
    assert_eq!(
        review_says(&second_phase(), P2),
        "decisions written in P-2: 1 raised by seats, 0 passed the auditor's reading at the \
         first attempt, 0 had the case replaced, 0 refused by ris at raising\n  \
         D-3 (raised by rook): not read by an auditor as it stands\n  \
         D-4 (raised by heron): not read by an auditor: it has no case yet"
    );
}

#[test]
fn a_phase_with_no_decision_of_a_seat_s_says_so_in_its_one_line() {
    let l = loaded([open("nothing to decide")]);
    assert_eq!(
        review_says(&l, P1),
        "decisions written in P-1: 0 raised by seats, 0 passed the auditor's reading at the \
         first attempt, 0 had the case replaced, 0 refused by ris at raising"
    );
}

#[test]
fn an_auditor_s_queue_lists_the_decisions_it_has_to_read_and_not_nothing_to_review() {
    let l = second_phase();
    let out = render::audit_queue(
        &l,
        &agent("wren"),
        render::Scope::Open(Some(P2)),
        None,
        Styling::PLAIN,
    );
    assert_eq!(
        out.json["decisions_to_read"],
        json!([{"decision": "D-3", "raised_by": "rook", "explained": true}])
    );
    assert_eq!(
        out.text,
        "D-3 to read, raised by rook: ris eli5 D-3, against the checklist of ris skill \
         osiris-decide; then ris decision read D-3, with --fails <point> --finding \"...\" for \
         each point it fails"
    );
    // The person's queue of reviews holds no decision to read.
    let person = render::audit_queue(
        &l,
        &Actor::Person,
        render::Scope::Open(Some(P2)),
        None,
        Styling::PLAIN,
    );
    assert_eq!(person.json["decisions_to_read"], json!([]));
    assert_eq!(person.text, "nothing to review");
}

#[test]
fn a_decision_to_read_is_in_a_waiting_auditor_s_queue_and_in_no_other_seat_s() {
    use crate::config::Role;
    let l = second_phase();
    assert_eq!(
        crate::wait::queue(&l, &seat("wren"), Role::Auditor),
        ["D-3"]
    );
    assert!(!crate::wait::queue(&l, &seat("heron"), Role::Builder).contains(&"D-3".to_owned()));
}
