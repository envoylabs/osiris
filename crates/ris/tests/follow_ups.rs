//! What follows from a decision the person has taken: a decision about
//! an item still in the work, answered by an offered option, is carried
//! by that item; any other waits in `ris decision follow-ups` until a
//! seat takes it, adds the items that carry it out with `ris item add
//! --carries`, and records them, or records that none is needed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn ris(dir: &Path, agent: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ris"))
        .args(args)
        .current_dir(dir)
        .env("RIS_AGENT", agent)
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1")
        .output()
        .unwrap()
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
    let taken = ok(&dir, "person", &["decide", "D-1", "--choose", "1"]);
    assert!(!taken.contains("follow-up"), "{taken}");
    let taken = ok(&dir, "person", &["decide", "D-2", "--choose", "0"]);
    assert!(taken.contains("queued for a follow-up"), "{taken}");
    dir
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
