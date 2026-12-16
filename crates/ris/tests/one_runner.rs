//! The tests run `ris` through one helper (`common::ris_command`,
//! `common::ris`), so what reaches it from the environment is decided
//! in one place. The test sources are read for a test that builds a
//! command of its own for the program under test.

mod common;

/// Whether `node` names the program under test outside the helper: an
/// `env!` of `CARGO_BIN_EXE_ris`, or a `Command::new` whose argument
/// holds the helper's constant (`RIS`, `common::RIS`), bare or wrapped,
/// as in `Path::new(common::RIS)`. The constant passed as a value
/// elsewhere, such as an env var or a path, is not a command and passes.
/// A binding (`let p = common::RIS;` then `Command::new(p)`) is out of
/// reach of a reading of syntax alone.
fn names_it(node: tree_sitter::Node, source: &str) -> bool {
    let text = |n: tree_sitter::Node| &source[n.byte_range()];
    match node.kind() {
        "macro_invocation" => {
            node.child_by_field_name("macro")
                .is_some_and(|m| text(m).rsplit("::").next() == Some("env"))
                && text(node).contains("CARGO_BIN_EXE_ris")
        }
        "call_expression" => {
            let new_command = node.child_by_field_name("function").is_some_and(|f| {
                let t = text(f);
                t == "Command::new" || t.ends_with("::Command::new")
            });
            new_command
                && node
                    .child_by_field_name("arguments")
                    .is_some_and(|a| holds_the_constant(a, source))
        }
        _ => false,
    }
}

/// Whether `node`, or any node within it, is the helper's constant: the
/// identifier `RIS`, alone or as the last part of a path.
fn holds_the_constant(node: tree_sitter::Node, source: &str) -> bool {
    let is_it = match node.kind() {
        "identifier" => &source[node.byte_range()] == "RIS",
        "scoped_identifier" => node
            .child_by_field_name("name")
            .is_some_and(|n| &source[n.byte_range()] == "RIS"),
        _ => false,
    };
    let mut cursor = node.walk();
    is_it
        || node
            .named_children(&mut cursor)
            .any(|c| holds_the_constant(c, source))
}

/// The lines of `source` that name the program under test outside the
/// helper ([`names_it`]). Text inside a string or a comment is not code
/// and is not read.
fn names_the_program(source: &str) -> Vec<usize> {
    let tree = common::parse_rust(source);
    let mut cursor = tree.walk();
    let mut stack = vec![tree.root_node()];
    let mut found = Vec::new();
    while let Some(node) = stack.pop() {
        if names_it(node, source) {
            found.push(node.start_position().row + 1);
        }
        stack.extend(node.children(&mut cursor));
    }
    found.sort_unstable();
    found
}

/// The reading finds each place the program is named, and passes over
/// what only looks like one.
#[test]
fn the_reading_finds_the_program_named() {
    let planted = r#"
fn a(dir: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_ris")).current_dir(dir).run();
    let bin = Path::new(std::env!("CARGO_BIN_EXE_ris"));
}

fn b() {
    // Command::new(env!("CARGO_BIN_EXE_ris")) in a comment is not code.
    let s = "env!(\"CARGO_BIN_EXE_ris\")";
    let other = env!("CARGO_PKG_NAME");
    let out = common::ris(dir, "heron", &["ready"]);
}

fn c(dir: &Path) {
    let out = Command::new(common::RIS).current_dir(dir).run();
    let out = std::process::Command::new(RIS).run();
    let out = Command::new(Path::new(common::RIS)).run();
    let out = Command::new(common::RIS.to_string()).run();
    let out = Command::new(PathBuf::from(RIS)).run();
    let out = Command::new(Path::new(common::RISKY)).run();
    let under_test = common::program_command(Path::new(common::RIS), dir, None);
    let close = common::ris_command(dir, None).env("RIS_UNDER_TEST", common::RIS);
    let same = fs::canonicalize(common::RIS).unwrap();
    let git = Command::new("git").run();
}
"#;
    assert_eq!(names_the_program(planted), [3, 4, 15, 16, 17, 18, 19]);
}

#[test]
fn no_test_runs_ris_outside_the_helper() {
    let tests = common::tests_dir();
    let helper = tests.join("common").join("ris.rs");
    let files = common::test_sources();
    assert!(files.len() > 1, "the test sources are read");
    let found: Vec<String> = files
        .iter()
        .filter(|f| **f != helper)
        .flat_map(|file| {
            let source = std::fs::read_to_string(file).unwrap();
            let name = file.strip_prefix(&tests).unwrap().display().to_string();
            names_the_program(&source)
                .into_iter()
                .map(move |line| format!("tests/{name}:{line}"))
        })
        .collect();
    assert!(
        found.is_empty(),
        "builds a command for the program under test; run it with \
         common::ris_command, common::program_command or common::ris \
         (common::RIS is for a value, such as an env var or a path, \
         never for a Command of a test's own):\n  {}",
        found.join("\n  ")
    );
}
