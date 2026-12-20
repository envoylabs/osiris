//! `ris seat add`: a seat the person adds works at once, as the next
//! `ris` run reads the file. What `ris seat add`, `set`, `allow` and
//! `name-runners` write, refuse and record is their functions', tested
//! beside them (`crates/ris/src/cmd/tests/seat.rs`).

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
fn a_seat_the_person_adds_works_at_once() {
    let dir = std::env::temp_dir().join(format!("ris-seat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, "person", &["init"]);
    let config = dir.join(".osiris/config.toml");
    ok(
        &dir,
        "person",
        &["seat", "add", "rook", "--role", "builder"],
    );
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "confirm_empty_denylist = true\ndenylist = []",
        ),
    )
    .unwrap();
    ok(&dir, "person", &["phase", "open", "seats"]);
    ok(&dir, "person", &["item", "add", "a task"]);
    assert!(ok(&dir, "rook", &["claim", "I-1"]).contains("I-1"));
}
