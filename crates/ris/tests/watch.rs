//! `ris watch` follows the log: a second process appending events is
//! seen by a running watcher, each event verified and printed as one
//! JSON line.

use crate::common;
use common::{Run, ris, ris_command};

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Output, Stdio};
use std::sync::mpsc;

use itertools::Itertools;

fn ok(dir: &Path, args: &[&str]) -> Output {
    let out = ris(dir, "person", args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

#[test]
fn a_watcher_sees_what_another_process_appends() {
    let dir = std::env::temp_dir().join(format!("ris-watch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, &["init"]);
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
    ok(&dir, &["phase", "open", "watching"]);

    // Replaying from the start returns what is there and exits.
    let out = ok(&dir, &["watch", "--from", "1", "--once"]);
    let first: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&out.stdout).lines().next().unwrap()).unwrap();
    assert_eq!(first["seq"], 1);
    assert_eq!(first["structure"]["event"], "phase_opened", "{first}");

    // A running watcher sees only what comes after it started.
    let mut child = ris_command(&dir, Some("person"))
        .args(["watch", "--interval-ms", "20"])
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let event = |line: String| -> (u64, serde_json::Value) {
        let e: serde_json::Value = serde_json::from_str(&line).unwrap();
        (e["seq"].as_u64().unwrap(), e["structure"]["event"].clone())
    };
    // When the watcher has started is not known from outside, so items
    // are added until it prints one: those added before it started are
    // not printed, and from the first it prints, every later one is.
    let first = common::until_some("the watcher printed an item added", || {
        ok(&dir, &["item", "add", "probe"]);
        rx.try_recv().ok()
    });
    let first = event(first);
    // The log's length now, one event a line, and two more to come.
    let logged = String::from_utf8_lossy(&ok(&dir, &["watch", "--from", "1", "--once"]).stdout)
        .lines()
        .count() as u64;
    ok(&dir, &["item", "add", "first"]);
    ok(&dir, &["item", "add", "second"]);
    let last = logged + 2;
    // What it printed, from the first, up to the last event.
    let more: Vec<(u64, serde_json::Value)> = if first.0 < last {
        std::iter::repeat_with(|| {
            event(
                rx.recv_timeout(common::DEADLINE)
                    .expect("the watcher printed the new events"),
            )
        })
        .take_while_inclusive(|e| e.0 < last)
        .collect()
    } else {
        Vec::new()
    };
    let seen: Vec<(u64, serde_json::Value)> = std::iter::once(first).chain(more).collect();
    common::stop(&mut child);
    let first = seen[0].0;
    assert!(first > 1, "the event before it started is not printed");
    assert_eq!(
        seen,
        (first..=last)
            .map(|seq| (seq, "item_added".into()))
            .collect::<Vec<_>>(),
        "only the new events, in order"
    );

    // Asking to start beyond the log is an error, not a silent wait.
    let r = ris_command(&dir, Some("person"))
        .args(["watch", "--from", "99", "--once"])
        .run();
    assert!(!r.status.success());
}
