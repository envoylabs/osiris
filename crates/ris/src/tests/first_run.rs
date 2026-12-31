//! The steps the documents give a person, held to the program. Three
//! documents give them: the quickstart (`docs/quickstart.md`), the path
//! to a first phase running; the README, whose Quickstart block is the
//! quickstart's commands; and the guide (`docs/guide.md`), whose block
//! under The four steps goes on to the close. Each `ris` step parses as
//! the command line it is, and the steps that need no session of an
//! agent tool and open nothing are run in the document's order, by the
//! person, in a repository of the test's own. A step wrong as written,
//! in a flag, an order or a file it expects, fails here.

use std::path::Path;

use ris::project::Project;
use ris_core::ids::Actor;

use super::super::Cmd;
use crate::cmd::own;

const README: &str = include_str!("../../../../README.md");
const QUICKSTART: &str = include_str!("../../../../docs/quickstart.md");
const GUIDE: &str = include_str!("../../../../docs/guide.md");

/// The heading each document gives its steps under: the README's
/// section, the quickstart as a whole, and the guide's section.
const IN_README: &str = "## Quickstart";
const IN_QUICKSTART: &str = "# Quickstart";
const IN_GUIDE: &str = "## The four steps";

/// The most words the quickstart may hold: it is the path to a first
/// phase running and nothing else, in about 300 words.
const QUICKSTART_WORDS: usize = 350;

/// The words of a command as a shell reads them, for the one quoting
/// the README uses: what stands between double quotes is one word.
fn words(command: &str) -> Vec<&str> {
    command
        .split('"')
        .enumerate()
        .flat_map(|(n, part)| {
            if n % 2 == 1 {
                vec![part]
            } else {
                part.split_whitespace().collect()
            }
        })
        .collect()
}

/// The command lines of the fenced blocks in the section of `text`
/// under the line `heading`, which runs to the next `## ` heading or
/// the end, in order: a line's trailing `#` comment is left out, and so
/// is a line that is a comment and nothing else.
fn commands<'a>(text: &'a str, heading: &str) -> Vec<&'a str> {
    let section: Vec<&str> = text
        .lines()
        .skip_while(|line| *line != heading)
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .collect();
    // Between fence lines, every second piece is a fenced block.
    section
        .split(|line| line.trim_start().starts_with("```"))
        .enumerate()
        .filter(|(n, _)| n % 2 == 1)
        .flat_map(|(_, block)| block.iter().copied())
        .map(|line| line.split(" #").next().unwrap_or("").trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// The `ris` steps among those command lines, in order, each without
/// the program's name: a line joining two commands with `&&` gives both.
fn steps<'a>(text: &'a str, heading: &str) -> Vec<&'a str> {
    commands(text, heading)
        .into_iter()
        .flat_map(|line| line.split("&&"))
        .filter_map(|command| command.trim().strip_prefix("ris "))
        .collect()
}

/// Why the test holds a step to its parse alone, where it does: the
/// step is one only the person can run, or one that opens something on
/// the person's screen. `None` for a step the test runs.
fn parsed_only(command: &Cmd) -> Option<&'static str> {
    match command {
        Cmd::Up { .. } => Some("starts a session of an agent tool for every seat"),
        Cmd::Ui { .. } => Some("opens a window, which no test does"),
        Cmd::Map { .. } | Cmd::Leap { .. } => {
            Some("opens a page or the window where it is run at a terminal")
        }
        _ => None,
    }
}

/// The edit the documents ask of the person after the init
/// (`.osiris/config.toml`: the denylist): the configuration the init
/// wrote, with its empty denylist filled and nothing else changed.
fn fill_the_denylist(dir: &Path) {
    let file = dir.join(ris::project::DIR).join("config.toml");
    let written = std::fs::read_to_string(&file).unwrap();
    let empty = "denylist = []";
    assert!(written.contains(empty), "the init writes an empty denylist");
    std::fs::write(
        &file,
        written.replace(empty, "denylist = [\"example client\"]"),
    )
    .unwrap();
}

/// The steps of `text` under `heading`, each held to its parse: a step
/// the program refuses fails the test, saying which `document` gives it.
fn parsed<'a>(document: &str, text: &'a str, heading: &str) -> Vec<&'a str> {
    let steps = steps(text, heading);
    for step in &steps {
        if let Err(e) = super::parse(&words(step)) {
            panic!("{document} gives `ris {step}`, which the program refuses: {e}");
        }
    }
    steps
}

/// The steps of `text` under `heading` that are not held to their parse
/// alone, run in the document's order, by the person, in `dir`, each
/// with whether it ran or how it was refused. The denylist is filled
/// after the init, as the documents ask of the person.
fn run_in<'a>(text: &'a str, heading: &str, dir: &Path) -> Vec<(&'a str, Result<(), String>)> {
    steps(text, heading)
        .into_iter()
        .filter_map(|step| {
            let cli = super::parse(&words(step)).unwrap_or_else(|e| panic!("ris {step}: {e}"));
            if parsed_only(&cli.command).is_some() {
                return None;
            }
            let ran = super::super::run_anywhere(&cli.command, dir).unwrap_or_else(|| {
                super::super::run_as(
                    &cli,
                    // Opened where the test made it, never found: a seat's
                    // environment says where its own project is.
                    Project::open(dir).unwrap_or_else(|e| panic!("ris {step}: {e:?}")),
                    &Actor::Person,
                    ris::style::Styling::PLAIN,
                )
            });
            if matches!(cli.command, Cmd::Init { .. }) {
                fill_the_denylist(dir);
            }
            Some((step, ran.map(|_| ()).map_err(|e| format!("{e:?}"))))
        })
        .collect()
}

/// Run git with `args` in `dir`, by the tests' fixed identity: what it
/// prints, and the test fails where git does.
fn git(dir: &Path, args: &[&str]) -> String {
    own::as_tests_in(dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
}

/// Make `dir` a repository with one commit on `main`: the commit.
fn with_a_base_commit(dir: &Path) -> String {
    own::repository(dir);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(dir, &["add", "--", "a.txt"]);
    git(dir, &["commit", "-q", "-m", "a base commit"]);
    git(dir, &["rev-parse", "main"])
}

/// The quickstart stays the path to a first phase running: it holds no
/// more than the stated number of words.
#[test]
fn the_quickstart_holds_no_more_than_its_stated_number_of_words() {
    let words = QUICKSTART.split_whitespace().count();
    assert!(
        words <= QUICKSTART_WORDS,
        "docs/quickstart.md holds {words} words, and may hold {QUICKSTART_WORDS}: \
         what is not on the path to a first phase running goes in docs/guide.md"
    );
    assert!(
        GUIDE.split_whitespace().count() > QUICKSTART_WORDS,
        "the check can fail"
    );
}

/// Every step the quickstart gives is a command line the program takes,
/// and the reading of its blocks finds them: the steps a person follows
/// from `init` to a look at the running phase.
#[test]
fn every_step_of_the_quickstart_parses() {
    assert_eq!(
        parsed("the quickstart", QUICKSTART, IN_QUICKSTART),
        [
            "init --local",
            "phase open \"the goal\"",
            "item add \"a task\"",
            "up",
            "status",
            "ui",
        ],
        "the steps read from the quickstart; a step added there is added here"
    );
}

/// The README's Quickstart block is the quickstart's commands and no
/// more: the same command lines, in the same order, the ones that are
/// not `ris` among them.
#[test]
fn the_readme_gives_the_quickstart_s_commands_and_no_more() {
    let quickstart = commands(QUICKSTART, IN_QUICKSTART);
    assert_eq!(commands(README, IN_README), quickstart);
    assert!(
        quickstart.contains(&"export RIS_AGENT=person") && quickstart.contains(&"ris up"),
        "the command lines are read: {quickstart:?}"
    );
}

/// The quickstart's steps run in its order, by the person, in a clone a
/// person would start from: a repository of the test's own, with the
/// one commit of another fetched into it. `ris up` and `ris ui` are held
/// to their parse, since only the person starts agent sessions and no
/// test opens a window; every other step is taken. The configuration the
/// init wrote holds the two things the quickstart says to set, and the
/// init changed nothing tracked.
///
/// The clone is made by its parts (`init`, a remote, a pull) and not by
/// `git clone`, so that it is a repository the machine's git
/// configuration does not reach, as every repository of a test is.
#[test]
fn the_steps_of_the_quickstart_run_in_order_in_a_clean_clone() {
    let from = own::dir("quickstart-cloned-from");
    let base = with_a_base_commit(&from);
    let dir = own::dir("quickstart-clone");
    own::repository(&dir);
    git(&dir, &["remote", "add", "origin", from.to_str().unwrap()]);
    git(&dir, &["pull", "-q", "origin", "main"]);
    assert_eq!(git(&dir, &["rev-parse", "main"]), base);
    assert_eq!(
        run_in(QUICKSTART, IN_QUICKSTART, &dir),
        [
            ("init --local", Ok(())),
            ("phase open \"the goal\"", Ok(())),
            ("item add \"a task\"", Ok(())),
            ("status", Ok(())),
        ]
    );
    let written = std::fs::read_to_string(dir.join(ris::project::DIR).join("config.toml")).unwrap();
    assert!(
        written.contains("denylist = ") && written.contains("[agents.heron]\nrole = \"lead\""),
        "{written}"
    );
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&dir, &["rev-parse", "phase/P-1"]), base);
    for made in [&from, &dir] {
        let _ = std::fs::remove_dir_all(made);
    }
}

/// Every step of the guide's block under The four steps is a command
/// line the program takes, and the reading of the block finds them: the
/// steps a person follows from `init` to `phase close`.
#[test]
fn every_first_run_step_of_the_guide_parses() {
    assert_eq!(
        parsed("the guide", GUIDE, IN_GUIDE),
        [
            "init --local",
            "phase open \"the goal\"",
            "item add \"a task\"",
            "up",
            "ui",
            "phase review",
            "map",
            "map main..feature",
            "leap",
            "down",
            "phase close",
        ],
        "the steps read from the guide; a step added there is added here, \
         and to the steps run below where a test can run it"
    );
    assert!(
        super::parse(&words("phase open --no-such-flag \"the goal\"")).is_err(),
        "the check can fail"
    );
}

/// Every `ris` command the README and the guide give, in a block or in
/// a sentence, is a command of the program, read as its first word as
/// the skills' commands are: in a sentence they are given with
/// placeholders (`<seat>`, `I-n`), which no parse takes. The quickstart
/// gives none outside its blocks, and each of those is held to its
/// parse.
#[test]
fn every_ris_command_in_the_readme_and_the_guide_exists() {
    use clap::CommandFactory;
    let program = super::super::Cli::command();
    for (document, text, heading) in [
        ("the README", README, IN_README),
        ("the guide", GUIDE, IN_GUIDE),
    ] {
        let words = super::command_words(text);
        for word in &words {
            assert!(
                program.find_subcommand(word).is_some(),
                "{document} gives `ris {word}`, which is not a command"
            );
        }
        assert!(
            words.len() > steps(text, heading).len(),
            "only {} commands found; are the sentences of {document} read?",
            words.len()
        );
    }
}

/// The steps of the guide's block that are not held to their parse
/// alone run in its order, by the person, in a repository with one
/// commit on `main`, and each does what the block says of it: the init
/// changes nothing tracked and the phase's branch is `phase/P-1`, from
/// `main`. `ris up` is left out, since only the person starts agent
/// sessions, so no seat brings the docs up to date here, and the close,
/// which waits for that item, is refused for it and for nothing the
/// guide's steps got wrong: every step before it is taken, and the
/// close is the last.
///
/// `ris phase review` writes the phase's state to the test program's
/// output as it runs: the review writes as it walks, and the dispatch
/// gives it the standard output.
#[test]
fn the_first_run_steps_of_the_guide_run_in_order() {
    let dir = own::dir("guide-first-run");
    let base = with_a_base_commit(&dir);
    let ran = run_in(GUIDE, IN_GUIDE, &dir);
    let (close, before) = ran.split_last().expect("the guide gives steps");
    assert_eq!(
        before,
        [
            ("init --local", Ok(())),
            ("phase open \"the goal\"", Ok(())),
            ("item add \"a task\"", Ok(())),
            ("phase review", Ok(())),
            ("down", Ok(())),
        ]
    );
    assert_eq!(close.0, "phase close");
    let refusal = close.1.clone().expect_err("no seat merged the docs item");
    assert!(
        refusal.contains("I-1 (the docs) is not merged"),
        "{refusal}"
    );
    // Nothing tracked changed, and nothing untracked shows: the init's
    // files are excluded.
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&dir, &["rev-parse", "phase/P-1"]), base);
    let _ = std::fs::remove_dir_all(&dir);
}
