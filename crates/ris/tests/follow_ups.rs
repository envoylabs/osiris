//! What follows from a decision the person has taken: a decision about
//! an item still in the work, answered by an offered option, is carried
//! by that item; any other waits in `ris decision follow-ups` until a
//! seat takes it, adds the items that carry it out with `ris item add
//! --carries`, and records them, or records that none is needed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod common;
use common::Run;

fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(args)
        .current_dir(dir)
        .env("RIS_AGENT", agent)
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1")
        .run()
}

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn json(dir: &Path, agent: &str, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str(&ok(dir, agent, &all)).unwrap()
}

/// A project with the template's seats (heron, a lead; wren, an
/// auditor) and an open phase. heron holds I-1 and has raised D-1 about
/// it and D-2 about no item, both substantive; the person has taken
/// both by an offered option.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-follow-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap().replace(
        "denylist = []",
        "denylist = [\"example client\"]\ndocs_item = false",
    );
    fs::write(&config, c).unwrap();
    ok(&dir, "person", &["phase", "open", "first"]);
    ok(&dir, "person", &["item", "add", "the work"]);
    ok(&dir, "heron", &["claim", "I-1"]);
    for about in [Some("I-1"), None] {
        let mut args = vec![
            "decision",
            "raise",
            "--substantive",
            "--question",
            "which way?",
            "--option",
            "this way",
            "--option",
            "that way",
        ];
        if let Some(item) = about {
            args.extend(["--about", item]);
        }
        ok(&dir, "heron", &args);
    }
    // What `ris decide` says follows: the item carries D-1; D-2 waits in
    // the queue, and with no seat running, `ris up` starts one to take it.
    let taken = ok(&dir, "person", &["decide", "D-1", "--choose", "1"]);
    assert_eq!(
        taken.trim(),
        "D-1 taken: option 1; ready again: I-1; carried out by I-1"
    );
    let taken = ok(&dir, "person", &["decide", "D-2", "--choose", "0"]);
    assert_eq!(
        taken.trim(),
        "D-2 taken: option 0; queued for a follow-up (`ris decision follow-ups`): \
         no seat is running to take it up: `ris up` starts the seats"
    );
    dir
}

/// A substantive decision raised by heron, about `about` or no item.
fn raise(dir: &Path, about: Option<&str>) {
    let mut args = vec![
        "decision",
        "raise",
        "--substantive",
        "--question",
        "and now?",
        "--option",
        "yes",
        "--option",
        "no",
    ];
    if let Some(item) = about {
        args.extend(["--about", item]);
    }
    ok(dir, "heron", &args);
}

#[test]
fn ris_decide_says_in_its_json_whether_the_item_carries_it_or_it_waits() {
    let dir = project("decide-json");
    // D-1 put I-1 back to ready: heron takes it again to raise about it.
    ok(&dir, "heron", &["claim", "I-1"]);
    raise(&dir, Some("I-1"));
    raise(&dir, None);
    let carried = json(&dir, "person", &["decide", "D-3", "--choose", "0"]);
    assert_eq!(carried["data"]["carried_by"], serde_json::json!(["I-1"]));
    assert_eq!(carried["data"]["queued"], false);
    let queued = json(&dir, "person", &["decide", "D-4", "--choose", "1"]);
    assert_eq!(queued["data"]["carried_by"], serde_json::json!([]));
    assert_eq!(queued["data"]["queued"], true);
    // Answered outside its options, a decision about the item is queued
    // too: what follows from an answer of the person's own is not known.
    ok(&dir, "heron", &["claim", "I-1"]);
    raise(&dir, Some("I-1"));
    let other = json(
        &dir,
        "person",
        &["decide", "D-5", "--other", "neither", "--rationale", "r"],
    );
    assert_eq!(other["data"]["queued"], true);
}

/// The count of taken decisions waiting for a follow-up, held or not, in
/// `ris summary`, `ris status` and the progress document; none once
/// each has its follow-up recorded.
#[test]
fn summary_status_and_the_progress_document_count_the_follow_ups_waiting() {
    let dir = project("count");
    let waiting = "1 taken decision(s) wait for a follow-up (`ris decision follow-ups`): \
                   no seat is running to take them up: `ris up` starts the seats";
    let count = |dir: &Path| {
        let summary = json(dir, "person", &["summary"]);
        let status = json(dir, "person", &["status"]);
        let l = ris::project::Project::open(dir).unwrap().load().unwrap();
        let progress = ris::render::progress(&l, &[], Vec::new(), false, 7);
        (
            summary["data"]["phase_state"]["follow_ups"].clone(),
            status["data"]["follow_ups"].clone(),
            progress.phase_state.unwrap().follow_ups,
        )
    };
    assert_eq!(count(&dir), (1.into(), 1.into(), 1));
    // The summary's line ends by saying no seat is running and how to
    // start them, so the count does not say it again.
    let summary = ok(&dir, "person", &["summary"]);
    assert!(
        summary.contains(
            "1 taken decision(s) wait for a follow-up (`ris decision follow-ups`); \
             no seat is running: start them with `ris up`"
        ),
        "{summary}"
    );
    let status = ok(&dir, "person", &["status"]);
    assert!(status.contains(waiting), "{status}");

    // Held by a seat, it still waits.
    ok(&dir, "heron", &["decision", "follow", "D-2"]);
    assert_eq!(count(&dir), (1.into(), 1.into(), 1));

    ok(
        &dir,
        "heron",
        &["decision", "followed", "D-2", "--none", "done"],
    );
    assert_eq!(count(&dir), (0.into(), 0.into(), 0));
    let summary = ok(&dir, "person", &["summary"]);
    assert!(!summary.contains("wait for a follow-up"), "{summary}");
    let status = ok(&dir, "person", &["status"]);
    assert!(!status.contains("wait for a follow-up"), "{status}");
}

/// `ris report` gives each substantive decision of the phase with what
/// follows from it: the items that carry it out, that none is needed
/// and why, or that nothing is recorded yet.
#[test]
fn the_report_says_what_follows_from_each_substantive_decision() {
    let dir = project("report");
    raise(&dir, None);
    ok(&dir, "person", &["decide", "D-3", "--choose", "0"]);
    ok(&dir, "heron", &["decision", "follow", "D-2"]);
    ok(
        &dir,
        "heron",
        &["item", "add", "go this way", "--carries", "D-2"],
    );
    ok(
        &dir,
        "heron",
        &["decision", "followed", "D-2", "--item", "I-2"],
    );
    raise(&dir, None);
    ok(&dir, "person", &["decide", "D-4", "--choose", "1"]);
    ok(
        &dir,
        "wren",
        &["decision", "followed", "D-4", "--none", "nothing to build"],
    );

    let report = ok(&dir, "person", &["report"]);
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

fn queue(dir: &Path) -> Vec<String> {
    json(dir, "heron", &["decision", "follow-ups"])["data"]["follow_ups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_decision_about_a_waiting_item_is_carried_by_it_and_one_about_none_is_queued() {
    let dir = project("queue");
    assert_eq!(queue(&dir), ["D-2"]);
    let d1 = json(&dir, "heron", &["show", "D-1"]);
    assert_eq!(d1["data"]["follow_up"]["state"], "done");
    assert_eq!(d1["data"]["follow_up"]["items"][0], "I-1");
    assert_eq!(d1["data"]["carried_by"][0], "I-1");

    let listed = ok(&dir, "heron", &["decision", "follow-ups"]);
    assert!(listed.contains("D-2  which way?"), "{listed}");
    assert!(listed.contains("answer (the person): this way"), "{listed}");
    assert!(listed.contains("ris decision follow D-2"), "{listed}");
}

#[test]
fn a_seat_takes_a_follow_up_adds_its_item_and_records_it() {
    let dir = project("take");
    ok(&dir, "heron", &["decision", "follow", "D-2"]);
    let listed = ok(&dir, "wren", &["decision", "follow-ups"]);
    assert!(listed.contains("followed up by agent heron"), "{listed}");

    // A second seat is refused while heron holds it.
    let out = ris(&dir, "wren", &["decision", "follow", "D-2"]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("agent heron holds D-2's follow-up"), "{err}");

    ok(
        &dir,
        "heron",
        &["item", "add", "go this way", "--carries", "D-2"],
    );
    let item = ok(&dir, "heron", &["show", "I-2"]);
    assert!(item.contains("carries out: D-2"), "{item}");
    let decision = ok(&dir, "heron", &["show", "D-2"]);
    assert!(decision.contains("carried out by: I-2"), "{decision}");
    assert!(
        decision.contains("follow-up: held by agent heron"),
        "{decision}"
    );

    let done = json(
        &dir,
        "heron",
        &["decision", "followed", "D-2", "--item", "I-2"],
    );
    assert_eq!(done["data"]["follow_up"]["state"], "done");
    assert_eq!(done["data"]["follow_up"]["items"][0], "I-2");
    assert!(queue(&dir).is_empty());
}

#[test]
fn recording_that_none_is_needed_takes_a_decision_out_of_the_queue() {
    let dir = project("none");
    // Given back, the follow-up is anyone's again.
    ok(&dir, "heron", &["decision", "follow", "D-2"]);
    ok(&dir, "heron", &["decision", "unfollow", "D-2"]);
    let done = json(
        &dir,
        "wren",
        &[
            "decision",
            "followed",
            "D-2",
            "--none",
            "the code already does it",
        ],
    );
    assert_eq!(done["data"]["follow_up"]["by"]["seat"], "wren");
    assert_eq!(done["data"]["follow_up"]["why"], "the code already does it");
    assert!(queue(&dir).is_empty());
    let decision = ok(&dir, "person", &["show", "D-2"]);
    assert!(
        decision
            .contains("follow-up: none needed, recorded by agent wren: the code already does it"),
        "{decision}"
    );
}
