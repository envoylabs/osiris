use super::*;

use crate::config::Config;

/// The configuration of three seats: `heron` and `rook` on the first
/// tool, given as `program`, and `kite` on the second.
fn config(program: &str) -> Config {
    Config::parse(&format!(
        "[runner]\nprogram = \"{program}\"\n\
         [agents.heron]\nrole = \"lead\"\n\
         [agents.rook]\nrole = \"builder\"\n\
         [agents.kite]\nrole = \"builder\"\nrunner = \"codex\"\n"
    ))
    .unwrap()
}

fn seats(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// A directory of the test's own holding a file for each of `programs`,
/// as a PATH: a program is looked for there and not run.
fn path_with(test: &str, programs: &[&str]) -> String {
    let dir = crate::scratch::dir(&format!("preflight-seats-{test}"));
    programs
        .iter()
        .for_each(|p| std::fs::write(dir.join(p), "").unwrap());
    dir.to_str().unwrap().to_owned()
}

/// An asker for a test in which no tool is to be asked.
fn never_asked(program: &str, _ask: &SignIn) -> bool {
    panic!("`{program}` was asked whether it is signed in")
}

/// Each seat whose tool's program is not found is listed, on either
/// tool, with what its adapter says to do; a tool that is not found is
/// not asked whether it is signed in.
#[test]
fn a_seat_whose_tool_is_not_found_is_listed_with_what_to_do() {
    let c = config("claude");
    let path = path_with("missing", &[]);
    let lacks = check(
        &c.agents,
        &c.runner,
        &seats(&["heron", "kite"]),
        Some(&path),
        &never_asked,
    );
    let (claude, codex) = (
        crate::adapter::named(None).unwrap(),
        crate::adapter::named(Some("codex")).unwrap(),
    );
    assert_eq!(
        lacks,
        [
            Lacks::Tool {
                seat: "heron".into(),
                runner: "claude",
                program: "claude".into(),
                next: claude.where_not_found(),
            },
            Lacks::Tool {
                seat: "kite".into(),
                runner: "codex",
                program: "codex".into(),
                next: codex.where_not_found(),
            },
        ]
    );
    assert_eq!(
        render(&lacks),
        "preflight: a seat's agent tool is not ready\n  \
         seat heron is on claude, whose program `claude` is not on PATH\n    \
         next: install it (`curl -fsSL https://claude.ai/install.sh | bash`), or give its path \
         as `program` under [runner] in .osiris/config.toml\n  \
         seat kite is on codex, whose program `codex` is not on PATH\n    \
         next: install it so that `codex` is on PATH, or take the runner line off the seat in \
         .osiris/config.toml\n  \
         then `ris up` again; or set preflight = false under [runner] in .osiris/config.toml to \
         start the seats without this look"
    );
    // With no PATH at all neither is found.
    let none = check(
        &c.agents,
        &c.runner,
        &seats(&["heron", "kite"]),
        None,
        &never_asked,
    );
    assert_eq!(none.len(), 2);
}

/// Only the seats this `ris up` starts are looked at: not a seat that
/// was not given, and not an attended one, which the person starts.
#[test]
fn a_seat_not_given_and_an_attended_seat_are_not_looked_at() {
    let c = config("claude");
    let path = path_with("not-started", &["claude"]);
    let signed_in = |_: &str, _: &SignIn| false;
    // `kite`'s tool is missing, and `kite` is not among those given.
    assert_eq!(
        check(
            &c.agents,
            &c.runner,
            &seats(&["heron"]),
            Some(&path),
            &signed_in
        ),
        []
    );
    let attended =
        Config::parse("[agents.kite]\nrole = \"builder\"\nrunner = \"codex\"\nstart = false\n")
            .unwrap();
    assert_eq!(
        check(
            &attended.agents,
            &attended.runner,
            &seats(&["kite"]),
            Some(&path),
            &never_asked
        ),
        []
    );
}

/// A tool that is found and says it is signed out lists each seat on it
/// with the command that signs in, asked by its program and what its
/// adapter gives. A tool with no command confirmed for it is not asked.
/// That the tool is asked once for all its seats is a process's to
/// show, and `tests/preflight.rs` shows it with a stand-in.
#[test]
fn a_tool_that_is_signed_out_lists_each_of_its_seats() {
    let c = config("claude");
    let path = path_with("signed-out", &["claude", "codex"]);
    let signed_out = |program: &str, ask: &SignIn| {
        assert_eq!(program, "claude");
        assert_eq!(ask.status, ["auth", "status"]);
        true
    };
    let lacks = check(
        &c.agents,
        &c.runner,
        &seats(&["heron", "kite", "rook"]),
        Some(&path),
        &signed_out,
    );
    let lacking = |seat: &str| Lacks::SignedOut {
        seat: seat.into(),
        runner: "claude",
        sign_in: "claude auth login".into(),
    };
    assert_eq!(lacks, [lacking("heron"), lacking("rook")]);
    assert_eq!(
        render(&lacks[..1]),
        "preflight: a seat's agent tool is not ready\n  \
         seat heron is on claude, which is signed out\n    \
         next: `claude auth login`\n  \
         then `ris up` again; or set preflight = false under [runner] in .osiris/config.toml to \
         start the seats without this look"
    );
}

/// A tool that is found and does not say it is signed out lists
/// nothing; and a program the project gives in the first tool's place,
/// under another name, is found and not asked.
#[test]
fn a_tool_that_is_signed_in_and_a_program_in_its_place_list_nothing() {
    let c = config("claude");
    let path = path_with("signed-in", &["claude", "codex", "fake-agent"]);
    let all = seats(&["heron", "kite", "rook"]);
    let signed_in = |_: &str, _: &SignIn| false;
    assert_eq!(
        check(&c.agents, &c.runner, &all, Some(&path), &signed_in),
        []
    );
    let other = config("fake-agent");
    assert_eq!(
        check(
            &other.agents,
            &other.runner,
            &all,
            Some(&path),
            &never_asked
        ),
        []
    );
}
