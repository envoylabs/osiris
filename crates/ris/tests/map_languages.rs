//! `ris map` over a git range of a project that is not Rust: the
//! TypeScript fixture kept in `tests/fixtures/map` is committed in two
//! steps and mapped over the range between them, which is read from git
//! in any repository, a project or not. How the files of each language
//! connect, and which are tests, is worked out from the fixtures' files
//! as values in `crates/ris/src/tests/map_fixture.rs`.

use crate::common;
use common::Run;
use common::built::git;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

/// `ris` as anyone at all: outside a project no seat is needed.
fn anyone(dir: &Path, args: &[&str]) -> Output {
    common::ris_command(dir, None).args(args).run()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = anyone(dir, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn map(dir: &Path, range: &str) -> Value {
    let out = ok(dir, &["--json", "map", range]);
    common::validate_output(&["map"], &out);
    serde_json::from_str::<Value>(&out).unwrap()["data"].clone()
}

fn copy(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

/// The fixture for `language` in a repository of its own: every file
/// but `later` committed first, then `later` in a second commit.
fn repository(name: &str, language: &str, later: &[&str]) -> PathBuf {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/map")
        .join(language);
    let dir = std::env::temp_dir().join(format!("ris-map-languages-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // Named in its canonical form: the temporary directory may be
    // reached through a link.
    let dir = dir.canonicalize().unwrap();
    copy(&fixture, &dir);
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "-A"]);
    for path in later {
        git(&dir, &["rm", "-q", "--cached", path]);
    }
    git(&dir, &["commit", "-q", "-m", "base"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "the change"]);
    dir
}

#[test]
fn a_range_is_read_in_a_project_and_out_of_one() {
    let dir = repository("range", "typescript", &["src/net.ts"]);
    // Out of a project: the range's ends read from git, no phase, and
    // the file the second commit added, with its lines.
    let outside = map(&dir, "HEAD~1..HEAD");
    assert_eq!(outside["phase"], Value::Null);
    assert_eq!(outside["tip_ref"], "HEAD~1..HEAD");
    assert_eq!(outside["base"], json!(git(&dir, &["rev-parse", "HEAD~1"])));
    assert_eq!(outside["tip"], json!(git(&dir, &["rev-parse", "HEAD"])));
    let net = outside["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["path"] == "src/net.ts")
        .expect("the added file is a node");
    assert_eq!(
        (&net["status"], &net["added"]),
        (&json!("added"), &json!(6))
    );
    // `A...B` is the same here, where HEAD~1 is where the two met, and
    // `A..` reads to HEAD; the text names the range.
    assert_eq!(map(&dir, "HEAD~1...HEAD")["nodes"], outside["nodes"]);
    let text = ok(&dir, &["map", "HEAD~1.."]);
    assert!(
        text.starts_with("HEAD~1..: 1 of 5 source file(s) changed (+6 -0)"),
        "{text}"
    );
    assert!(text.contains("src/net.ts (added)  [network]"), "{text}");

    // What is not a commit is said to be so.
    let bad = anyone(&dir, &["map", "nowhere..HEAD"]);
    assert_eq!(bad.status.code(), Some(1), "{bad:?}");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("`nowhere` is not a commit"),
        "{bad:?}"
    );

    // In a project, as the person: the same document, with no phase.
    // The project is not committed, so the commits are those mapped
    // above.
    let out = anyone(&dir, &["init", "--local"]);
    assert!(out.status.success(), "{out:?}");
    let inside = common::ris(&dir, "person", &["--json", "map", "HEAD~1..HEAD"]);
    assert!(inside.status.success(), "{inside:?}");
    let inside: Value = serde_json::from_slice(&inside.stdout).unwrap();
    assert_eq!(inside["data"]["phase"], Value::Null);
    assert_eq!(inside["data"]["edges"], outside["edges"]);
    let _ = fs::remove_dir_all(&dir);
}
