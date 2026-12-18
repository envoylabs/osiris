//! `ris item supersede`: the person replaces an item nobody has started;
//! the old one leaves `ris ready` for good and what depended on it waits
//! on the replacement.

use crate::common;
use common::ris;
use std::fs;
use std::path::Path;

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

#[test]
fn a_superseded_item_leaves_ready_and_its_dependents_wait_on_the_replacement() {
    let dir = std::env::temp_dir().join(format!("ris-supersede-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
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
    ok(&dir, "person", &["phase", "open", "supersede"]);
    ok(&dir, "person", &["item", "add", "the old goal"]);
    ok(&dir, "person", &["item", "add", "the new goal"]);
    ok(
        &dir,
        "person",
        &["item", "add", "built on it", "--depends", "I-1"],
    );

    let r = ris(&dir, "heron", &["item", "supersede", "I-1", "--by", "I-2"]);
    assert_eq!(r.status.code(), Some(2), "an agent is refused");
    assert!(String::from_utf8_lossy(&r.stderr).contains("only the person"));

    assert_eq!(
        ok(&dir, "person", &["item", "supersede", "i1", "--by", "I2"]).trim(),
        "I-1 superseded by I-2"
    );
    let ready = ok(&dir, "person", &["ready"]);
    assert!(!ready.contains("the old goal"), "{ready}");
    assert!(ready.contains("I-2"), "{ready}");
    assert!(!ready.contains("I-3"), "I-3 now waits on I-2: {ready}");
    assert!(ok(&dir, "person", &["show", "I-1"]).contains("superseded by: I-2"));
    assert!(ok(&dir, "person", &["show", "I-3"]).contains("waiting on I-2"));
    assert!(ok(&dir, "person", &["report"]).contains("(by I-2)"));

    // Final: it cannot be claimed or superseded again, and nothing can
    // be replaced by it.
    assert_eq!(ris(&dir, "heron", &["claim", "I-1"]).status.code(), Some(2));
    assert_eq!(
        ris(&dir, "person", &["item", "supersede", "I-1", "--by", "I-3"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        ris(&dir, "person", &["item", "supersede", "I-3", "--by", "I-1"])
            .status
            .code(),
        Some(2)
    );
}
