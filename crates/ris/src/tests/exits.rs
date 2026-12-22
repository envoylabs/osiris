use super::*;

// Canaries are assembled at runtime so that no secret-shaped literal
// sits in the tree: the exit scan would rightly refuse the commit
// that added it. The assembly is the contortion the no-exceptions
// rule costs; it is confined to test fixtures.
fn path_canary() -> String {
    ["/Us", "ers/someone/x.rs"].concat()
}

fn key_canary() -> String {
    ["AKIA", "IOSFODNN7EXAMPLE"].concat()
}

#[test]
fn added_lines_are_scanned_with_their_file_and_line() {
    let diff = format!(
        "diff --git a/src/a.rs b/src/a.rs\n\
             index 000..111 100644\n\
             --- a/src/a.rs\n\
             +++ b/src/a.rs\n\
             @@ -10,0 +11,2 @@ fn f() {{\n\
             +    let fine = 1;\n\
             +    let path = \"{}\";\n\
             @@ -20 +22 @@\n\
             -    let old = \"{}\";\n\
             +    let newer = 2;\n",
        path_canary(),
        key_canary()
    );
    let hits = scan_diff(&diff, &Policy::default());
    assert_eq!(
        hits,
        vec![Hit {
            file: "src/a.rs".into(),
            line: Some(12),
            category: Category::AbsolutePath,
        }],
        "the removed key is not scanned; the added path is"
    );
    assert!(
        !hits[0].to_string().contains("someone"),
        "the match is not echoed"
    );
}

/// A repository the machine's git configuration does not reach, from
/// the file the program's tests use too, so that both are stated once.
#[path = "git_apart.rs"]
mod apart;

/// A git repository in a directory of the test's own, named in its
/// canonical form, with nothing committed: `ignored.txt` is ignored, by
/// the repository's own `.gitignore` and no excludes file of the
/// machine, and `new.md` and `ignored.txt` both hold a home path.
fn untracked_repo(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-exits-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    apart::repository(|args| crate::git::git(&dir, args));
    std::fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
    std::fs::write(dir.join("README"), "base\n").unwrap();
    let canary = format!("see {}", path_canary());
    std::fs::write(dir.join("new.md"), &canary).unwrap();
    std::fs::write(dir.join("ignored.txt"), &canary).unwrap();
    dir
}

/// `ris scan` reads an untracked file, named or not; an ignored file
/// only when it is named; and refuses a named path that is not there,
/// so a typo is not reported clean.
#[test]
fn the_scan_reads_untracked_files_and_an_ignored_file_only_when_named() {
    let dir = untracked_repo("files");
    let names = |paths: &[&str]| {
        let paths: Vec<String> = paths.iter().map(|s| (*s).to_owned()).collect();
        files_to_scan(&dir, &paths)
    };
    let hit_in = |files: &[String]| -> Vec<String> {
        scan_files(&dir, files, &Policy::default())
            .unwrap()
            .iter()
            .map(|h| h.file.clone())
            .collect()
    };

    let named = names(&["new.md"]).unwrap();
    assert_eq!(named, ["new.md"], "a new, untracked file is read");
    assert_eq!(hit_in(&named), ["new.md"]);

    let whole = names(&[]).unwrap();
    assert!(
        whole.contains(&"new.md".to_owned()),
        "the whole-tree scan reads untracked files too: {whole:?}"
    );
    assert!(
        !whole.contains(&"ignored.txt".to_owned()),
        "an ignored file is not read unless named: {whole:?}"
    );
    assert_eq!(hit_in(&whole), ["new.md"]);

    let ignored = names(&["ignored.txt"]).unwrap();
    assert_eq!(
        ignored,
        ["ignored.txt"],
        "a named file is read even if ignored"
    );
    let hits = scan_files(&dir, &ignored, &Policy::default()).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(
        !hits[0].to_string().contains("someone"),
        "the match is not echoed"
    );

    std::fs::create_dir_all(dir.join("empty")).unwrap();
    assert!(names(&["empty"]).unwrap().is_empty());

    match names(&["no-such-file.md"]) {
        Err(CliError::Other(why)) => assert!(
            why.starts_with("no-such-file.md: no such file or directory"),
            "{why}"
        ),
        other => panic!("expected a missing path to be refused, got {other:?}"),
    }
}

#[test]
fn messages_and_files_are_scanned_by_line() {
    let policy = Policy::new(["Example Person"]);
    let hits = scan_lines(
        "commit message",
        "feat: x\n\nReviewed with example person.\n",
        &policy,
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, Some(3));
    assert_eq!(hits[0].category, Category::Denylisted);
    assert!(scan_lines("f", "nothing here\n", &policy).is_empty());
}
