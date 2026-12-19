use std::io::Write;
use std::path::{Path, PathBuf};

use super::*;

/// A directory of the test's own, named in its canonical form.
fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-whole-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_file_is_written_beside_where_it_goes_under_a_name_of_the_process_s_own() {
    assert_eq!(
        fresh_name(Path::new("runs/exit"), 42),
        Path::new("runs/.exit.42")
    );
    assert_ne!(
        fresh_name(Path::new("runs/exit"), 42),
        fresh_name(Path::new("runs/exit"), 43)
    );
}

#[test]
fn a_file_put_whole_replaces_what_was_there_and_leaves_nothing_beside_it() {
    let dir = dir("put");
    let path = dir.join("exit");
    put(&path, b"1").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"1");
    put(&path, b"0").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"0");
    assert_eq!(names(&dir), ["exit"]);
}

/// A file that is to be in place already locked is locked while it is
/// still under its own name, and the lock is held through the file
/// returned.
#[test]
fn a_file_filled_and_locked_before_it_is_in_place_arrives_locked() {
    let dir = dir("locked");
    let path = dir.join("holder");
    let file = put_with(&path, |file| {
        file.lock()?;
        (&*file).write_all(b"heron")
    })
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"heron");
    assert_eq!(crate::lock::owned(&path), Some(true));
    crate::lock::let_go(file).unwrap();
    assert_eq!(crate::lock::owned(&path), Some(false));
}

/// Nothing is put in place when the file could not be filled.
#[test]
fn a_file_that_could_not_be_filled_is_not_put_in_place() {
    let dir = dir("unfilled");
    let path = dir.join("exit");
    let failed = put_with(&path, |_| Err(std::io::Error::other("no")));
    assert!(failed.is_err());
    assert!(!path.exists());
}
