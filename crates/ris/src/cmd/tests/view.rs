//! `ris show` of a piece of evidence, against a real store: a project of
//! the test's own with the evidence put in it. No process runs.

use ris_core::ids::Actor;

use super::show;
use crate::cmd::own;

/// Evidence is shown by its id with or without the hyphen, in either
/// case, in full or by a prefix of at least eight characters; a shorter
/// one is no evidence id and is looked up as a record.
#[test]
fn evidence_is_shown_by_its_id_in_full_or_by_a_prefix_of_eight() {
    let p = own::project("view-evidence");
    let id = p
        .evidence
        .put(b"check: ok\ncommand: true\nexit: 0\n")
        .unwrap();
    let shown =
        |id: &str| show(&p, &Actor::Person, id, ris::style::Styling::PLAIN).map(|out| out.text);
    let full = shown(&id.to_string()).unwrap();
    assert!(full.contains("command: true"), "{full}");
    let hex = id.to_string()[2..].to_owned();
    assert_eq!(
        shown(&format!("e{}", hex.to_ascii_uppercase())).unwrap(),
        full
    );
    assert_eq!(shown(&format!("E-{}", &hex[..8])).unwrap(), full);
    assert_eq!(
        shown(&format!("e{}", hex[..8].to_ascii_uppercase())).unwrap(),
        full
    );
    let short = shown("E-0000");
    assert!(
        short
            .as_ref()
            .is_err_and(|why| why.to_string().starts_with("`E-0000` is not an id")),
        "too short to be an evidence id: {short:?}"
    );
}
