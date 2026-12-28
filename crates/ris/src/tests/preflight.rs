use super::*;

fn checks(toml: &str) -> ChecksConfig {
    ChecksConfig::parse(toml).unwrap()
}

fn runner(write: &[&str], network: &[&str]) -> RunnerConfig {
    RunnerConfig {
        write: write.iter().map(|s| (*s).to_owned()).collect(),
        network: network.iter().map(|s| (*s).to_owned()).collect(),
        ..RunnerConfig::default()
    }
}

/// The root for a check that gives no path, which looks for nothing
/// from it.
const HERE: &str = "";

/// A directory holding an executable named `name`, as a PATH. `test`
/// names the directory: each call gives a name no other call in this
/// file gives.
fn path_with(test: &str, name: &str) -> (PathBuf, String) {
    let dir = crate::scratch::dir(&format!("preflight-{test}"));
    std::fs::write(dir.join(name), "").unwrap();
    let p = dir.display().to_string();
    (dir, p)
}

#[test]
fn a_cargo_check_needs_its_caches_and_the_registry() {
    let c = checks("[checks.test]\ncommand = \"cargo test --workspace\"\n");
    let (_d, path) = path_with("cargo-check", "cargo");
    let missing = check(&c, &runner(&[], &[]), Some(&path), HERE.as_ref());
    assert_eq!(
        missing,
        vec![
            Missing::Write {
                tool: "cargo".into(),
                path: "~/.cargo/registry".into()
            },
            Missing::Write {
                tool: "cargo".into(),
                path: "~/.cargo/git".into()
            },
            Missing::Network {
                tool: "cargo".into(),
                host: "index.crates.io".into()
            },
            Missing::Network {
                tool: "cargo".into(),
                host: "static.crates.io".into()
            },
        ]
    );
    let text = render(&missing);
    assert!(
        text.contains("write = [\"~/.cargo/registry\", \"~/.cargo/git\"]"),
        "{text}"
    );
    assert!(
        text.contains("network = [\"index.crates.io\", \"static.crates.io\"]"),
        "{text}"
    );
    // A directory above the caches covers both; a wildcard, both hosts.
    assert!(
        check(
            &c,
            &runner(&["~/.cargo"], &["*.crates.io"]),
            Some(&path),
            HERE.as_ref()
        )
        .is_empty()
    );
    // A bare domain does not cover its subdomains.
    assert_eq!(
        check(
            &c,
            &runner(&["~/.cargo/**"], &["crates.io"]),
            Some(&path),
            HERE.as_ref()
        )
        .len(),
        2
    );
}

/// A program is looked for where its name says: a path where it is, a
/// bare name on PATH, and the cause given for one not found is the one
/// that applies.
#[test]
fn a_path_is_looked_for_where_it_says_and_a_bare_name_on_path() {
    let (dir, path) = path_with("where-looked-for", "tool");
    let there = dir.join("tool");
    let absent = dir.join("no-such-tool");
    assert!(on_path("tool", Some(&path)));
    assert!(!on_path("tool", None));
    // A path is found with no PATH at all, and is not looked for on one.
    assert!(on_path(there.to_str().unwrap(), None));
    assert!(!on_path(absent.to_str().unwrap(), Some(&path)));
    assert_eq!(not_found("no-such-tool"), "not on PATH");
    assert_eq!(not_found(absent.to_str().unwrap()), "not found");
    assert_eq!(not_found("tools/guard"), "not found");
}

#[test]
fn a_program_not_on_path_is_named() {
    let c = checks("[checks.lint]\ncommand = \"RUST_LOG=off nosuchtool --check\"\n");
    let (_d, path) = path_with("not-on-path", "cargo");
    assert_eq!(
        check(&c, &runner(&[], &[]), Some(&path), HERE.as_ref()),
        vec![Missing::Program {
            check: "lint".into(),
            program: "nosuchtool".into()
        }]
    );
}

/// A check that gives its program by a path has it looked for there,
/// from the repository's root, and never on PATH by its file name; the
/// report gives the cause that applies.
#[test]
fn a_path_a_check_names_is_looked_for_from_the_root() {
    let (root, path) = path_with("check-path", "absent.sh");
    std::fs::create_dir(root.join("tools")).unwrap();
    std::fs::write(root.join("tools/lint.sh"), "").unwrap();
    let none = runner(&[], &[]);
    let there = checks("[checks.lint]\ncommand = \"tools/lint.sh --all\"\n");
    assert!(check(&there, &none, Some(""), &root).is_empty());
    // A file of that name on PATH does not stand in for the path.
    let absent = checks("[checks.lint]\ncommand = \"tools/absent.sh\"\n");
    let missing = check(&absent, &none, Some(&path), &root);
    assert_eq!(
        missing,
        vec![Missing::Program {
            check: "lint".into(),
            program: "tools/absent.sh".into()
        }]
    );
    let said = render(&missing);
    assert!(
        said.contains("  check `lint` runs `tools/absent.sh`, which is not found; install it\n"),
        "{said}"
    );
    // Where a relative path is after a `cd` is not known without the
    // shell, so it is not looked for; a bare name still is.
    let moved = checks("[checks.lint]\ncommand = \"cd web && ./absent.sh\"\n");
    assert!(check(&moved, &none, Some(""), &root).is_empty());
    let bare = checks("[checks.lint]\ncommand = \"cd web && nosuchtool\"\n");
    let said = render(&check(&bare, &none, Some(""), &root));
    assert!(
        said.contains("  check `lint` runs `nosuchtool`, which is not on PATH; install it\n"),
        "{said}"
    );
}

/// The shell that runs a check reads a leading `~/` as the home
/// directory, so a program written with one is looked for there, from
/// whatever directory the check has moved to, and not under the root.
#[test]
fn a_path_under_the_home_directory_is_looked_for_there() {
    let (home, _path) = path_with("check-home", "lint");
    let root = crate::scratch::dir("preflight-check-home-root");
    let at_home = Some(home.as_path());
    assert!(found_from(&root, "~/lint", None, at_home));
    assert!(!found_from(&root, "~/absent", None, at_home));
    // The same words under the root do not stand in for the home's.
    std::fs::create_dir(root.join("~")).unwrap();
    std::fs::write(root.join("~/absent"), "").unwrap();
    assert!(!found_from(&root, "~/absent", None, at_home));
    // A program no shell reads keeps its tilde as written.
    assert!(!found_from(&home, "~/lint", None, None));
    // After a `cd` it is still looked for: it does not depend on the
    // directory, as a relative path does.
    let moved: Vec<String> = ["cd", "~/lint"].map(String::from).into();
    assert_eq!(own_program(&moved, at_home), Some(&moved[1]));
    assert_eq!(own_program(&moved, None), None);
}

#[test]
fn every_command_in_a_check_is_read() {
    assert_eq!(
        programs_in("cd web && npm ci | tee log; bin/env true"),
        ["cd", "npm", "tee", "bin/env"]
    );
    // A known tool is matched on the file name of what the check runs.
    assert_eq!(file_name("bin/npm"), "npm");
    assert_eq!(file_name("npm"), "npm");
    let c = checks("[checks.web]\ncommand = \"cd web && npm test\"\n");
    // `cd` is a builtin: `npm` is the program looked for.
    let (_d, path) = path_with("builtin", "npm");
    let missing = check(&c, &runner(&["~/.npm"], &[]), Some(&path), HERE.as_ref());
    assert_eq!(
        missing,
        vec![Missing::Network {
            tool: "npm".into(),
            host: "registry.npmjs.org".into()
        }]
    );
}

#[test]
fn a_check_with_no_known_tool_needs_nothing_but_its_program() {
    let c = checks("[checks.ok]\ncommand = \"make check\"\n");
    let (_d, path) = path_with("no-known-tool", "make");
    assert!(check(&c, &runner(&[], &[]), Some(&path), HERE.as_ref()).is_empty());
    // Nothing on PATH: `make` is listed.
    assert_eq!(
        check(&c, &runner(&[], &[]), Some(""), HERE.as_ref()).len(),
        1
    );
}

#[test]
fn covers_reads_home_and_absolute_paths_alike() {
    let home = Path::new("/h");
    assert!(covers("~/.cargo", "~/.cargo/registry", Some(home)));
    assert!(covers("/h/.cargo", "~/.cargo/registry", Some(home)));
    assert!(covers("~", "~/.npm", Some(home)));
    assert!(!covers("~/.cargo/registry", "~/.cargo/git", Some(home)));
    assert!(!covers("~/.car", "~/.cargo/git", Some(home)));
}
