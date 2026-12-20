use std::collections::BTreeSet;

use clap::CommandFactory;

/// Every command a person or an agent can run, as its subcommand
/// path: `ready`, `phase open`.
fn leaves(command: &clap::Command, path: &[&str], out: &mut BTreeSet<String>) {
    for sub in command.get_subcommands() {
        let mut here = path.to_vec();
        here.push(sub.get_name());
        if sub.has_subcommands() {
            leaves(sub, &here, out);
        } else {
            out.insert(here.join(" "));
        }
    }
}

/// The root help lists the top-level commands by area, from a table
/// kept beside them; a command added without an area would be missing
/// from it, and an area naming a command that is gone or hidden would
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
    let mut commands = BTreeSet::new();
    leaves(&super::Cli::command(), &[], &mut commands);
    assert!(
        commands.remove(ris::map::WINDOW_COMMAND),
        "the command `ris map` runs for its window is one of the program's"
    );
    assert!(
        commands.remove(ris::ui::COMMAND),
        "`ris ui` is one of the program's"
    );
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
    assert_eq!(
        super::exit_code(&CliError::Next {
            error: Box::new(refused()),
            next: String::new(),
        }),
        2
    );
}

/// `ris progress`, which `ris ui` replaced, is no command: what is typed
/// is refused as a usage error, which exits with 2.
#[test]
fn the_command_the_window_replaced_is_gone() {
    use clap::Parser;
    let refused = super::Cli::try_parse_from(["ris", "progress"])
        .err()
        .expect("ris progress is refused");
    assert_eq!(refused.kind(), clap::error::ErrorKind::InvalidSubcommand);
    assert_eq!(refused.exit_code(), 2);
}
