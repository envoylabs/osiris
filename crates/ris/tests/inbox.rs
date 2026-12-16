//! A seat sees the messages that are current for it first: `ris inbox`
//! shows by default only those about an item not yet merged, retired or
//! superseded and those sent since the open phase opened, newest first,
//! and counts the rest in one line naming `--all`. An item's brief, as
//! `ris claim` and `ris show` print it, names the messages about the
//! item that the reader did not send.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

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

fn json(dir: &Path, agent: &str, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str::<Value>(&ok(dir, agent, &all)).unwrap()["data"].clone()
}

/// A project of its own, in its canonical form, with no phase branches
/// and no docs item.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-inbox-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();
    dir
}

fn send(dir: &Path, from: &str, to: &str, about: Option<&str>, body: &str) {
    let mut args = vec!["send", to, "--kind", "handoff"];
    if let Some(item) = about {
        args.extend(["--about", item]);
    }
    args.push(body);
    ok(dir, from, &args);
}

/// The message ids in an array of messages.
fn ids(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().or_else(|| m["id"].as_str()).unwrap())
        .collect()
}

/// heron is sent many messages in P-1, about an item that is then
/// retired, about one left over, and about no item; P-1 closes and
/// P-2 opens; one new message about P-2's ready item follows, and one
/// heron sends about it, in a project named `name`.
fn many_old_and_one_new(name: &str) -> PathBuf {
    let dir = project(name);
    ok(&dir, "person", &["phase", "open", "first"]);
    ok(&dir, "person", &["item", "add", "dropped work"]);
    ok(&dir, "person", &["item", "add", "left over"]);
    for n in 1..=5 {
        send(&dir, "wren", "heron", Some("I-1"), &format!("old note {n}"));
    }
    send(&dir, "wren", "heron", None, "an old note about nothing");
    send(
        &dir,
        "wren",
        "heron",
        Some("I-2"),
        "a note on the left-over item",
    );
    ok(
        &dir,
        "person",
        &["item", "retire", "I-1", "--reason", "not needed"],
    );
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    ok(&dir, "person", &["phase", "open", "second"]);
    ok(&dir, "person", &["item", "add", "this phase's work"]);
    send(
        &dir,
        "wren",
        "heron",
        Some("I-3"),
        "the interface is settled",
    );
    send(&dir, "heron", "wren", Some("I-3"), "heron's own note");
    dir
}

#[test]
fn the_inbox_shows_the_new_message_first_and_counts_the_old() {
    let dir = many_old_and_one_new("inbox");

    // M-1..M-5 are about a retired item and M-6 about none, all sent
    // before P-2 opened: earlier. M-7 is about I-2, which is not
    // settled, and M-8 was sent in P-2: current, newest first.
    let text = ok(&dir, "heron", &["inbox"]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "holding nothing; see `ris ready`", "{text}");
    assert!(
        lines[1].starts_with("M-8 Handoff from agent wren about I-3: the interface is settled"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("M-7 Handoff from agent wren about I-2:"),
        "{text}"
    );
    assert_eq!(
        lines[3],
        "6 earlier message(s), about no open item and sent before P-2 opened: \
         `ris inbox --all` shows them",
        "{text}"
    );
    assert_eq!(lines.len(), 4, "{text}");
    assert!(!text.contains("old note"), "{text}");

    // --all shows them after the current ones, newest first.
    let text = ok(&dir, "heron", &["inbox", "--all"]);
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in:\n{text}"));
    assert!(at("M-8 ") < at("M-7 "));
    assert!(at("M-7 ") < at("earlier, about no open item and sent before P-2 opened:"));
    assert!(at("earlier, ") < at("M-6 "));
    assert!(at("M-6 ") < at("M-5 "));
    assert!(at("M-2 ") < at("M-1 "));
    assert!(!text.contains("`ris inbox --all` shows them"), "{text}");

    // The JSON keeps every message, oldest first, and carries the split
    // as added keys, the same with or without --all.
    for args in [&["inbox"][..], &["inbox", "--all"][..]] {
        let v = json(&dir, "heron", args);
        assert_eq!(
            ids(&v["messages"]),
            ["M-1", "M-2", "M-3", "M-4", "M-5", "M-6", "M-7", "M-8"],
            "{v}"
        );
        assert_eq!(ids(&v["current"]), ["M-8", "M-7"], "{v}");
        assert_eq!(v["earlier"], 6, "{v}");
    }
}

#[test]
fn a_seat_with_nothing_current_is_told_so_and_where_the_rest_are() {
    let dir = project("nothing-current");
    ok(&dir, "person", &["phase", "open", "first"]);
    send(&dir, "wren", "heron", None, "a note about nothing");
    ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );

    // No phase is open, so only what is about open work is current.
    let text = ok(&dir, "heron", &["inbox"]);
    assert_eq!(
        text.trim_end(),
        "holding nothing; see `ris ready`\nno current messages\n\
         1 earlier message(s), about no open item: `ris inbox --all` shows them"
    );
    let text = ok(&dir, "wren", &["inbox"]);
    assert_eq!(
        text.trim_end(),
        "holding nothing; see `ris ready`\nno messages"
    );
}

#[test]
fn the_brief_names_the_messages_about_the_item_the_reader_did_not_send() {
    let dir = many_old_and_one_new("brief");

    let brief = ok(&dir, "heron", &["claim", "I-3"]);
    let at = |s: &str| {
        brief
            .find(s)
            .unwrap_or_else(|| panic!("{s:?} in:\n{brief}"))
    };
    assert!(at("item:    I-3 this phase's work") < at("  messages, newest first"));
    assert!(
        brief.contains("`ris show M-n` gives one in full"),
        "{brief}"
    );
    assert!(
        brief.contains("\n  M-8 Handoff from agent wren: the interface is settled\n"),
        "{brief}"
    );
    // heron sent M-9; a seat is not told what it said itself.
    assert!(!brief.contains("M-9"), "{brief}");
    assert!(!brief.contains("old note"), "{brief}");

    ok(&dir, "heron", &["release", "I-3"]);
    let v = json(&dir, "heron", &["claim", "I-3"]);
    assert_eq!(ids(&v["messages"]), ["M-8"], "{v}");
    assert_eq!(v["messages"][0]["kind"], "handoff");
    assert_eq!(v["messages_left_out"], 0);

    // ris show names them too, as the one who runs it reads them: wren
    // sent M-8 and sees heron's M-9; the person sees both.
    let text = ok(&dir, "wren", &["show", "I-3"]);
    assert!(
        text.contains("M-9 Handoff from agent heron: heron's own note"),
        "{text}"
    );
    assert!(!text.contains("M-8"), "{text}");
    let v = json(&dir, "person", &["show", "I-3"]);
    assert_eq!(ids(&v["messages"]), ["M-9", "M-8"], "{v}");
    assert_eq!(v["messages"][1]["body"], "the interface is settled");

    // A message of several lines is one line of the list; the JSON
    // keeps its text as it was sent.
    send(
        &dir,
        "wren",
        "heron",
        Some("I-3"),
        "first line\nsecond line",
    );
    let text = ok(&dir, "heron", &["show", "I-3"]);
    assert!(
        text.contains("\n    M-10 Handoff from agent wren: first line second line\n"),
        "{text}"
    );
    let v = json(&dir, "heron", &["show", "I-3"]);
    assert_eq!(v["messages"][0]["body"], "first line\nsecond line");
}

#[test]
fn the_brief_lists_the_newest_messages_and_counts_the_rest() {
    let dir = project("brief-size");
    ok(&dir, "person", &["phase", "open", "first"]);
    ok(&dir, "person", &["item", "add", "a busy item"]);
    let long = "a note long enough that its start is all the brief shows ".repeat(4);
    for n in 1..=20 {
        send(&dir, "wren", "heron", Some("I-1"), &format!("{n}: {long}"));
    }

    let brief = ok(&dir, "heron", &["claim", "I-1"]);
    let body = brief.strip_prefix("claimed I-1\n").unwrap();
    assert!(
        body.len() <= ris::render::brief::BRIEF_MAX,
        "{} bytes",
        body.len()
    );
    let listed: Vec<&str> = brief.lines().filter(|l| l.starts_with("  M-")).collect();
    assert_eq!(listed.len(), ris::render::brief::BRIEF_MESSAGES, "{brief}");
    // Newest first, each cut to the start of its text.
    assert!(
        listed[0].starts_with("  M-20 Handoff from agent wren: 20: a note"),
        "{brief}"
    );
    assert!(listed.iter().all(|l| l.ends_with('…')), "{brief}");
    let shown = ris::render::MESSAGE_START;
    assert!(
        listed
            .iter()
            .all(|l| l.split_once(": ").unwrap().1.chars().count() == shown),
        "{brief}"
    );
    assert!(
        brief.contains(&format!(
            "  and {} older message(s): ris show I-1\n",
            20 - ris::render::brief::BRIEF_MESSAGES
        )),
        "{brief}"
    );

    ok(&dir, "heron", &["release", "I-1"]);
    let v = json(&dir, "heron", &["claim", "I-1"]);
    assert_eq!(
        v["messages"].as_array().unwrap().len(),
        ris::render::brief::BRIEF_MESSAGES
    );
    assert_eq!(
        v["messages_left_out"],
        20 - ris::render::brief::BRIEF_MESSAGES
    );
    // ris show lists every one.
    let v = json(&dir, "heron", &["show", "I-1"]);
    assert_eq!(v["messages"].as_array().unwrap().len(), 20);
}

/// The schema states the brief's limit in words, for a reader with no
/// access to the code: it is the limit the brief is built with.
#[test]
fn the_schema_states_how_many_messages_a_brief_lists() {
    let doc = ris::schema::document();
    let said = doc["$defs"]["Brief"]["properties"]["messages"]["description"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        said.ends_with(&format!("at most {}.", ris::render::brief::BRIEF_MESSAGES)),
        "{said}"
    );
}
