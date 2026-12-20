//! `ris tool` on a project of the test's own, with a builder, an
//! auditor and an advisor, and tools that are shell commands run by the
//! test's `sh`.

use std::path::PathBuf;

use ris::project::{CliError, Project};
use ris_core::ids::{Actor, AgentName};

use super::{list, run};

/// Three tools: one that only reads and prints each argument it is
/// given, one that may change files, and one that fails.
const TOOLS: &str = "\
[tools.echo]
command = \"printf '<%s>'\"
about = \"prints each argument\"
reads_only = true

[tools.write]
command = \"printf 'wrote'\"
about = \"may change files\"

[tools.fail]
command = \"printf 'went wrong'; exit 4\"
about = \"fails\"
";

/// A project in a directory of the test's own, named in its canonical
/// form, with the seats rook (a builder), wren (an auditor) and owl (an
/// advisor), and `tools` as its tools file, if any.
fn project(name: &str, tools: Option<&str>) -> Project {
    let dir = std::env::temp_dir().join(format!("ris-tool-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir: PathBuf = std::fs::canonicalize(&dir).unwrap();
    Project::init(&dir, false).unwrap();
    std::fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [agents.rook]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.owl]\nrole = \"advisor\"\n",
    )
    .unwrap();
    if let Some(tools) = tools {
        std::fs::write(dir.join(".osiris/tools.toml"), tools).unwrap();
    }
    Project::open(&dir).unwrap()
}

fn seat(name: &str) -> Actor {
    Actor::Agent(AgentName(name.to_owned()))
}

/// The error of a run that the test expects to fail.
fn failed(ran: Result<ris::render::Output, CliError>) -> CliError {
    match ran {
        Ok(out) => panic!("the tool ran and printed {}", out.text),
        Err(e) => e,
    }
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

#[test]
fn a_tool_runs_by_name_with_its_arguments_and_what_it_printed_is_printed() {
    let p = project("runs", Some(TOOLS));
    // Each argument reaches the tool as one word, and the shell reads
    // none of them.
    let out = run(&p, &seat("rook"), "echo", &args(&["a b", "$HOME", "-x"])).unwrap();
    assert_eq!(out.text, "<a b><$HOME><-x>");
    assert_eq!(out.json["tool"], "echo");
    assert_eq!(out.json["output"], "<a b><$HOME><-x>");
    // It runs in the caller's worktree.
    let here = run(&p, &Actor::Person, "write", &[]).unwrap();
    assert_eq!(here.text, "wrote");
    std::fs::remove_dir_all(&p.root).unwrap();
}

#[test]
fn a_tool_that_fails_fails_with_what_it_printed() {
    let p = project("fails", Some(TOOLS));
    let why = failed(run(&p, &seat("rook"), "fail", &[])).to_string();
    assert_eq!(why, "tool fail exited 4; what it printed:\nwent wrong");
    std::fs::remove_dir_all(&p.root).unwrap();
}

#[test]
fn an_unknown_name_is_refused_with_the_names_there_are() {
    let p = project("unknown", Some(TOOLS));
    let why = failed(run(&p, &seat("rook"), "nope", &[])).to_string();
    assert_eq!(
        why,
        "refused: .osiris/tools.toml declares no tool named nope\n  \
         next: the tools are echo, fail, write; `ris tool` lists them with what each is for"
    );
    std::fs::remove_dir_all(&p.root).unwrap();
}

#[test]
fn an_auditor_and_an_advisor_run_a_tool_that_only_reads_and_are_refused_one_that_may_write() {
    let p = project("roles", Some(TOOLS));
    for reader in ["wren", "owl"] {
        let ran = run(&p, &seat(reader), "echo", &args(&["x"])).unwrap();
        assert_eq!(ran.text, "<x>", "{reader}");
        let refused = failed(run(&p, &seat(reader), "write", &[]));
        assert!(
            matches!(&refused, CliError::RoleForbids { seat, .. } if seat == reader),
            "{reader}: {refused}"
        );
        assert!(
            refused
                .to_string()
                .contains("does not run a tool that may change files"),
            "{refused}"
        );
    }
    assert_eq!(run(&p, &seat("rook"), "write", &[]).unwrap().text, "wrote");
    std::fs::remove_dir_all(&p.root).unwrap();
}

#[test]
fn the_list_names_each_tool_with_what_it_is_for_and_a_project_with_no_file_has_none() {
    let p = project("list", Some(TOOLS));
    let out = list(&p).unwrap();
    assert_eq!(
        out.text,
        "the project's tools, from .osiris/tools.toml; run one with `ris tool <name> [arguments]`\n  \
         echo  prints each argument (reads only)\n  \
         fail  fails\n  \
         write  may change files"
    );
    assert_eq!(out.json["tools"][0]["reads_only"], true);
    assert_eq!(out.json["tools"][2]["reads_only"], false);
    std::fs::remove_dir_all(&p.root).unwrap();

    let none = project("none", None);
    let out = list(&none).unwrap();
    assert!(
        out.text.starts_with("the project declares no tools"),
        "{}",
        out.text
    );
    assert_eq!(out.json["tools"], serde_json::json!([]));
    let why = failed(run(&none, &Actor::Person, "echo", &[])).to_string();
    assert!(why.contains("the project declares no tools"), "{why}");
    std::fs::remove_dir_all(&none.root).unwrap();
}
