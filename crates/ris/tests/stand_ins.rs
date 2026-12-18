//! A test's stand-in for a program is made by `common::stand_in`: a
//! link to the one committed stand-in, with the test's script beside
//! it. No test makes a file executable and has it run, since the
//! operating system holds back the first run of a program file it has
//! not run before (`tests/common/stand_in.rs` has the figures). The
//! helper is tested here, and the test sources are read for a change of
//! a file's permissions made anywhere but where this file names.

use crate::common;
use common::Run;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// A directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-stand-ins-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(&dir).unwrap()
}

#[test]
fn a_stand_in_runs_its_script_with_what_it_was_given_and_takes_a_new_script() {
    let dir = scratch("runs");
    let program = dir.join("a-tool");
    common::stand_in(
        &program,
        "for a in \"$@\"; do printf 'ARG %s\\n' \"$a\"; done\nprintf 'SAYS %s\\n' \"$SAID\"\nexit 3\n",
    );
    let run = || {
        Command::new(&program)
            .args(["one", "two words"])
            .env("SAID", "from the test")
            .run()
    };
    let out = run();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ARG one\nARG two words\nSAYS from the test\n"
    );
    // Found by its name on PATH, as `ris` finds an agent tool.
    let by_name = Command::new("a-tool").env("PATH", &dir).run();
    assert_eq!(by_name.status.code(), Some(3));

    // The program is a link, and nothing the test wrote is executable.
    assert!(fs::symlink_metadata(&program).unwrap().is_symlink());
    use std::os::unix::fs::PermissionsExt;
    let script = fs::metadata(dir.join("a-tool.sh")).unwrap();
    assert_eq!(script.permissions().mode() & 0o111, 0);

    // Given again, the stand-in does what the new script says.
    common::stand_in(&program, "echo changed\n");
    let out = run();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "changed\n");
    let _ = fs::remove_dir_all(&dir);
}

/// The names that change a file's permissions.
const CHANGES: [&str; 2] = ["set_permissions", "set_mode"];

/// The test files that change a file's permissions, each with why: none
/// of them makes a program to run.
const PERMITTED: [(&str, &str); 1] = [(
    "width.rs",
    "takes away and gives back the right to write a directory and a rules file",
)];

/// The lines of `source` that change a file's permissions: a call of
/// one of [`CHANGES`], however it is named.
fn permission_changes(source: &str) -> Vec<usize> {
    common::calls(source)
        .iter()
        .filter(|call| CHANGES.contains(&call.name.as_str()))
        .map(|call| call.line)
        .collect()
}

#[test]
fn the_reading_finds_a_change_of_permissions() {
    let planted = r#"
fn a(path: &Path) {
    fs::write(path, "exit 0\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    file.set_permissions(perms).unwrap();
    perms.set_mode(0o755);
}

fn b() {
    // fs::set_permissions(path, perms) in a comment is not a call.
    let s = "file.set_permissions(perms)";
    common::stand_in(path, "exit 0\n");
    let mode = meta.permissions().mode();
}
"#;
    assert_eq!(permission_changes(planted), [4, 5, 6]);
}

#[test]
fn no_test_makes_a_file_executable() {
    let tests = common::tests_dir();
    let files = common::test_sources();
    assert!(files.len() > 1, "the test sources are read");
    let changing: Vec<(String, Vec<usize>)> = files
        .iter()
        .map(|file| {
            let name = file.strip_prefix(&tests).unwrap().display().to_string();
            (name, permission_changes(&fs::read_to_string(file).unwrap()))
        })
        .filter(|(_, lines)| !lines.is_empty())
        .collect();
    let permitted = |name: &str| PERMITTED.iter().any(|(file, _)| *file == name);
    let found: Vec<String> = changing
        .iter()
        .filter(|(name, _)| !permitted(name))
        .flat_map(|(name, lines)| lines.iter().map(move |line| format!("tests/{name}:{line}")))
        .collect();
    assert!(
        found.is_empty(),
        "changes a file's permissions; a stand-in for a program is made with common::stand_in, \
         and a file that changes permissions for another reason is named in PERMITTED with \
         the reason: {found:?}"
    );
    // The list names only files that still do.
    for (file, why) in PERMITTED {
        assert!(
            changing.iter().any(|(name, _)| name == file),
            "tests/{file} no longer changes a file's permissions ({why}); take it out of PERMITTED"
        );
    }
}
