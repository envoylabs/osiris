use super::*;

use crate::git_identity as identity;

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

/// An added line whose text begins with `++ ` reads in the diff as
/// `+++ `, the way a header names the new file. It is a line of its hunk
/// and is scanned as one: the file's name stays, and the line after it
/// keeps its number.
#[test]
fn an_added_line_that_reads_as_a_header_is_scanned_as_a_line() {
    let diff = format!(
        "diff --git a/notes.md b/notes.md\n\
             index 000..111 100644\n\
             --- a/notes.md\n\
             +++ b/notes.md\n\
             @@ -4,0 +5,3 @@\n\
             +++ {}\n\
             +-- fine\n\
             +see {}\n",
        key_canary(),
        path_canary()
    );
    let hit = |line, category| Hit {
        file: "notes.md".into(),
        line: Some(line),
        category,
    };
    assert_eq!(
        scan_diff(&diff, &Policy::default()),
        vec![
            hit(5, scan(&key_canary(), &Policy::default()).unwrap()),
            hit(7, Category::AbsolutePath),
        ]
    );
}

/// A diff of two files names each hit's own file, and numbers its line
/// in that file: the second file's header is not read as lines of the
/// first file's last hunk.
#[test]
fn a_diff_of_two_files_names_each_file() {
    let diff = format!(
        "diff --git a/src/a.rs b/src/a.rs\n\
             index 000..111 100644\n\
             --- a/src/a.rs\n\
             +++ b/src/a.rs\n\
             @@ -2,0 +3 @@\n\
             +let a = \"{path}\";\n\
             diff --git a/with space.md b/with space.md\n\
             new file mode 100644\n\
             index 000..222\n\
             --- /dev/null\n\
             +++ b/with space.md\t\n\
             @@ -0,0 +1,2 @@\n\
             +fine\n\
             +see {path}\n",
        path = path_canary()
    );
    let hit = |file: &str, line| Hit {
        file: file.into(),
        line: Some(line),
        category: Category::AbsolutePath,
    };
    assert_eq!(
        scan_diff(&diff, &Policy::default()),
        vec![hit("src/a.rs", 3), hit("with space.md", 2)]
    );
}

/// A git repository in a directory of the test's own, named in its
/// canonical form, with nothing committed: `ignored.txt` is ignored, by
/// the repository's own `.gitignore` and no excludes file of the
/// machine, and `new.md` and `ignored.txt` both hold a home path.
fn untracked_repo(name: &str) -> std::path::PathBuf {
    let dir = crate::scratch::dir(&format!("exits-{name}"));
    crate::git_apart::repository(|args| crate::git::git(&dir, args));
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

/// A commit with two parents is scanned for every line it adds to its
/// first: a line that neither parent holds, which the merge itself
/// wrote, gives a hit at its file and line, and so does a line the
/// second parent brought.
#[test]
fn a_merge_commit_is_scanned_against_its_first_parent() {
    let dir = crate::scratch::dir("exits-merge");
    let run = |args: &[&str]| crate::git::git(&dir, args).unwrap();
    crate::git_apart::repository(|args| crate::git::git(&dir, args));
    run(&["config", "user.name", identity::NAME]);
    run(&["config", "user.email", identity::EMAIL]);
    let commit = |file: &str, text: &str, message: &str| {
        std::fs::write(dir.join(file), text).unwrap();
        run(&["add", file]);
        run(&["commit", "-q", "--no-gpg-sign", "-m", message]);
    };
    commit("a.txt", "base\n", "base");
    run(&["checkout", "-q", "-b", "side"]);
    commit("b.txt", &format!("fine\n{}\n", key_canary()), "side");
    run(&["checkout", "-q", "main"]);
    commit("c.txt", "main\n", "main");
    run(&["merge", "-q", "--no-ff", "--no-commit", "side"]);
    commit(
        "a.txt",
        &format!("base\nsee {}\n", path_canary()),
        "merge side",
    );
    assert_eq!(
        run(&["rev-list", "--parents", "-1", "HEAD"])
            .split_whitespace()
            .count(),
        3,
        "the commit scanned has two parents"
    );

    let policy = Policy::default();
    let hit = |file: &str, category| Hit {
        file: file.into(),
        line: Some(2),
        category,
    };
    assert_eq!(
        scan_commit(&dir, "HEAD", "merge side", &policy).unwrap(),
        vec![
            hit("a.txt", Category::AbsolutePath),
            hit("b.txt", scan(&key_canary(), &policy).unwrap()),
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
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
