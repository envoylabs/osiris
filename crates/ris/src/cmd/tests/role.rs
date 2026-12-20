use clap::Parser;
use ris_core::ids::{Actor, AgentName};

use super::{advisor_forbids, forbidden_by_role};
use crate::Cmd;
use crate::cmd::own;

/// When a phase's work was pushed is the person's to record, and the
/// advisor's beside them: a seat that writes is refused by its role.
#[test]
fn a_seat_does_not_record_a_phases_push() {
    let p = own::project("role-pushed");
    let command = crate::Cli::try_parse_from(["ris", "phase", "pushed", "P-1"])
        .unwrap()
        .command;
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let forbidden = forbidden_by_role(&p, &heron, &command)
        .expect_err("a lead does not record a push")
        .to_string();
    assert!(
        forbidden.contains("record a phase's push: the person or the advisor does"),
        "{forbidden}"
    );
    assert!(forbidden_by_role(&p, &Actor::Person, &command).is_ok());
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
