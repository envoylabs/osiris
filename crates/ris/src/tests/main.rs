#[path = "json_keys.rs"]
mod json_keys;
use json_keys::keys;
#[path = "hand_over_args.rs"]
mod hand_over_args;
#[path = "readme.rs"]
mod readme;
use std::collections::BTreeSet;

use clap::CommandFactory;
use ris::project::CliError;
use ris::render::Output;
use ris_core::ids::{Actor, AgentName, ItemId};
use serde_json::{Value, json};

use super::{Printed, printed};
use crate::cmd::own;

/// Every command a person or an agent can run, as its subcommand
/// path: `ready`, `phase open`.
fn leaves(command: &clap::Command, path: &[&str]) -> BTreeSet<String> {
    command
        .get_subcommands()
        .flat_map(|sub| {
            let here: Vec<&str> = path.iter().copied().chain([sub.get_name()]).collect();
            if sub.has_subcommands() {
                leaves(sub, &here)
            } else {
                BTreeSet::from([here.join(" ")])
            }
        })
        .collect()
}

/// The root help lists the top-level commands by area, from a table
/// kept beside them; a command added without an area would be missing
/// from it, and an area listing a command that is gone or hidden would
/// list one nobody can run. Either fails here, as does a command in two
/// areas.
#[test]
fn every_visible_command_is_in_one_area_of_the_root_help() {
    let command = super::Cli::command();
    let visible: BTreeSet<&str> = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| sub.get_name())
        .collect();
    let listed: Vec<&str> = super::COMMAND_AREAS
        .iter()
        .flat_map(|(_, commands)| commands.iter().copied())
        .collect();
    let once: BTreeSet<&str> = listed.iter().copied().collect();
    assert_eq!(
        once.len(),
        listed.len(),
        "a command in two areas: {listed:?}"
    );
    assert_eq!(once, visible);
}

/// Every help `ris` prints, `ris --help` and each command's, hidden
/// ones included, as the command's path and the text. clap renders a
/// help only from a `&mut` command.
// Mutable by interface: `clap::Command::render_help` and
// `clap::Command::get_subcommands_mut` take `&mut self`.
fn helps(command: &mut clap::Command, path: &str) -> Vec<(String, String)> {
    let own = (path.to_owned(), command.render_help().to_string());
    std::iter::once(own)
        .chain(command.get_subcommands_mut().flat_map(|sub| {
            let here = format!("{path} {}", sub.get_name());
            helps(sub, here.trim())
        }))
        .collect()
}

/// Each help fits one screen of 40 lines, so a person reads it without
/// scrolling. The root help stays within it however many commands
/// there are, since it lists them several to a line.
#[test]
fn every_help_fits_one_screen() {
    // Mutable by interface: `clap::Command::build` and
    // `clap::Command::render_help` take `&mut self`.
    let mut command = super::command();
    command.build();
    let all = helps(&mut command, "");
    assert!(
        all.len() > super::COMMAND_AREAS.len(),
        "{} helps",
        all.len()
    );
    for (path, text) in all {
        let lines = text.lines().count();
        assert!(lines <= 40, "`ris {path} --help` is {lines} lines:\n{text}");
    }
}

/// A command added without a type for its `--json` data has no
/// place in the schema; a schema entry for a command that is gone
/// describes nothing. Either fails here.
///
/// `window` and `ui` are the commands with no data: `ris map` runs
/// `window` to hold its page's window, which prints only the line `ris
/// map` waits for and ends with the window; `ris ui` starts the window
/// on the work, says so, and has nothing to tell a program.
#[test]
fn the_schema_has_the_data_of_every_command_and_of_no_other() {
    let all = leaves(&super::Cli::command(), &[]);
    assert!(
        all.contains(ris::map::WINDOW_COMMAND),
        "the command `ris map` runs for its window is one of the program's"
    );
    assert!(
        all.contains(ris::ui::COMMAND),
        "`ris ui` is one of the program's"
    );
    let commands: BTreeSet<String> = all
        .into_iter()
        .filter(|c| c.as_str() != ris::map::WINDOW_COMMAND && c.as_str() != ris::ui::COMMAND)
        .collect();
    // Mutable by interface: `schemars::SchemaGenerator::subschema_for`
    // takes `&mut self`, so `ris::schema::commands` takes the generator
    // as `&mut`.
    let mut generator = schemars::generate::SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    let described: BTreeSet<String> = ris::schema::commands(&mut generator)
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .collect();
    assert_eq!(described, commands);
}

/// A command `ris` refuses ends with 2, whether the core refused it,
/// the seat's role did, nobody said who was acting, or the scan found
/// something; a failed check ends it with 3 and any other failure with
/// 1. A next step said after an error leaves its code as it was.
#[test]
fn a_refusal_exits_with_2_a_failed_check_with_3_and_any_other_failure_with_1() {
    use ris::project::CliError;
    let refused = || CliError::Refused(ris_core::Refusal::NoOpenPhase);
    assert_eq!(super::exit_code(&refused()), 2);
    assert_eq!(super::exit_code(&CliError::NoActor(Vec::new())), 2);
    assert_eq!(
        super::exit_code(&CliError::RoleForbids {
            seat: "wren".to_owned(),
            role: ris::config::Role::Auditor,
            what: "claims an item",
        }),
        2
    );
    assert_eq!(
        super::exit_code(&CliError::Leak {
            what: "working tree".to_owned(),
            hits: Vec::new(),
        }),
        2
    );
    assert_eq!(
        super::exit_code(&CliError::CheckFailed { lines: Vec::new() }),
        3
    );
    assert_eq!(
        super::exit_code(&CliError::UnknownAgent("nobody".to_owned())),
        1
    );
    assert_eq!(super::exit_code(&CliError::Other("x".to_owned())), 1);
    assert_eq!(
        super::exit_code(&CliError::Next {
            error: Box::new(refused()),
            next: String::new(),
        }),
        2
    );
}

/// The command `args` parse to.
pub(crate) fn parsed(args: &[&str]) -> super::Cmd {
    parse(args)
        .unwrap_or_else(|e| panic!("{args:?}: {e}"))
        .command
}

/// The command line `ris` followed by `args`, as clap parses it.
fn parse(args: &[&str]) -> Result<super::Cli, clap::Error> {
    use clap::Parser;
    super::Cli::try_parse_from(typed(args))
}

/// The words of the command line `ris` followed by `args`.
fn typed(args: &[&str]) -> Vec<String> {
    std::iter::once("ris")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// An answer to `ris decide` needs a decision to answer: `--choose`
/// with none given is a usage error. Given, the reason may be left
/// out, and is then empty.
#[test]
fn an_answer_to_decide_needs_a_decision_and_its_reason_is_optional() {
    let orphan = parse(&["decide", "--choose", "0"])
        .err()
        .expect("an answer with no decision is refused");
    assert_eq!(
        orphan.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
    match parsed(&["decide", "D-1", "--choose", "0"]) {
        super::Cmd::Decide {
            decision,
            choose,
            reason,
            ..
        } => {
            assert_eq!(decision, Some(ris_core::ids::DecisionId(1)));
            assert_eq!(choose, Some(0));
            assert_eq!(reason, "");
        }
        _ => panic!("ris decide parses to Decide"),
    }
}

/// `ris item add` takes `--no-checks` or `--check`, not both: the two
/// together are a usage error.
#[test]
fn an_item_has_no_checks_or_named_ones_not_both() {
    let both = parse(&["item", "add", "both", "--no-checks", "--check", "test"])
        .err()
        .expect("--no-checks with --check is refused");
    assert_eq!(both.kind(), clap::error::ErrorKind::ArgumentConflict);
    match parsed(&["item", "add", "none", "--no-checks"]) {
        super::Cmd::Item {
            action: super::ItemCmd::Add(a),
        } => assert!(a.no_checks && a.checks.is_empty()),
        _ => panic!("ris item add parses to Add"),
    }
}

/// `ris audit --help` says what a finding's pick and place are.
#[test]
fn audit_help_says_what_the_pick_and_the_place_of_a_finding_are() {
    let help = super::command()
        .find_subcommand_mut("audit")
        .expect("ris audit is a command")
        .render_help()
        .to_string();
    let line = |flag: &str| {
        help.lines()
            .find(|l| l.trim_start().starts_with(flag))
            .unwrap_or_else(|| panic!("no {flag} in:\n{help}"))
            .to_owned()
    };
    assert!(
        line("--pick").contains("The spot check's pick number"),
        "{help}"
    );
    assert!(
        line("--place").contains("The one-based number of the place"),
        "{help}"
    );
}

/// `ris audit --all` shows a queue, not a review: it does not go with
/// an item.
#[test]
fn audit_all_does_not_go_with_an_item() {
    assert!(parse(&["audit", "I-2", "--all"]).is_err());
    assert!(matches!(
        parsed(&["audit", "--all"]),
        super::Cmd::Audit { all: true, .. }
    ));
}

/// A phase's tag is a phase or `none`: any other word is a usage error.
#[test]
fn a_phase_tag_is_a_phase_or_none() {
    let refused = parse(&["item", "phase", "I-3", "soon"])
        .err()
        .expect("a tag that is no phase is refused");
    assert_eq!(refused.kind(), clap::error::ErrorKind::ValueValidation);
    assert!(matches!(
        parsed(&["item", "phase", "I-3", "none"]),
        super::Cmd::Item {
            action: super::ItemCmd::Phase { .. }
        }
    ));
}

/// A person action's items and the action itself may be given in lower
/// case and with no hyphen.
#[test]
fn a_person_action_and_its_items_are_named_in_any_case() {
    use ris_core::ids::{ActionId, ItemId};
    match parsed(&[
        "action",
        "raise",
        "add a builder seat",
        "--done-when",
        "ris status lists it",
        "--blocks",
        "I-1",
        "--informs",
        "i2",
    ]) {
        super::Cmd::Action {
            action: super::ActionCmd::Raise {
                blocks, informs, ..
            },
        } => {
            assert_eq!(blocks, [ItemId(1)]);
            assert_eq!(informs, [ItemId(2)]);
        }
        _ => panic!("ris action raise parses to Raise"),
    }
    match parsed(&["action", "done", "a1", "--reason", "rook added"]) {
        super::Cmd::Action {
            action: super::ActionCmd::Done { action, .. },
        } => assert_eq!(action, ActionId(1)),
        _ => panic!("ris action done parses to Done"),
    }
}

/// `ris init` runs with no project and so with nobody said to be
/// acting; a command on a project, reading or writing, is not run
/// before the project is found and who is acting is known.
#[test]
fn init_needs_no_actor_and_a_command_on_a_project_does() {
    let dir = crate::cmd::own::dir("main-init");
    let ran = super::run_anywhere(&parsed(&["init"]), &dir).expect("init runs anywhere");
    assert!(ran.is_ok(), "{:?}", ran.err());
    assert!(dir.join(".osiris/config.toml").is_file());
    for args in [
        &["phase", "open", "x"][..],
        &["ready"],
        &["decide", "D-1", "--choose", "0"],
    ] {
        assert!(
            super::run_anywhere(&parsed(args), &dir).is_none(),
            "ris {}",
            args.join(" ")
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under `--json` a failure for want of a seat is its envelope on
/// stdout, of kind `no_actor`, and nothing on stderr; otherwise its
/// text on stderr.
#[test]
fn a_failure_under_json_is_its_envelope_on_stdout() {
    use ris::project::CliError;
    let unset = || Err(CliError::NoActor(vec!["heron".to_owned()]));
    let said = printed(true, &unset());
    assert_eq!(said.stderr, None);
    let v = envelope(&said);
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["kind"], "no_actor");
    let text = CliError::NoActor(vec!["heron".to_owned()]).to_string();
    assert_eq!(printed(false, &unset()).stderr, Some(text));
}

/// A role's refusal under `--json` gives the seat and its role.
#[test]
fn a_role_refusal_s_envelope_names_the_seat_and_its_role() {
    let refused = ris::project::CliError::RoleForbids {
        seat: "kite".to_owned(),
        role: ris::config::Role::Advisor,
        what: "claim items",
    };
    let v = super::error_envelope(&refused);
    assert_eq!(v["error"]["kind"], "role_forbids");
    assert_eq!(v["error"]["seat"], "kite");
    assert_eq!(v["error"]["role"], "advisor");
}

/// `ris progress`, which `ris ui` replaced, is no command: what is typed
/// is refused as a usage error, which exits with 2.
#[test]
fn the_command_the_window_replaced_is_gone() {
    let refused = parse(&["progress"]).err().expect("ris progress is refused");
    assert_eq!(refused.kind(), clap::error::ErrorKind::InvalidSubcommand);
    assert_eq!(refused.exit_code(), 2);
}

/// `command` and every command under it.
fn with_subcommands(command: &clap::Command) -> Vec<&clap::Command> {
    std::iter::once(command)
        .chain(command.get_subcommands().flat_map(with_subcommands))
        .collect()
}

/// The text that justifies a command has one spelling. Read from the
/// argument types of every command: an argument whose help begins with
/// "Why" is the flag `--reason`, `--reason` is documented so, and no
/// argument has a name `--reason` replaced.
#[test]
fn a_command_s_reason_is_given_by_reason_and_no_other_flag() {
    let root = super::command();
    let wrong: Vec<String> = with_subcommands(&root)
        .into_iter()
        .flat_map(|c| c.get_arguments().map(move |a| (c.get_name(), a)))
        .filter(|(_, a)| {
            let says_why = a
                .get_help()
                .is_some_and(|h| h.to_string().starts_with("Why"));
            let named_reason = a.get_long() == Some("reason");
            let old = a
                .get_long()
                .is_some_and(|l| super::OLD_REASON_FLAGS.contains(&format!("--{l}").as_str()));
            says_why != named_reason || old
        })
        .map(|(command, a)| format!("{command}: {}", a.get_id()))
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

/// Each command that takes a reason takes it with `--reason`.
#[test]
fn each_command_that_takes_a_reason_takes_it_with_reason() {
    let case = ["--summary", "s", "--pro", "0: p", "--con", "1: c"];
    let wording = ["--question", "q", "--option", "a", "--option", "b"];
    let typed: [Vec<&str>; 9] = [
        vec!["item", "retire", "I-1", "--reason", "r"],
        vec!["decide", "D-1", "--choose", "0", "--reason", "r"],
        [&["decision", "raise"][..], &wording, &["--reason", "r"]].concat(),
        [
            &["decision", "explain", "D-1"][..],
            &case,
            &["--reason", "r"],
        ]
        .concat(),
        [
            &["decision", "rewrite", "D-1"][..],
            &wording,
            &case,
            &["--reason", "r"],
        ]
        .concat(),
        vec!["decision", "followed", "D-1", "--none", "--reason", "r"],
        vec!["decision", "send-back", "D-1", "--reason", "r"],
        vec!["audit", "--file", "a.rs", "--risk", "high", "--reason", "r"],
        vec!["action", "done", "A-1", "--reason", "r"],
    ];
    for args in typed {
        let outcome = parse(&args);
        assert!(
            outcome.is_ok(),
            "{args:?}: {:?}",
            outcome.err().map(|e| e.kind())
        );
    }
    // That nothing follows is said with a reason, and a reason is of that.
    for args in [
        &["decision", "followed", "D-1", "--none"][..],
        &[
            "decision", "followed", "D-1", "--item", "I-1", "--reason", "r",
        ],
    ] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}

/// An old spelling of a command's reason is refused with one line that
/// gives `--reason`; any other usage error is clap's own.
#[test]
fn an_old_spelling_of_a_reason_is_refused_naming_reason() {
    let refusal = |args: &[&str]| {
        let e = parse(args)
            .err()
            .unwrap_or_else(|| panic!("{args:?} is refused"));
        assert_eq!(e.exit_code(), 2, "{args:?}");
        super::old_reason_spelling(&e, &typed(args))
    };
    for old in [
        &["decide", "D-1", "--choose", "0", "--rationale", "r"][..],
        &["decision", "raise", "--question", "q", "--rationale", "r"],
        &["decision", "explain", "D-1", "--summary", "s", "--why", "w"],
        &["decision", "explain", "D-1", "--summary", "s", "--why=w"],
        &["audit", "--file", "a.rs", "--risk", "high", "--why", "w"],
        &["action", "done", "A-1", "--note", "n"],
        &["decision", "followed", "D-1", "--none", "nothing to build"],
        &["decision", "send-back", "D-1", "what is unclear"],
    ] {
        let line = refusal(old).unwrap_or_else(|| panic!("{old:?} is refused as an old spelling"));
        assert!(line.starts_with("refused: "), "{line}");
        assert!(line.contains("--reason"), "{line}");
        assert_eq!(line.lines().count(), 1, "{line}");
    }
    for other in [
        &["decide", "D-1", "--choose", "0", "--because", "r"][..],
        &["claim", "I-1", "what is unclear"],
        &[
            "decision", "followed", "D-1", "I-2", "--none", "--reason", "r",
        ],
    ] {
        assert_eq!(refusal(other), None, "{other:?}");
    }
}

/// `ris window` holds the map page's window for `ris map`, which runs
/// it; nobody types it, so the root help does not list it.
#[test]
fn the_window_command_is_not_listed_in_help() {
    let window = super::Cli::command()
        .find_subcommand(ris::map::WINDOW_COMMAND)
        .map(clap::Command::is_hide_set);
    assert_eq!(window, Some(true), "a hidden command of the program");
    let help = super::command().render_help().to_string();
    assert!(help.contains("map"), "{help}");
    assert!(
        !help
            .lines()
            .any(|l| l.trim_start().starts_with(ris::map::WINDOW_COMMAND)),
        "{help}"
    );
}

/// The root help ends with the line listing the kinds of id `ris` knows,
/// written from the one list in `render::ids`.
#[test]
fn the_root_help_names_the_kinds_of_id() {
    let help = super::command().render_help().to_string();
    let line = ris::render::ids::help_line();
    assert!(help.trim_end().ends_with(line.trim_end()), "{help}");
}

/// The first word of each `ris` command `text` gives, in a code span or
/// a fenced block (`ris::skills::commands_named`): the command's name,
/// which a document is held to. A command that begins with a flag or
/// with a placeholder (`ris --json`, `ris <command>`) gives none.
fn command_words(text: &str) -> Vec<String> {
    ris::skills::commands_named(text, "ris")
        .into_iter()
        .map(|command| {
            command["ris ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .collect::<String>()
        })
        .filter(|word| !word.is_empty() && !word.starts_with('-'))
        .collect()
}

/// Every `ris <command>` a skill gives is a command of the program, so
/// the skills cannot drift from it unnoticed. A given command is read as
/// its first word.
#[test]
fn every_ris_command_in_a_skill_exists() {
    let program = super::Cli::command();
    let words: Vec<(&str, String)> = ris::skills::SHIPPED
        .iter()
        .flat_map(|skill| {
            let words = command_words(skill.text);
            assert!(!words.is_empty(), "{} gives no ris command", skill.name);
            words.into_iter().map(move |word| (skill.name, word))
        })
        .collect();
    for (skill, word) in &words {
        assert!(
            program.find_subcommand(word).is_some(),
            "{skill} gives `ris {word}`, which is not a command"
        );
    }
    assert!(
        words.len() >= 5,
        "only {} commands found; is the skill there?",
        words.len()
    );
    assert!(
        program.find_subcommand("no-such-command").is_none(),
        "the check can fail"
    );
}

/// The command `words` give, from the program down, and the words left
/// after its name: `decision explain D-4 --fact x` gives `ris decision
/// explain` and `D-4 --fact x`.
fn command_of<'a>(
    program: &'a clap::Command,
    words: &[&'a str],
) -> (&'a clap::Command, Vec<&'a str>) {
    match words.split_first() {
        Some((word, rest)) => match program.find_subcommand(word) {
            Some(sub) => command_of(sub, rest),
            None => (program, words.to_vec()),
        },
        None => (program, Vec::new()),
    }
}

/// Every flag a skill gives on a `ris` command is a flag that command,
/// or the program, takes, so a skill cannot cite a flag that is gone.
#[test]
fn every_flag_a_skill_gives_is_one_its_command_takes() {
    let program = super::Cli::command();
    let takes = |c: &clap::Command, flag: &str| {
        c.get_arguments()
            .chain(program.get_arguments())
            .any(|a| a.get_long() == Some(flag))
    };
    let flags: Vec<(&str, String, String)> = ris::skills::SHIPPED
        .iter()
        .flat_map(|skill| {
            ris::skills::commands_named(skill.text, "ris")
                .into_iter()
                .map(move |command| (skill.name, command))
        })
        .flat_map(|(skill, command)| {
            let words: Vec<&str> = command.split_whitespace().skip(1).collect();
            let (c, rest) = command_of(&program, &words);
            rest.iter()
                .filter_map(|w| w.strip_prefix("--"))
                .map(|flag| flag.split('=').next().unwrap_or(flag))
                .filter(|flag| !flag.is_empty())
                .filter(|flag| !takes(c, flag))
                .map(|flag| (skill, command.clone(), flag.to_owned()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        flags,
        [],
        "flags a skill gives that its command does not take"
    );
    let (explain, _) = command_of(&program, &["decision", "explain"]);
    assert!(
        takes(explain, "fact") && !takes(explain, "no-such-flag"),
        "the check can fail"
    );
}

/// Listing and printing the skills run anywhere, before a project is
/// looked for or who is acting is read, so every role and the person may
/// read them; the install reads the project's configuration for each
/// tool's program, so it needs a project, as the quickstart says.
#[test]
fn the_skills_are_read_anywhere_and_the_install_needs_a_project() {
    let dir = crate::cmd::own::dir("main-skills");
    let skill = |name: Option<&str>, install: bool, check: bool| super::Cmd::Skill {
        name: name.map(str::to_owned),
        install,
        check,
    };
    let first = ris::skills::SHIPPED[0];
    let listed = super::run_anywhere(&skill(None, false, false), &dir)
        .expect("the list runs anywhere")
        .unwrap();
    assert!(listed.text.contains(first.name), "{}", listed.text);
    let printed = super::run_anywhere(&skill(Some(first.name), false, false), &dir)
        .expect("a skill is printed anywhere")
        .unwrap();
    assert_eq!(printed.text, first.text.trim_end());
    // A command not run anywhere is run in the project `run` finds.
    for install in [skill(None, true, true), skill(None, true, false)] {
        assert!(
            super::run_anywhere(&install, &dir).is_none(),
            "the install runs in a project"
        );
    }
    let quickstart = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/quickstart.md"
    ))
    .unwrap();
    let flat = quickstart.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("Unlike listing and printing, it runs in a project"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `ris map` is given is held by the command line: `--steps` is the
/// list's flag, the list is not a page of its own, and what is neither a
/// phase nor a git range is refused, as a usage error is, with 2.
#[test]
fn the_map_s_flags_and_target_are_held_by_the_command_line() {
    let refused = |args: &[&str]| {
        parse(args)
            .err()
            .unwrap_or_else(|| panic!("ris {} is refused", args.join(" ")))
    };
    assert!(refused(&["map", "--steps"]).to_string().contains("--list"));
    assert_eq!(
        refused(&["map", "--list", "--html", "x.html"]).kind(),
        clap::error::ErrorKind::ArgumentConflict
    );
    let banana = refused(&["map", "banana"]);
    assert_eq!(banana.exit_code(), 2);
    assert!(
        banana
            .to_string()
            .contains("neither a phase (P-n) nor a git range"),
        "{banana}"
    );
    assert!(parse(&["map", "--list", "--steps"]).is_ok());
}

/// The one line `printed` puts on stdout, read as JSON.
fn envelope(p: &Printed) -> Value {
    match p.stdout.as_slice() {
        [one] => serde_json::from_str(one).expect("the line is JSON"),
        lines => panic!("one line on stdout, got {lines:?}"),
    }
}

/// Without `--json` a command's text goes to stdout and a failure's to
/// stderr alone: `ris map` reads the first line of `ris window`'s
/// stdout for whether its page is shown, and a refusal leaves none.
#[test]
fn without_json_a_failure_prints_on_stderr_alone() {
    let seat = Actor::Agent(AgentName("rook".to_owned()));
    let refused = crate::cmd::map::window(&seat, std::path::Path::new("page.html"));
    let said = printed(false, &refused);
    assert_eq!(said.stdout, Vec::<String>::new());
    let text = said.stderr.expect("the refusal is printed");
    assert!(text.contains("a seat never opens one"), "{text}");
    assert!(text.contains("next: `ris map --list`"), "{text}");
    assert_eq!(
        printed(false, &Ok(Output::of("done", &"data".to_owned()))),
        Printed {
            stdout: vec!["done".to_owned()],
            stderr: None,
        }
    );
    assert_eq!(
        printed(false, &Ok(Output::of("", &"data".to_owned()))).stdout,
        Vec::<String>::new(),
        "an output with no text prints no line"
    );
}

/// With `--json` every outcome is one envelope on stdout carrying the
/// format number, and nothing goes to stderr: a success holds `data`, a
/// failure `error` with its kind and message, and `ok` says which, as
/// the exit status does.
#[test]
fn with_json_every_outcome_is_one_envelope_on_stdout() {
    let ok = printed(true, &Ok(Output::of("done", &"data".to_owned())));
    assert_eq!(ok.stderr, None);
    let v = envelope(&ok);
    assert_eq!(keys(&v), ["data", "format", "ok"], "{v}");
    assert_eq!(v["format"], 1, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["data"], "data", "{v}");
    let failures = [
        CliError::RoleForbids {
            seat: "wren".to_owned(),
            role: ris::config::Role::Auditor,
            what: "claims an item",
        },
        CliError::Refused(ris_core::Refusal::UnknownItem(ItemId(9))),
        CliError::Other("no such id".to_owned()),
    ];
    for e in failures {
        let said = printed(true, &Err(e));
        assert_eq!(said.stderr, None);
        let v = envelope(&said);
        assert_eq!(keys(&v), ["error", "format", "ok"], "{v}");
        assert_eq!(v["format"], 1, "{v}");
        assert_eq!(v["ok"], false, "{v}");
        assert!(v["error"]["kind"].is_string(), "{v}");
        assert!(v["error"]["message"].is_string(), "{v}");
    }
}

/// A stream prints one envelope a line, one for each of its items.
#[test]
fn with_json_a_stream_prints_one_envelope_a_line() {
    let said = printed(true, &Ok(Output::stream("a\nb\nc", &[1, 2, 3])));
    let lines: Vec<Value> = said
        .stdout
        .iter()
        .map(|l| serde_json::from_str(l).expect("each line is JSON"))
        .collect();
    assert_eq!(
        lines,
        [1, 2, 3].map(|n| json!({ "format": 1, "ok": true, "data": n }))
    );
    assert_eq!(
        printed(false, &Ok(Output::stream("a\nb\nc", &[1, 2, 3]))).stdout,
        ["a\nb\nc"],
        "without --json a stream is its text"
    );
}

/// The error a failure's envelope carries: its kind, and what a client
/// acts on for each kind, with the exit status unchanged.
#[test]
fn a_failure_s_envelope_names_its_kind_and_what_a_client_acts_on() {
    let p = own::project("main-error-kinds");
    let wren = Actor::Agent(AgentName("wren".to_owned()));
    let forbidden =
        crate::cmd::role::forbidden_by_role(&p, &wren, &super::Cmd::Claim { item: ItemId(1) })
            .expect_err("an auditor is refused a claim");
    assert_eq!(super::exit_code(&forbidden), 2);
    let error = envelope(&printed(true, &Err(forbidden)))["error"].clone();
    assert_eq!(error["kind"], "role_forbids", "{error}");
    assert_eq!(error["seat"], "wren", "{error}");

    let unknown = CliError::Refused(ris_core::Refusal::UnknownItem(ItemId(9)));
    assert_eq!(super::exit_code(&unknown), 2);
    let error = envelope(&printed(true, &Err(unknown)))["error"].clone();
    assert_eq!(error["kind"], "refused", "{error}");
    assert_eq!(
        error["refusal"],
        json!({ "unknown_item": "I-9" }),
        "{error}"
    );
    assert!(error["next"].is_string(), "{error}");

    let other = crate::cmd::view::show(&p, &Actor::Person, "banana", ris::style::Styling::PLAIN)
        .err()
        .expect("no record is named banana");
    assert_eq!(super::exit_code(&other), 1);
    let error = envelope(&printed(true, &Err(other)))["error"].clone();
    assert_eq!(error["kind"], "other", "{error}");
}

/// A leak gives the file, the line and the category, never the text.
/// The canary is assembled at runtime: the exit scan has no exceptions.
#[test]
fn a_leak_s_envelope_names_the_place_and_never_the_text() {
    let p = own::project("main-leak");
    std::fs::write(
        p.root.join("notes.md"),
        format!("see {}\n", ["/Us", "ers/someone/x"].concat()),
    )
    .unwrap();
    let hits = ris::exits::scan_files(&p.work, &["notes.md".to_owned()], &p.policy).unwrap();
    let leak = CliError::Leak {
        what: "the working tree".into(),
        hits,
    };
    assert_eq!(super::exit_code(&leak), 2);
    let v = envelope(&printed(true, &Err(leak)));
    assert_eq!(v["error"]["kind"], "leak", "{v}");
    assert_eq!(v["error"]["hits"][0]["file"], "notes.md", "{v}");
    assert_eq!(v["error"]["hits"][0]["line"], 1, "{v}");
    assert!(!v.to_string().contains("someone"), "{v}");
}

/// The top-level keys of `ris status` and `ris verify`'s data, pinned so
/// that changing them is a deliberate format change. The other commands'
/// are pinned on the log in `render/tests/contract.rs`.
#[test]
fn the_data_keys_of_status_and_verify_are_pinned() {
    let p = own::project("main-pinned");
    own::open(&p, "contract");
    own::add(&p, "a task");
    let status = ris::status::render(&p, &p.load().unwrap()).json;
    assert_eq!(
        keys(&status),
        [
            "after_merge",
            "follow_ups",
            "retire_requests",
            "reviews",
            "seats",
            "spot_check",
            "supervisor"
        ],
        "{status}"
    );
    let verified = crate::cmd::log::verify(&p).unwrap().json;
    assert_eq!(
        keys(&verified),
        ["head", "len", "missing_text"],
        "{verified}"
    );
}

/// The dispatch asks the role before anything runs: each command an
/// advisor is refused leaves the log as it was. That the log's length
/// shows a write is held by one of them, the decide, which the person
/// then gives and which is written; the test does not say of the others
/// that the person, or any seat, would be let through.
#[test]
fn a_command_refused_to_an_advisor_writes_nothing() {
    let p = own::seated(
        &own::project("main-advisor-writes-nothing"),
        "[agents.heron]\nrole = \"lead\"\n[agents.owl]\nrole = \"advisor\"\n",
    );
    own::open(&p, "a phase");
    own::add(&p, "an item");
    own::add(&p, "the item that would take its place");
    let length = || p.read_from(0).unwrap().len();
    let as_ = |actor: &Actor, args: &[&str]| {
        let cli = parse(args).unwrap();
        super::run_as(
            &cli,
            ris::project::Project::open(&p.root).unwrap(),
            actor,
            ris::style::Styling::PLAIN,
        )
    };
    // An open decision about I-1, which the person could take, so that a
    // decide refused to the advisor is a write held back. A substantive
    // decision is raised about an item a seat holds.
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    as_(&heron, &["claim", "I-1"]).expect("heron claims I-1");
    as_(
        &heron,
        &[
            "decision",
            "raise",
            "--substantive",
            "--about",
            "I-1",
            "--question",
            "Does the item keep its name?",
            "--option",
            "It keeps it",
            "--option",
            "It is renamed",
            "--recommend",
            "0",
        ],
    )
    .expect("heron raises D-1");
    let owl = Actor::Agent(AgentName("owl".to_owned()));
    let before = length();
    // `up`, `check` and `worktree` are left out: they act outside the log,
    // starting seats, running checks and making a worktree, so the log's
    // length cannot show them refused.
    for args in [
        &["claim", "I-1"][..],
        &["done", "I-1"],
        &["merge", "I-1"],
        &["release", "I-1"],
        &["audit", "I-1"],
        &["decide", "D-1", "--choose", "0", "--reason", "r"],
        &[
            "decision",
            "raise",
            "--about",
            "I-1",
            "--question",
            "q",
            "--option",
            "a",
            "--option",
            "b",
        ],
        &["phase", "close", "--unreviewed", "--skip-reviews"],
        &["item", "supersede", "I-1", "--by", "I-2"],
        &["action", "raise", "x", "--done-when", "y"],
    ] {
        let refused = as_(&owl, args);
        assert!(
            matches!(refused, Err(CliError::RoleForbids { .. })),
            "ris {}: {:?}",
            args.join(" "),
            refused.map(|out| out.text)
        );
        assert_eq!(length(), before, "ris {} wrote to the log", args.join(" "));
    }
    // A command the dispatch lets through is written, so the length read
    // above would show a write.
    as_(
        &Actor::Person,
        &["decide", "D-1", "--choose", "0", "--reason", "r"],
    )
    .expect("the person takes D-1");
    assert!(length() > before, "the person's decide wrote nothing");
}
