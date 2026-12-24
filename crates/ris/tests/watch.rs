//! `ris watch` follows the log: a second process appending events is
//! seen by a running watcher, each event verified and printed as one
//! JSON line.

use crate::common;
use common::{ris, ris_command};

use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Output, Stdio};
use std::sync::mpsc;

use itertools::Itertools;

fn ok(dir: &Path, args: &[&str]) -> Output {
    common::passed(args, ris(dir, "person", args))
}

#[test]
fn a_watcher_sees_what_another_process_appends() {
    let dir = common::scratch("watch");
    ok(&dir, &["init"]);
    common::built::denylist(&dir);
    common::built::reconfigure(&dir, |written| {
        written.replace("phase_branches = true", "phase_branches = false")
    });
    ok(&dir, &["phase", "open", "watching"]);

    // A running watcher sees only what comes after it started. A replay
    // with `--once`, and a start beyond the log, are `cmd::log::watch`'s,
    // tested beside it.
    // Mutable by interface: `std::process::Child` Child::kill requires a mutable child handle.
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
}
