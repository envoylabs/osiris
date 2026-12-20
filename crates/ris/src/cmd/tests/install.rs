//! `ris install`'s own function, against a project of the test's own:
//! what it refuses before it builds anything.

use ris::project::CliError;
use ris_core::ids::{Actor, AgentName};

use super::install;
use crate::cmd::own;

/// The words of a refusal of `ris install`.
fn refused(r: Result<ris::render::Output, CliError>) -> String {
    match r {
        Err(CliError::Other(text)) => text,
        Err(other) => panic!("expected a refusal, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

/// Installing is the person's; with no `[install]` there is nothing to
/// install, and with one but no item merged, nothing yet. Each refusal
/// says what to do next, and none builds anything.
#[test]
fn ris_install_is_the_person_s_and_needs_an_install_and_a_merge() {
    let p = own::project("install-refused");
    let seat = Actor::Agent(AgentName("heron".to_owned()));
    let text = refused(install(&p, &seat));
    assert!(
        text.starts_with("refused: installing ris is the person's"),
        "{text}"
    );

    let text = refused(install(&p, &Actor::Person));
    assert!(
        text.starts_with("nothing to install: config.toml has no [install]"),
        "{text}"
    );

    let config = p.root.join(".osiris/config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("{text}\n[install]\nbuild = \"true\"\nartifact = \"ris\"\nto = \"ris\"\n"),
    )
    .unwrap();
    let p = ris::project::Project::open(&p.root).unwrap();
    own::open(&p, "the work");
    assert_eq!(
        refused(install(&p, &Actor::Person)),
        "nothing to install: no item has been merged yet\n  next: `ris merge` an item first"
    );
}
