//! What follows from a decision the person has taken, as the views print
//! it on logs the test writes: what `ris decide` adds after the answer,
//! the queue `ris decision follow-ups` lists, a decision's follow-up in
//! `ris show` and `ris report`, what `ris decision follow`, `unfollow`
//! and `followed` give back, and the count of those waiting in
//! `ris summary` and the progress document. Which commands the core
//! applies to a follow-up is tested in the core (`command.rs`); what
//! `ris decide` and `ris status` print of it on a project, in
//! `cmd/tests/decision.rs`.

use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, DecisionId};
use ris_core::primitives::DecisionClass;

use super::{follow_up_ref, follow_ups, progress, report, show, summary, taken_follow_up};
use crate::config::Role;
use crate::project::Loaded;
use crate::style::Styling;
use crate::written::{
    add, after, agent, carrying, claim, decide, follow, followed, loaded, never_run, open, raise,
    unfollow,
};

/// heron's substantive decision "which way?", about I-<about> or no item.
fn which_way(about: Option<u32>) -> Command {
    raise(
        agent("heron"),
        about,
        DecisionClass::Substantive,
        "which way?",
        &["this way", "that way"],
    )
}

/// An open phase in which heron holds I-1 and has raised D-1 about it
/// and D-2 about no item, both substantive; the person has taken D-1 by
/// option 1 and D-2 by option 0. D-1 is carried by I-1, which is ready
/// again; D-2 waits in the follow-up queue.
fn taken() -> Loaded {
    loaded([
        open("first"),
        add("the work", Tag::Open),
        claim(1, "heron"),
        which_way(Some(1)),
        which_way(None),
        decide(1, 1, ""),
        decide(2, 0, ""),
    ])
}

/// `ris show <id>` as the person reads it.
fn shown(l: &Loaded, id: &str) -> super::Output {
    show(l, id, &Actor::Person, Styling::PLAIN).unwrap()
}

/// The ids `ris decision follow-ups --json` lists.
fn queue(l: &Loaded) -> Vec<String> {
    follow_ups(l).json["follow_ups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect()
}

/// What `ris decide` adds after the answer: a decision about an item in
/// the work, taken by an option, is carried out by it; one about no item
/// is queued, and who takes it up there is said by whether a seat that
/// follows decisions up is running.
#[test]
fn a_taken_decision_says_it_is_carried_by_its_item_or_queued_and_who_takes_it() {
    let l = taken();
    let d = |n| &l.state.decisions[&DecisionId(n)];
    assert_eq!(taken_follow_up(&l, d(1), false), "; carried out by I-1");
    assert_eq!(
        taken_follow_up(&l, d(2), false),
        "; queued for a follow-up (`ris decision follow-ups`): \
         no seat is running to take it up: `ris up` starts the seats"
    );
    assert_eq!(
        taken_follow_up(&l, d(2), true),
        "; queued for a follow-up (`ris decision follow-ups`): \
         a running seat takes it up at its next item"
    );
}

/// The decision about the waiting item is carried by it and shown done;
/// the one about no item is listed in the queue with its question, its
/// answer and the command that takes it.
#[test]
fn a_decision_about_a_waiting_item_is_carried_by_it_and_one_about_none_is_queued() {
    let l = taken();
    assert_eq!(queue(&l), ["D-2"]);
    let d1 = shown(&l, "D-1").json;
    assert_eq!(d1["follow_up"]["state"], "done", "{d1}");
    assert_eq!(d1["follow_up"]["items"][0], "I-1", "{d1}");
    assert_eq!(d1["carried_by"][0], "I-1", "{d1}");

    let listed = follow_ups(&l).text;
    assert!(listed.contains("D-2  which way?"), "{listed}");
    assert!(listed.contains("answer (the person): this way"), "{listed}");
    assert!(listed.contains("ris decision follow D-2"), "{listed}");
}

/// A follow-up heron takes is listed as heron's; the item added for it
/// shows what it carries out, and the decision the item and who holds
/// it; recorded, it is done with that item and leaves the queue.
#[test]
fn a_seat_takes_a_follow_up_adds_its_item_and_records_it() {
    let held = after(taken(), [follow(2, agent("heron"))]);
    let listed = follow_ups(&held).text;
    assert!(listed.contains("followed up by agent heron"), "{listed}");

    let carried = after(held, [carrying("go this way", 2)]);
    let item = shown(&carried, "I-2").text;
    assert!(item.contains("carries out: D-2"), "{item}");
    let decision = shown(&carried, "D-2").text;
    assert!(decision.contains("carried out by: I-2"), "{decision}");
    assert!(
        decision.contains("follow-up: held by agent heron"),
        "{decision}"
    );

    let done = after(carried, [followed(2, agent("heron"), &[2], None)]);
    let out = follow_up_ref(
        &done,
        &done.state.decisions[&DecisionId(2)],
        "D-2 followed up by I-2".to_owned(),
    );
    assert_eq!(out.text, "D-2 followed up by I-2");
    assert_eq!(out.json["follow_up"]["state"], "done", "{}", out.json);
    assert_eq!(out.json["follow_up"]["items"][0], "I-2", "{}", out.json);
    assert!(queue(&done).is_empty());
}

/// Given back, a follow-up is anyone's again; wren records that none is
/// needed, with why, and the decision leaves the queue and shows it.
#[test]
fn recording_that_none_is_needed_takes_a_decision_out_of_the_queue() {
    let l = after(
        taken(),
        [
            follow(2, agent("heron")),
            unfollow(2, agent("heron")),
            followed(2, agent("wren"), &[], Some("the code already does it")),
        ],
    );
    let out = follow_up_ref(
        &l,
        &l.state.decisions[&DecisionId(2)],
        "D-2 followed up: none needed".to_owned(),
    );
    assert_eq!(out.json["follow_up"]["by"]["seat"], "wren", "{}", out.json);
    assert_eq!(
        out.json["follow_up"]["why"], "the code already does it",
        "{}",
        out.json
    );
    assert!(queue(&l).is_empty());
    let decision = shown(&l, "D-2").text;
    assert!(
        decision
            .contains("follow-up: none needed, recorded by agent wren: the code already does it"),
        "{decision}"
    );
}

/// `ris report` gives each substantive decision of the phase with what
/// follows from it: the items that carry it out, that none is needed
/// and why, or that nothing is recorded yet.
#[test]
fn the_report_says_what_follows_from_each_substantive_decision() {
    let l = after(
        taken(),
        [
            which_way(None),
            decide(3, 0, ""),
            follow(2, agent("heron")),
            carrying("go this way", 2),
            followed(2, agent("heron"), &[2], None),
            which_way(None),
            decide(4, 1, ""),
            followed(4, agent("wren"), &[], Some("nothing to build")),
        ],
    );
    let report = report(&l, Styling::PLAIN).text;
    let block = |id: &str| -> String {
        let start = report.find(&format!("  {id} [substantive]")).unwrap();
        let rest = &report[start + 2..];
        let end = rest.find("\n  D-").unwrap_or(rest.len());
        rest[..end].to_owned()
    };
    // Carried by the item it is about, as it was taken.
    assert!(block("D-1").contains("carried out by: I-1"), "{report}");
    // Followed up by an item added for it.
    let d2 = block("D-2");
    assert!(d2.contains("carried out by: I-2"), "{d2}");
    assert!(
        d2.contains("follow-up: I-2, recorded by agent heron"),
        "{d2}"
    );
    // Nothing recorded yet.
    assert!(
        block("D-3").contains("follow-up: queued, nothing follows from it yet"),
        "{report}"
    );
    // None needed, and why.
    assert!(
        block("D-4").contains("follow-up: none needed, recorded by agent wren: nothing to build"),
        "{report}"
    );
}

/// The count of taken decisions waiting for a follow-up, held or not, in
/// `ris summary` and the progress document; none once each has its
/// follow-up recorded. With no seat running, the summary's line ends by
/// saying so and how to start them, so the count does not say it again;
/// at none, the line says nothing of follow-ups.
#[test]
fn the_summary_and_the_progress_document_count_the_follow_ups_waiting() {
    let seats = &[("heron", Role::Lead), ("wren", Role::Auditor)];
    let counted = |l: &Loaded| {
        let out = summary(
            l,
            &Actor::Person,
            false,
            Vec::new(),
            never_run(l, seats),
            Styling::PLAIN,
        );
        let supervisor = never_run(l, seats).supervisor;
        let progress = progress(l, &[], Vec::new(), false, &[], &supervisor, 7);
        (
            out.json["phase_state"]["follow_ups"].as_u64().unwrap(),
            progress.phase_state.unwrap().follow_ups,
            out.text,
        )
    };
    let (summary_count, progress_count, text) = counted(&taken());
    assert_eq!((summary_count, progress_count), (1, 1));
    assert!(
        text.contains(
            "1 taken decision(s) wait for a follow-up (`ris decision follow-ups`); \
             no seat is running: start them with `ris up`"
        ),
        "{text}"
    );

    let held = after(taken(), [follow(2, agent("heron"))]);
    let (summary_count, progress_count, _) = counted(&held);
    assert_eq!((summary_count, progress_count), (1, 1));

    let recorded = after(held, [followed(2, agent("heron"), &[], Some("done"))]);
    let (summary_count, progress_count, text) = counted(&recorded);
    assert_eq!((summary_count, progress_count), (0, 0));
    assert!(!text.contains("wait for a follow-up"), "{text}");
}
