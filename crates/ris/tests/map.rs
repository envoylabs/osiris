//! `ris map` reads a phase's change set from git: the range of the open
//! phase's branch and of a closed phase's closing merge, each file's
//! status and line counts, its diff and the colours of its lines, over a
//! small fixture repository. What the document makes of what was read
//! (the nodes, the edges, each file's risk, its functions and marked
//! lines), its text, its list and its page are worked out from values in
//! `crates/ris/src/tests/map_fixture.rs`, on the same fixture.

use crate::common;
use common::built::git;
use common::ris;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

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

/// `ris --json <args>`'s data, as the person.
fn data(dir: &Path, args: &[&str]) -> Value {
    let all = [&["--json"][..], args].concat();
    let v: Value = serde_json::from_str(&ok(dir, "person", &all)).unwrap();
    v["data"].clone()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A one-package Rust repository on `main` with a project in it: a
/// library of three modules, a document that is a contract, and files
/// that are neither source nor contract.
fn setup(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-map-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    write(&dir, "Cargo.toml", "[package]\nname = \"fixture\"\n");
    write(&dir, "README.md", "a fixture\n");
    write(&dir, "docs/wire.md", "# The wire format\n\nOne frame.\n");
    write(
        &dir,
        "src/lib.rs",
        "pub mod old;\npub mod store;\npub mod wire;\n",
    );
    write(&dir, "src/old.rs", "pub fn gone() {}\n");
    write(
        &dir,
        "src/store.rs",
        "use std::fs;\n\nuse crate::wire::Frame;\n\npub fn save(_: Frame) {\n    let _ = fs::read(\"frames\");\n}\n",
    );
    write(&dir, "src/wire.rs", "pub struct Frame;\n// one\n");
    write(
        &dir,
        "tests/wire.rs",
        "use fixture::wire::Frame;\n\n#[test]\nfn frame() {\n    let _ = Frame;\n}\n",
    );
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init", "--local"]);
    // A check that passes, for the closing merge.
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        ) + "\n[map]\ncontracts = [\"docs/*.md\"]\n",
    )
    .unwrap();
    dir
}

/// The phase's work, committed on its branch: `wire.rs` modified,
/// `net.rs` added and declared, `old.rs` deleted, the contract document
/// extended, the README (not on the map) changed, and two test files
/// (left off the map) changed: one modified, one added.
fn work(dir: &Path) {
    git(dir, &["switch", "-q", "phase/P-1"]);
    write(dir, "src/wire.rs", "pub struct Frame;\n// two\n// three\n");
    write(
        dir,
        "src/net.rs",
        "use std::net::TcpStream;\n\nuse super::wire::Frame;\n\npub fn send(_: Frame, _: TcpStream) {}\n",
    );
    write(
        dir,
        "src/lib.rs",
        "pub mod net;\npub mod store;\npub mod wire;\n",
    );
    fs::remove_file(dir.join("src/old.rs")).unwrap();
    write(
        dir,
        "docs/wire.md",
        "# The wire format\n\nOne frame.\nSent over TCP.\n",
    );
    write(dir, "README.md", "a fixture, changed\n");
    write(
        dir,
        "tests/wire.rs",
        "use fixture::wire::Frame;\n\n#[test]\nfn frame() {\n    let _ = Frame;\n    let _ = Frame;\n}\n",
    );
    write(
        dir,
        "tests/net.rs",
        "use fixture::net::send;\n\n#[test]\nfn sends() {}\n",
    );
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "feat: send frames"]);
    git(dir, &["switch", "-q", "main"]);
}

fn node<'a>(doc: &'a Value, path: &str) -> &'a Value {
    doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["path"] == path)
        .unwrap_or_else(|| panic!("no node {path} in {doc}"))
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// The document a page embeds.
fn embedded(html: &str) -> Value {
    let open = "<script id=\"map-data\" type=\"application/json\">";
    let start = html.find(open).expect("the data element") + open.len();
    let end = start + html[start..].find("</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}

/// What git is read to say of the open phase before its work and after
/// it, of an auditor's judgement of a file it changed, and of the closed
/// phase, read from its closing merge.
#[test]
fn the_map_of_a_phase_is_read_from_git_while_it_is_open_and_once_it_is_closed() {
    let dir = setup("document");
    ok(&dir, "person", &["phase", "open", "send frames"]);
    let main = git(&dir, &["rev-parse", "main"]);

    // Before any work the phase's tip is where it left the main line:
    // every file is there, and none has changed.
    let before = data(&dir, &["map"]);
    assert_eq!(before["base"], json!(main), "{before}");
    assert_eq!(before["tip"], json!(main), "{before}");
    assert_eq!(before["totals"]["changed"], 0, "{before}");
    assert_eq!(node(&before, "src/old.rs")["status"], "unchanged");
    assert_eq!(before["diffs"], json!({}), "nothing changed: {before}");
    assert_eq!(before["colours"], json!({}), "nothing drawn: {before}");

    work(&dir);
    let tip = git(&dir, &["rev-parse", "phase/P-1"]);
    let doc = data(&dir, &["map"]);

    // The phase branch against where it left the main line, read from
    // git: the checkout is on main and has none of the work.
    assert_eq!(doc["phase"], "P-1");
    assert_eq!(doc["base"], json!(main));
    assert_eq!(doc["tip"], json!(tip));
    assert_eq!(doc["tip_ref"], "phase/P-1");
    assert!(!dir.join("src/net.rs").exists());

    // Each file's status and counts as git gives them; the test files
    // are counted, and named nowhere.
    let line = |path: &str| {
        let n = node(&doc, path);
        (
            n["status"].as_str().unwrap().to_owned(),
            n["added"].as_u64().unwrap(),
            n["removed"].as_u64().unwrap(),
        )
    };
    assert_eq!(line("src/wire.rs"), ("modified".to_owned(), 2, 1));
    assert_eq!(line("src/net.rs"), ("added".to_owned(), 5, 0));
    assert_eq!(line("src/old.rs"), ("deleted".to_owned(), 0, 1));
    assert_eq!(line("src/lib.rs"), ("modified".to_owned(), 1, 1));
    assert_eq!(line("src/store.rs"), ("unchanged".to_owned(), 0, 0));
    assert_eq!(line("docs/wire.md"), ("modified".to_owned(), 1, 0));
    assert_eq!(
        doc["totals"]["tests"],
        json!({ "files": 2, "changed": 2, "added": 5, "removed": 0 })
    );
    assert!(
        !doc.to_string().contains("tests/"),
        "no node, edge or diff names a test file: {doc}"
    );
    // The tip's text is read: a changed file's functions are found in it.
    assert_eq!(node(&doc, "src/net.rs")["functions"][0]["name"], "send");

    // Diffs: each changed node's unified diff between base and tip, by
    // path. An unchanged file has none, and neither has a file that is
    // not a node, whatever the phase did to it.
    assert_eq!(
        keys(&doc["diffs"]),
        [
            "docs/wire.md",
            "src/lib.rs",
            "src/net.rs",
            "src/old.rs",
            "src/wire.rs"
        ]
    );
    let diff = |path: &str| doc["diffs"][path].as_str().unwrap().to_owned();
    // The whole text of one, less the line that carries blob ids: the
    // file header, the hunk header, then context, removed and added
    // lines, each marked in its first column.
    let wire = diff("src/wire.rs");
    let lines: Vec<&str> = wire.lines().filter(|l| !l.starts_with("index ")).collect();
    assert_eq!(
        lines,
        [
            "diff --git a/src/wire.rs b/src/wire.rs",
            "--- a/src/wire.rs",
            "+++ b/src/wire.rs",
            "@@ -1,2 +1,3 @@",
            " pub struct Frame;",
            "-// one",
            "+// two",
            "+// three",
        ]
    );
    assert!(wire.ends_with("+// three\n"), "{wire}");
    // An added file is all additions, a deleted one all removals.
    let net = diff("src/net.rs");
    assert!(
        net.contains(
            "\n--- /dev/null\n+++ b/src/net.rs\n@@ -0,0 +1,5 @@\n+use std::net::TcpStream;\n"
        ),
        "{net}"
    );
    let old = diff("src/old.rs");
    assert!(
        old.ends_with("\n--- a/src/old.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-pub fn gone() {}\n"),
        "{old}"
    );
    // Colours: the spans of the lines a diff draws, read from git on
    // each side. A removed line is numbered and coloured in the file at
    // the base, an added or kept one in the file at the tip.
    let wire = &doc["colours"]["src/wire.rs"];
    assert_eq!(keys(&wire["old"]), ["2"], "{wire}");
    assert_eq!(wire["old"]["2"], json!([[0, 6, "comment"]]), "// one");
    assert_eq!(keys(&wire["new"]), ["1", "2", "3"], "{wire}");
    assert_eq!(wire["new"]["2"], json!([[0, 6, "comment"]]), "// two");
    assert_eq!(wire["new"]["3"], json!([[0, 8, "comment"]]), "// three");
    let frame = wire["new"]["1"].as_array().unwrap();
    assert!(frame.contains(&json!([0, 3, "keyword"])), "pub: {frame:?}");
    // A deleted file has only its old side, an added one only its new.
    let gone = &doc["colours"]["src/old.rs"];
    assert_eq!(keys(&gone["old"]), ["1"], "{gone}");
    assert_eq!(gone["new"], json!({}), "{gone}");
    assert_eq!(doc["colours"]["src/net.rs"]["old"], json!({}));
    // Only files the document draws code of are coloured.
    for path in keys(&doc["colours"]) {
        assert!(doc["diffs"].get(path).is_some(), "{path} has no diff");
    }

    // A diff's marked lines are the node's numbers.
    for n in doc["nodes"].as_array().unwrap() {
        let path = n["path"].as_str().unwrap();
        let Some(text) = doc["diffs"][path].as_str() else {
            assert_eq!(n["status"], "unchanged", "{path} has no diff");
            continue;
        };
        // Past the file header and the one hunk header these small
        // files have, whose own text begins with the old range.
        let hunk = text.split_once("\n@@ ").expect("a hunk").1;
        let body = hunk.split_once('\n').expect("the hunk's lines").1;
        let count = |mark: char| body.lines().filter(|l| l.starts_with(mark)).count() as u64;
        assert_eq!(count('+'), n["added"].as_u64().unwrap(), "{path}");
        assert_eq!(count('-'), n["removed"].as_u64().unwrap(), "{path}");
    }

    // An auditor's judgement is of a file the phase changed, as git
    // says: one it left alone is refused, and the refusal does not
    // repeat the path. A file it changed is judged, and the map
    // carries the judgement.
    let refused = ris(
        &dir,
        "wren",
        &[
            "audit",
            "--file",
            "src/store.rs",
            "--risk",
            "high",
            "--why",
            "why",
        ],
    );
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{err}");
    assert!(
        err.contains("P-1 has no changed file on the map at that path"),
        "{err}"
    );
    assert!(!err.contains("src/store.rs"), "{err}");
    let said = ok(
        &dir,
        "wren",
        &[
            "audit",
            "--file",
            "src/net.rs",
            "--risk",
            "high",
            "--why",
            "opens a socket with no timeout",
        ],
    );
    assert!(said.contains("src/net.rs judged high by wren"), "{said}");
    let judged = data(&dir, &["map"]);
    assert_eq!(
        node(&judged, "src/net.rs")["risk"]["judged"]["why"],
        "opens a socket with no timeout"
    );

    // The page goes to the file `ris map` with no flags puts it in,
    // which git ignores, so the checkout stays clean for the close; it
    // embeds the document whole.
    let page = dir.join(".osiris/map.html");
    ok(&dir, "person", &["map", "--html", page.to_str().unwrap()]);
    assert_eq!(git(&dir, &["status", "--porcelain"]), "", "ignored");
    assert_eq!(embedded(&fs::read_to_string(&page).unwrap()), judged);

    // Closing names the command, and the closed phase's map is read
    // from its closing merge: the same files with the same numbers,
    // the judgement kept.
    let closed = ok(
        &dir,
        "person",
        &["phase", "close", "--unreviewed", "--skip-reviews"],
    );
    assert!(
        closed.contains(
            "P-1's change set stays readable: `ris map P-1`, or `ris map P-1 --html <file>`"
        ),
        "{closed}"
    );
    assert!(
        git(&dir, &["branch", "--list", "phase/P-1"]).is_empty(),
        "the phase branch is gone"
    );
    let after = data(&dir, &["map"]);
    assert_eq!(after["phase"], "P-1");
    assert_eq!(after["tip_ref"], "the closing merge of P-1 on main");
    assert_eq!(after["tip"], json!(git(&dir, &["rev-parse", "main"])));
    assert_eq!(after["base"], judged["base"]);
    assert_eq!(after["nodes"], judged["nodes"]);
    assert_eq!(after["edges"], judged["edges"]);
    assert_eq!(after["diffs"], judged["diffs"]);
    assert_eq!(data(&dir, &["map", "P-1"]), after);

    // A phase that does not exist is said to be so.
    let none = ris(&dir, "person", &["map", "P-7"]);
    assert_eq!(none.status.code(), Some(1), "{none:?}");
    assert!(
        String::from_utf8_lossy(&none.stderr).contains("no phase P-7"),
        "{none:?}"
    );
}

#[test]
fn a_binary_file_s_diff_is_one_line_and_bytes_that_are_not_utf8_are_replaced() {
    let dir = setup("bytes");
    ok(&dir, "person", &["phase", "open", "odd files"]);
    git(&dir, &["switch", "-q", "phase/P-1"]);
    // A contract that is binary (it holds a NUL, which is how git
    // tells), and a source file with a Latin-1 byte, which is not
    // UTF-8 and is still text to git.
    fs::write(dir.join("docs/blob.md"), [0x89, b'B', 0, 1, 2, b'\n']).unwrap();
    fs::write(
        dir.join("src/latin.rs"),
        [&b"// caf"[..], &[0xE9], &b"\npub fn f() {}\n"[..]].concat(),
    )
    .unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "feat: odd files"]);
    git(&dir, &["switch", "-q", "main"]);

    let doc = data(&dir, &["map"]);

    // Binary: a node with no line counts, whose diff is the file
    // header and git's one line, with no hunk.
    let blob = node(&doc, "docs/blob.md");
    assert_eq!(
        (&blob["status"], &blob["added"], &blob["removed"]),
        (&json!("added"), &json!(0), &json!(0))
    );
    let diff = doc["diffs"]["docs/blob.md"].as_str().unwrap();
    let lines: Vec<&str> = diff.lines().filter(|l| !l.starts_with("index ")).collect();
    assert_eq!(
        lines,
        [
            "diff --git a/docs/blob.md b/docs/blob.md",
            "new file mode 100644",
            "Binary files /dev/null and b/docs/blob.md differ",
        ]
    );
    assert!(!diff.contains("@@"), "no hunk: {diff}");

    // Not UTF-8: the file is a node with its numbers, and in its diff
    // the byte is the replacement character, the lines around it whole.
    let latin = node(&doc, "src/latin.rs");
    assert_eq!(
        (&latin["status"], &latin["added"], &latin["removed"]),
        (&json!("added"), &json!(2), &json!(0))
    );
    let diff = doc["diffs"]["src/latin.rs"].as_str().unwrap();
    assert!(
        diff.ends_with("@@ -0,0 +1,2 @@\n+// caf\u{FFFD}\n+pub fn f() {}\n"),
        "{diff}"
    );
}
