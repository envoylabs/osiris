//! The README's first-run steps, held to the program: each `ris` step
//! of its Quickstart block parses as the command line it is, and the
//! steps that need no session of an agent tool and open nothing are run
//! in the README's order, by the person, in a repository of the test's
//! own. A step wrong as written, in a flag, an order or a file it
//! expects, fails here.

use ris::project::Project;
use ris_core::ids::Actor;

use super::super::Cmd;
use crate::cmd::own;

const README: &str = include_str!("../../../../README.md");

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

/// The `ris` steps of the Quickstart section's fenced block, in order,
/// each without the program's name: a line's trailing `#` comment is
/// left out, and a line joining two commands with `&&` gives both.
fn steps(readme: &str) -> Vec<&str> {
    readme
        .lines()
        .skip_while(|line| *line != "## Quickstart")
        .skip_while(|line| !line.starts_with("```"))
        .skip(1)
        .take_while(|line| !line.starts_with("```"))
        .flat_map(|line| line.split(" #").next().unwrap_or("").split("&&"))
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

/// The edit the block's comment line asks of the person after the init
/// (`.osiris/config.toml`: the denylist): the configuration the init
/// wrote, with its empty denylist filled and nothing else changed.
fn fill_the_denylist(dir: &std::path::Path) {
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

/// Every step of the Quickstart block is a command line the program
/// takes, and the reading of the block finds them: the steps a person
/// follows from `init` to `phase close`.
#[test]
fn every_first_run_step_of_the_readme_parses() {
    let steps = steps(README);
    for step in &steps {
        if let Err(e) = super::parse(&words(step)) {
            panic!("the README gives `ris {step}`, which the program refuses: {e}");
        }
    }
    assert_eq!(
        steps,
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
        "the steps read from the README; a step added there is added here, \
         and to the steps run below where a test can run it"
    );
    assert!(
        super::parse(&words("phase open --no-such-flag \"the goal\"")).is_err(),
        "the check can fail"
    );
}

/// Every `ris` command the README gives outside its block of steps, in
/// the sentences under it, is a command of the program, read as its
/// first word as the skills' commands are: they are given with
/// placeholders (`<seat>`, `I-n`), which no parse takes.
#[test]
fn every_ris_command_in_the_readme_exists() {
    use clap::CommandFactory;
    let program = super::super::Cli::command();
    let words = super::command_words(README);
    for word in &words {
        assert!(
            program.find_subcommand(word).is_some(),
            "the README gives `ris {word}`, which is not a command"
        );
    }
    assert!(
        words.len() > steps(README).len(),
        "only {} commands found; are the README's sentences read?",
        words.len()
    );
}

/// The steps that are not held to their parse alone run in the README's
/// order, by the person, in a repository with one commit on `main`, and
/// each does what the README says of it: the init changes nothing
/// tracked and the phase's branch is `phase/P-1`, from `main`. `ris up`
/// is left out, since only the person starts agent sessions, so no seat
/// brings the docs up to date here, and the close, which waits for that
/// item, is refused for it and for nothing the README's steps got
/// wrong: every step before it is taken, and the close is the last.
///
/// `ris phase review` writes the phase's state to the test program's
/// output as it runs: the review writes as it walks, and the dispatch
/// gives it the standard output.
#[test]
fn the_first_run_steps_of_the_readme_run_in_order() {
    let dir = own::dir("readme-first-run");
    own::repository(&dir);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    let git = |args: &[&str]| {
        own::as_tests_in(&dir, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    };
    git(&["add", "--", "a.txt"]);
    git(&["commit", "-q", "-m", "a base commit"]);
    let base = git(&["rev-parse", "main"]);
    let ran: Vec<(&str, Result<(), String>)> = steps(README)
        .into_iter()
        .filter_map(|step| {
            let cli = super::parse(&words(step)).unwrap_or_else(|e| panic!("ris {step}: {e}"));
            if parsed_only(&cli.command).is_some() {
                return None;
            }
            let ran = super::super::run_anywhere(&cli.command, &dir).unwrap_or_else(|| {
                super::super::run_as(
                    &cli,
                    // Opened where the test made it, never found: a seat's
                    // environment says where its own project is.
                    Project::open(&dir).unwrap_or_else(|e| panic!("ris {step}: {e:?}")),
                    &Actor::Person,
                    ris::style::Styling::PLAIN,
                )
            });
            if matches!(cli.command, Cmd::Init { .. }) {
                fill_the_denylist(&dir);
            }
            Some((step, ran.map(|_| ()).map_err(|e| format!("{e:?}"))))
        })
        .collect();
    let (close, before) = ran.split_last().expect("the README gives steps");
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
    assert_eq!(git(&["status", "--porcelain"]), "");
    assert_eq!(git(&["rev-parse", "phase/P-1"]), base);
    let _ = std::fs::remove_dir_all(&dir);
}
