//! `ris tool` on a project of the test's own, with a builder, an
//! auditor and an advisor, and tools that are shell commands run by the
//! test's `sh`.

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
    let p = crate::cmd::own::project(&format!("tool-{name}"));
    if let Some(tools) = tools {
        std::fs::write(p.root.join(".osiris/tools.toml"), tools).unwrap();
    }
    crate::cmd::own::seated(
        &p,
        "[agents.rook]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.owl]\nrole = \"advisor\"\n",
    )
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
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// A tool that prints a file of the directory it runs in.
const HERE: &str = "\
[tools.here]
command = \"cat here.txt\"
about = \"prints a file of the directory it runs in\"
reads_only = true
";

#[test]
fn a_tool_runs_in_the_worktree_of_its_caller() {
    let p = project("here", Some(HERE));
    crate::cmd::own::git_repo(&p);
    std::fs::write(p.root.join("base.txt"), "base\n").unwrap();
    crate::cmd::own::commit(&p, &["base.txt"], "a commit to branch from");
    let worktree = crate::cmd::own::dir("tool-here-rook");
    ris::git::git(
        &p.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "rook",
            worktree.to_str().unwrap(),
        ],
    )
    .unwrap();
    let there = Project::open_in(&p.root, &worktree).unwrap();
    // Each checkout holds a file of the name the tool reads, and they
    // differ, so that what is printed says where the tool ran.
    std::fs::write(p.root.join("here.txt"), "the main checkout").unwrap();
    std::fs::write(worktree.join("here.txt"), "the worktree").unwrap();
    let ran = |p: &Project| run(p, &Actor::Person, "here", &[]).unwrap().text;
    assert_eq!(ran(&there), "the worktree");
    assert_eq!(ran(&p), "the main checkout");
    std::fs::remove_dir_all(&worktree).unwrap();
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

/// A tool that runs a script of the repository, and says so.
const SCRIPTED: &str = "\
[tools.script]
command = \"sh tools/script.sh\"
about = \"runs a script\"
runs = [\"tools/script.sh\"]
";

#[test]
fn a_seat_is_refused_a_tool_whose_script_its_worktree_holds_changed() {
    let p = project("script", Some(SCRIPTED));
    let git = |args: &[&str]| ris::git::git(&p.root, args).unwrap();
    crate::cmd::own::git_repo(&p);
    std::fs::write(p.root.join("README"), "a project\n").unwrap();
    crate::cmd::own::commit(&p, &["README"], "start");
    git(&["branch", "phase/P-1"]);
    crate::cmd::own::open(&p, "tools");
    let script = p.root.join("tools/script.sh");
    let by = |actor: &Actor| {
        run(&p, actor, "script", &[])
            .map(|out| out.text)
            .map_err(|e| e.to_string())
    };
    let refused = Err(
        "refused: tool script runs tools/script.sh, which your worktree does not hold as phase/P-1 does\n  \
         next: a change to a tool's files runs through `ris tool` once it has merged; \
         to run the tool now, put each file back as phase/P-1 has it"
            .to_owned(),
    );
    // Not yet on the phase's branch: refused, as missing there.
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "printf merged\n").unwrap();
    assert_eq!(by(&seat("rook")), refused);
    // Merged: it runs.
    crate::cmd::own::commit(&p, &["tools/script.sh"], "the script");
    git(&["branch", "-f", "phase/P-1", "HEAD"]);
    assert_eq!(by(&seat("rook")), Ok("merged".to_owned()));
    // Changed and not committed: refused, and the change is not run.
    std::fs::write(&script, "printf changed\n").unwrap();
    assert_eq!(by(&seat("rook")), refused);
    // Committed on a branch of the seat's own and not merged: refused.
    git(&["checkout", "-q", "-b", "rook"]);
    crate::cmd::own::commit(&p, &["tools/script.sh"], "the change");
    assert_eq!(by(&seat("rook")), refused);
    // Removed from the worktree: refused.
    std::fs::remove_file(&script).unwrap();
    assert_eq!(by(&seat("rook")), refused);
    // The person runs the worktree's copy, as they run anything.
    std::fs::write(&script, "printf changed\n").unwrap();
    assert_eq!(by(&Actor::Person), Ok("changed".to_owned()));
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// A tool that only reads, and runs a script of the repository.
const LOOKS: &str = "\
[tools.look]
command = \"sh tools/look.sh\"
about = \"runs a script that only reads\"
reads_only = true
runs = [\"tools/look.sh\"]
";

#[test]
fn a_seat_with_no_worktree_runs_a_script_as_the_checkout_it_runs_in_has_it_committed() {
    let p = project("reader", Some(LOOKS));
    let git = |args: &[&str]| ris::git::git(&p.root, args).unwrap();
    crate::cmd::own::git_repo(&p);
    let script = p.root.join("tools/look.sh");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "printf main\n").unwrap();
    crate::cmd::own::commit(&p, &["tools/look.sh"], "the script");
    git(&["branch", "phase/P-1"]);
    crate::cmd::own::open(&p, "tools");
    // The phase changes the script, and the main checkout stays behind
    // the phase's branch, as it does until the phase closes.
    git(&["checkout", "-q", "-b", "rook"]);
    std::fs::write(&script, "printf phase\n").unwrap();
    crate::cmd::own::commit(&p, &["tools/look.sh"], "the change");
    git(&["branch", "-f", "phase/P-1", "HEAD"]);
    git(&["checkout", "-q", "main"]);
    let by = |name: &str| {
        run(&p, &seat(name), "look", &[])
            .map(|out| out.text)
            .map_err(|e| e.to_string())
    };
    // An auditor and an advisor run the copy committed where they run.
    for reader in ["wren", "owl"] {
        assert_eq!(by(reader), Ok("main".to_owned()), "{reader}");
    }
    // A seat that writes is held to the phase's branch, there as in a
    // worktree of its own.
    let builder = by("rook").unwrap_err();
    assert!(
        builder.contains("which your worktree does not hold as phase/P-1 does"),
        "{builder}"
    );
    // Changed there and not committed, or missing there (as a script the
    // phase added is until the close): refused, with a next step for a
    // seat that cannot write.
    let refused = Err(
        "refused: tool look runs tools/look.sh, which the checkout you run in does not hold \
         as main has it committed\n  \
         next: go on without the tool: you never write to the tree, and that checkout is the \
         person's; the tool runs for you once each file is there as main has it, and \
         a file the open phase added is there once the phase has closed"
            .to_owned(),
    );
    std::fs::write(&script, "printf changed\n").unwrap();
    assert_eq!(by("wren"), refused);
    std::fs::remove_file(&script).unwrap();
    assert_eq!(by("owl"), refused);
    std::fs::remove_dir_all(&p.root).unwrap();
}

#[test]
fn a_seat_with_no_worktree_is_refused_a_script_committed_and_not_merged_in_the_worktree_it_runs_in()
{
    let p = project("elsewhere", Some(LOOKS));
    let git = |args: &[&str]| ris::git::git(&p.root, args).unwrap();
    crate::cmd::own::git_repo(&p);
    let script = "tools/look.sh";
    std::fs::create_dir_all(p.root.join("tools")).unwrap();
    std::fs::write(p.root.join(script), "printf main\n").unwrap();
    crate::cmd::own::commit(&p, &[script], "the script");
    git(&["branch", "phase/P-1"]);
    crate::cmd::own::open(&p, "tools");
    // A builder's worktree, on a branch of the builder's own.
    let worktree = crate::cmd::own::dir("tool-elsewhere-rook");
    git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "rook",
        worktree.to_str().unwrap(),
    ]);
    let there = Project::open_in(&p.root, &worktree).unwrap();
    let by = |p: &Project, name: &str| {
        run(p, &seat(name), "look", &[])
            .map(|out| out.text)
            .map_err(|e| e.to_string())
    };
    // The worktree holds the script as the main checkout's branch does:
    // an auditor and an advisor run it there.
    for reader in ["wren", "owl"] {
        assert_eq!(by(&there, reader), Ok("main".to_owned()), "{reader}");
    }
    // The builder commits a change on its branch, and it has not merged.
    // The worktree holds the script as its own branch has it committed,
    // and a seat that never writes is still refused it there.
    std::fs::write(worktree.join(script), "printf unmerged\n").unwrap();
    crate::cmd::own::commit(&there, &[script], "the change");
    let refused = Err(
        "refused: tool look runs tools/look.sh, which the worktree you run in does not hold \
         as main, the branch the main checkout is on, has it committed\n  \
         next: run the tool in the main checkout, or go on without it: you never write to \
         the tree, and a change to a tool's files is not run for you before it has \
         merged and the main checkout holds it"
            .to_owned(),
    );
    for reader in ["wren", "owl"] {
        assert_eq!(by(&there, reader), refused, "{reader}");
        // In the main checkout the same seat runs the merged copy.
        assert_eq!(by(&p, reader), Ok("main".to_owned()), "{reader}");
    }
    std::fs::remove_dir_all(&worktree).unwrap();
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
