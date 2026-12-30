//! The starter check: which check each project file gives, that none is
//! given for no project file or for two, and what the checks file says
//! of the choice.

use super::*;
use crate::config::ChecksConfig;

/// The table as this test expects it, so a row changed in the source
/// fails here.
const EXPECTED: [(&str, &str); 5] = [
    ("Cargo.toml", "cargo test --workspace"),
    ("package.json", "npm test"),
    ("go.mod", "go test ./..."),
    ("deps.edn", "clj -X:test"),
    ("project.clj", "lein test"),
];

#[test]
fn each_project_file_alone_gives_its_tool_s_test_command() {
    assert_eq!(TABLE.len(), EXPECTED.len());
    for (file, command) in EXPECTED {
        // A file the table does not list beside it changes nothing.
        let Starter::Fits(row) = chosen(&["README.md", file]) else {
            panic!("{file} alone gives a check");
        };
        assert_eq!((row.file, row.command), (file, command));
        let written = checks_file(&Starter::Fits(row));
        let parsed = ChecksConfig::parse(&written).unwrap();
        assert_eq!(parsed.checks.len(), 1, "{written}");
        assert_eq!(parsed.checks[CHECK].command, command);
        assert!(
            written.contains(&format!(
                "# `ris init` wrote this check because {file} is at the repository's\n# root."
            )),
            "{written}"
        );
    }
}

#[test]
fn a_command_that_needs_more_than_its_file_says_so_in_the_checks_file() {
    let Starter::Fits(npm) = chosen(&["package.json"]) else {
        panic!("package.json gives a check");
    };
    assert!(
        checks_file(&Starter::Fits(npm))
            .contains("# The command needs a `test` script under `scripts` in package.json.\n")
    );
    let Starter::Fits(cargo) = chosen(&["Cargo.toml"]) else {
        panic!("Cargo.toml gives a check");
    };
    assert!(!checks_file(&Starter::Fits(cargo)).contains("The command needs"));
}

#[test]
fn no_project_file_gives_no_check_and_a_commented_example() {
    for present in [&[][..], &["README.md", "Makefile"][..]] {
        assert_eq!(chosen(present), Starter::NoProjectFile);
    }
    let written = checks_file(&Starter::NoProjectFile);
    assert!(ChecksConfig::parse(&written).unwrap().checks.is_empty());
    assert!(
        written.contains(
            "# `ris init` wrote no check: the repository's root holds none of\n\
             # Cargo.toml, package.json, go.mod, deps.edn or project.clj.\n"
        ),
        "{written}"
    );
    // The example, uncommented, is a check.
    let filled = written
        .replace("# [checks.test]", "[checks.test]")
        .replace("# command = ", "command = ");
    assert_eq!(
        ChecksConfig::parse(&filled).unwrap().checks[CHECK].command,
        "make test"
    );
}

#[test]
fn two_project_files_give_no_check_and_the_file_lists_both() {
    // In the table's order, whatever order they are found in.
    let two = chosen(&["package.json", "Cargo.toml"]);
    assert_eq!(two, Starter::Several(vec!["Cargo.toml", "package.json"]));
    assert_eq!(
        chosen(&["deps.edn", "project.clj"]),
        Starter::Several(vec!["deps.edn", "project.clj"])
    );
    let written = checks_file(&two);
    assert!(ChecksConfig::parse(&written).unwrap().checks.is_empty());
    assert!(
        written.contains(
            "# `ris init` wrote no check: the repository's root holds\n\
             # Cargo.toml and package.json, and nothing says which the project is built with.\n"
        ),
        "{written}"
    );
}

/// The quickstart's table of project files and checks is the code's
/// table written a second time: each of its rows gives one row's file,
/// its command and what the command needs, in the code's words, and it
/// has no row the code has not.
#[test]
fn the_documentation_s_table_is_the_code_s() {
    let quickstart = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/quickstart.md"
    ))
    .unwrap();
    let documented: Vec<Vec<&str>> = quickstart
        .lines()
        .skip_while(|line| !line.starts_with("| project file"))
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.trim_matches('|').split('|').map(str::trim).collect())
        .collect();
    let stated: Vec<Vec<String>> = TABLE.iter().map(documented_row).collect();
    assert_eq!(documented, stated);
}

/// The cells of the documentation's row for a row of the table: the
/// file, and the command with what it needs after it.
fn documented_row(row: &Row) -> Vec<String> {
    let check = match row.needs {
        Some(needs) => format!("`{}`, which needs {needs}", row.command),
        None => format!("`{}`", row.command),
    };
    vec![format!("`{}`", row.file), check]
}

#[test]
fn the_files_are_looked_for_at_the_root_and_nowhere_below_it() {
    let dir = crate::scratch::dir("starter-check-at-root");
    assert_eq!(at_root(&dir), Starter::NoProjectFile);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/Cargo.toml"), "").unwrap();
    assert_eq!(at_root(&dir), Starter::NoProjectFile);
    std::fs::write(dir.join("go.mod"), "").unwrap();
    assert_eq!(at_root(&dir), chosen(&["go.mod"]));
    std::fs::write(dir.join("package.json"), "{}").unwrap();
    assert_eq!(
        at_root(&dir),
        Starter::Several(vec!["package.json", "go.mod"])
    );
    std::fs::remove_dir_all(dir).unwrap();
}
