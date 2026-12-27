use clap::Parser;
use ris::config::Role;
use ris::project::CliError;
use ris_core::ids::Actor;

use super::{advisor_forbids, forbidden_by_role};
use crate::Cmd;
use crate::cmd::own::{self, seat};
use crate::tests::parsed;

/// When a phase's work was pushed is the person's to record, and the
/// advisor's beside them: a seat that writes is refused by its role.
#[test]
fn a_seat_does_not_record_a_phases_push() {
    let p = own::project("role-pushed");
    let command = crate::Cli::try_parse_from(["ris", "phase", "pushed", "P-1"])
        .unwrap()
        .command;
    let heron = seat("heron");
    let forbidden = forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not record a push")
        .to_string();
    assert!(
        forbidden.contains("record a phase's push: the person or the advisor does"),
        "{forbidden}"
    );
    assert!(forbidden_by_role(&p, &Actor::Person, &command).is_ok());
}

/// The reading of a decision is an auditor's to record: a seat that
/// writes decisions is refused by its role, with or without a point
/// failed, and a point is named by its name.
#[test]
fn only_an_auditor_records_the_reading_of_a_decision() {
    let p = own::project("role-read");
    let passed = crate::Cli::try_parse_from(["ris", "decision", "read", "D-1"])
        .unwrap()
        .command;
    let failed = crate::Cli::try_parse_from([
        "ris",
        "decision",
        "read",
        "D-1",
        "--fails",
        "one-thing",
        "--fails",
        "answered-alone",
        "--finding",
        "it asks two things",
    ])
    .unwrap()
    .command;
    let heron = seat("heron");
    let wren = seat("wren");
    for command in [&passed, &failed] {
        let forbidden = forbidden_by_role(&p, &heron, command)
            .expect_err("a lead does not grade a decision")
            .to_string();
        assert!(
            forbidden.contains("record the reading of a decision: an auditor does"),
            "{forbidden}"
        );
        assert!(forbidden_by_role(&p, &wren, command).is_ok());
    }
    // A point failed comes with the finding, and the finding with a
    // point; a word that names no point is refused with the names.
    for typed in [
        &["ris", "decision", "read", "D-1", "--fails", "one-thing"][..],
        &["ris", "decision", "read", "D-1", "--finding", "unclear"][..],
    ] {
        assert!(crate::Cli::try_parse_from(typed).is_err(), "{typed:?}");
    }
    let unnamed = crate::Cli::try_parse_from([
        "ris",
        "decision",
        "read",
        "D-1",
        "--fails",
        "plain",
        "--finding",
        "unclear",
    ])
    .err()
    .expect("no point is named plain")
    .to_string();
    assert!(
        unnamed.contains("one-thing: It asks one thing."),
        "{unnamed}"
    );
}

/// An advisor's role lets `ris tool` through, listed or run by name:
/// which tool it may run is the tool's declaration's to say, read as the
/// command runs (`ris::tools::refused`, tested in `cmd/tests/tool.rs`).
#[test]
fn an_advisor_may_ask_for_a_tool_and_its_declaration_decides() {
    assert_eq!(
        advisor_forbids(&Cmd::Tool {
            name: None,
            args: Vec::new(),
        }),
        None
    );
    assert_eq!(
        advisor_forbids(&Cmd::Tool {
            name: Some("starts".to_owned()),
            args: vec!["-p".to_owned()],
        }),
        None
    );
    // Beside it, running the checks is still refused to an advisor.
    assert_eq!(
        advisor_forbids(&Cmd::Check { names: Vec::new() }),
        Some("run checks")
    );
}

/// A request to retire an item is a writing seat's or an auditor's: an
/// advisor is refused it by its role, in words that say who asks.
#[test]
fn a_writing_seat_or_an_auditor_asks_for_a_retirement_and_an_advisor_does_not() {
    let p = own::seated(
        &own::project("role-retire-request"),
        "[agents.heron]\nrole = \"lead\"\n\
         [agents.finch]\nrole = \"builder\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.kite]\nrole = \"advisor\"\n",
    );
    let asks = parsed(&["item", "retire-request", "I-1", "--reason", "I-2 did it"]);
    for name in ["heron", "finch", "wren"] {
        let ran = forbidden_by_role(&p, &seat(name), &asks);
        assert!(ran.is_ok(), "{name}: {ran:?}");
    }
    let refused = forbidden_by_role(&p, &seat("kite"), &asks)
        .expect_err("an advisor does not ask")
        .to_string();
    assert!(
        refused.contains("ask for an item's retirement: a writing seat or an auditor does"),
        "{refused}"
    );
    std::fs::remove_dir_all(&p.root).unwrap();
}

/// What an advisor may not do, each written as typed.
const ADVISOR_REFUSED: &[&[&str]] = &[
    &["claim", "I-1"],
    &["done", "I-1"],
    &["merge", "I-1"],
    &["release", "I-1"],
    &["audit", "I-1"],
    &["decide", "D-1", "--choose", "0", "--reason", "r"],
    &[
        "decision",
        "raise",
        "--question",
        "q",
        "--option",
        "a",
        "--option",
        "b",
    ],
    &["check"],
    &["phase", "close", "--unreviewed", "--skip-reviews"],
    &["item", "supersede", "I-1", "--by", "I-1"],
    &["item", "retire-request", "I-1", "--reason", "r"],
    &["action", "raise", "x", "--done-when", "y"],
    &["up"],
];

/// An advisor reads, adds items, sends messages and raises substantive
/// decisions, and is refused everything else as an advisor, before the
/// command runs (`main.rs` `run` asks this function first); a lead may
/// do what the advisor is refused, and an auditor is refused taking,
/// finishing and merging an item. No seat, the person included, gets a
/// worktree for a seat that does not write.
#[test]
fn an_advisor_adds_sends_and_raises_and_is_refused_the_rest() {
    let p = own::seated(
        &own::project("role-advisor"),
        "[agents.heron]\nrole = \"lead\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.kite]\nrole = \"advisor\"\n",
    );
    let (kite, heron) = (seat("kite"), seat("heron"));
    let allowed: &[&[&str]] = &[
        &["ready"],
        &["inbox"],
        &["summary"],
        &["report"],
        &["status"],
        &["verify"],
        &["audit"],
        &["item", "add", "the parser drops trailing blank lines"],
        &["item", "depend", "I-2", "--on", "I-1"],
        &["send", "heron", "--kind", "question", "is I-1 settled?"],
        &[
            "decision",
            "raise",
            "--substantive",
            "--question",
            "split the parser?",
            "--option",
            "yes",
            "--option",
            "no",
        ],
        &[
            "decision",
            "explain",
            "D-1",
            "--summary",
            "s",
            "--pro",
            "0: a",
            "--con",
            "1: b",
            "--reason",
            "w",
        ],
        &["show", "I-1"],
        &["eli5", "D-1"],
    ];
    for args in allowed {
        let ran = forbidden_by_role(&p, &kite, &parsed(args));
        assert!(ran.is_ok(), "ris {}: {ran:?}", args.join(" "));
    }
    for args in ADVISOR_REFUSED {
        let refused = forbidden_by_role(&p, &kite, &parsed(args))
            .expect_err(&format!("ris {} is refused to an advisor", args.join(" ")));
        assert!(
            matches!(&refused, CliError::RoleForbids { seat, role: Role::Advisor, .. } if seat == "kite"),
            "ris {}: {refused:?}",
            args.join(" ")
        );
        let said = refused.to_string();
        assert!(
            said.contains("kite is an advisor, and an advisor does not"),
            "ris {}: {said}",
            args.join(" ")
        );
        let lead = forbidden_by_role(&p, &heron, &parsed(args));
        assert!(lead.is_ok(), "a lead: ris {}: {lead:?}", args.join(" "));
    }
    // An auditor never writes: it takes, finishes and merges nothing.
    for args in [&["claim", "I-3"][..], &["done", "I-1"], &["merge", "I-1"]] {
        let refused = forbidden_by_role(&p, &seat("wren"), &parsed(args));
        assert!(
            matches!(
                &refused,
                Err(CliError::RoleForbids {
                    role: Role::Auditor,
                    ..
                })
            ),
            "ris {}: {refused:?}",
            args.join(" ")
        );
    }
    // Tagging an item for a phase is the advisor's and the person's.
    let tagging = parsed(&["item", "phase", "I-1", "P-2"]);
    assert!(forbidden_by_role(&p, &kite, &tagging).is_ok());
    assert!(forbidden_by_role(&p, &Actor::Person, &tagging).is_ok());
    for writer in [&heron, &seat("wren")] {
        let refused = forbidden_by_role(&p, writer, &tagging);
        assert!(
            matches!(&refused, Err(CliError::RoleForbids { what, .. }) if *what == ris::project::PLANS_PHASES),
            "{writer:?}: {refused:?}"
        );
    }
    for actor in [&kite, &heron, &Actor::Person] {
        let refused = forbidden_by_role(&p, actor, &parsed(&["worktree", "kite"]));
        assert!(
            matches!(&refused, Err(CliError::RoleForbids { seat, role: Role::Advisor, .. }) if seat == "kite"),
            "{actor:?}: {refused:?}"
        );
    }
    std::fs::remove_dir_all(&p.root).unwrap();
}
