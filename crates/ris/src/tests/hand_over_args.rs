//! The command line a hand-over runs the installed ris with
//! (`ris::newer`) is one this build's parser takes: each is built with
//! the functions the supervisor, a seat's process and every other
//! command use, and parsed with the command line's own parser, so that
//! an argument whose declaration refuses where a hand-over puts it fails
//! here and not on the person's machine.

use std::ffi::OsString;
use std::path::Path;

use clap::Parser;
use ris::newer::{HANDED_OVER, Next, after_unknown};
use ris::project::CliError;
use ris_core::store::StoreError;
use ris_core::unknown::Unknown;

use crate::{Cli, Cmd};

/// What a command meets in the log: an event of a kind a later build
/// wrote.
fn met() -> CliError {
    CliError::Store(StoreError::Newer {
        seq: 42,
        unknown: Unknown::Kind("from_a_later_build".to_owned()),
    })
}

/// The command line the hand-over of a command that failed with `e`
/// runs, as `main` builds it: the arguments the command carries on with,
/// or `typed` where it gives none, behind the hand-over's flag.
fn hand_over_line(e: &CliError, typed: &[&str]) -> Vec<OsString> {
    let met = e.newer_log().expect("the command met a newer event");
    let args: Vec<OsString> = match met.own {
        Some(own) => own.iter().map(Into::into).collect(),
        None => typed.iter().map(Into::into).collect(),
    };
    match after_unknown(
        met.unknown,
        met.seq,
        met.recorded,
        false,
        Some(Path::new("ris")),
        &args,
    ) {
        Next::HandOver { args, .. } => std::iter::once(OsString::from("ris")).chain(args).collect(),
        Next::Say(text) => panic!("the command was not handed over: {text}"),
    }
}

/// `line` as this build's parser takes it, or the parser's refusal.
fn parsed(line: &[OsString]) -> Cli {
    Cli::try_parse_from(line).unwrap_or_else(|e| panic!("{line:?} is refused:\n{e}"))
}

#[test]
fn a_supervisor_handed_over_with_its_start_is_parsed_with_it() {
    let line = hand_over_line(&crate::cmd::supervise::handed_on(met(), Some(7)), &[]);
    let cli = parsed(&line);
    assert!(cli.handed_over, "{line:?}");
    assert!(
        matches!(
            &cli.command,
            Cmd::Supervise { started: Some(7), unknown } if unknown.is_empty()
        ),
        "{line:?}"
    );
}

#[test]
fn a_supervisor_handed_over_with_no_start_is_parsed() {
    let line = hand_over_line(&crate::cmd::supervise::handed_on(met(), None), &[]);
    let cli = parsed(&line);
    assert!(cli.handed_over, "{line:?}");
    assert!(
        matches!(
            &cli.command,
            Cmd::Supervise { started: None, unknown } if unknown.is_empty()
        ),
        "{line:?}"
    );
}

#[test]
fn a_seats_process_handed_over_to_carry_on_is_parsed() {
    let line = hand_over_line(
        &crate::cmd::seat::handed_on(met(), "wren", true, Some(0)),
        &[],
    );
    let cli = parsed(&line);
    assert!(cli.handed_over, "{line:?}");
}

#[test]
fn an_ordinary_command_handed_over_is_parsed() {
    let line = hand_over_line(&met(), &["status"]);
    assert_eq!(line[1], OsString::from(HANDED_OVER));
    let cli = parsed(&line);
    assert!(cli.handed_over, "{line:?}");
    assert!(matches!(cli.command, Cmd::Status), "{line:?}");
}

/// The flag after the subcommand, where a person or an older build may
/// put it, is still the flag and not an argument this build does not
/// know.
#[test]
fn the_hand_over_flag_after_the_subcommand_is_the_flag() {
    let cli = parsed(&["ris", "supervise", HANDED_OVER, "--started=3"].map(OsString::from));
    assert!(cli.handed_over);
    assert!(matches!(
        &cli.command,
        Cmd::Supervise { started: Some(3), unknown } if unknown.is_empty()
    ));
}

/// An argument a later build gives that this one does not know is left
/// to the supervisor's own function, which records the end of the run
/// that handed over before refusing it.
#[test]
fn an_argument_this_build_does_not_know_reaches_the_supervisor() {
    let cli = parsed(
        &[
            "ris",
            HANDED_OVER,
            "supervise",
            "--started=3",
            "--from-a-later-build",
        ]
        .map(OsString::from),
    );
    assert!(matches!(
        &cli.command,
        Cmd::Supervise { started: Some(3), unknown } if unknown == &["--from-a-later-build"]
    ));
}
