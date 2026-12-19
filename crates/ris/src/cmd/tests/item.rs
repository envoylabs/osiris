//! What `ris claim`, `ris item supersede` and `ris item bring-in` give
//! back, against a real store (`cmd::own`). Who may run each, and on
//! which items, is the core's and is tested there.

use ris::project::Project;
use ris_core::command::{Command, Tag};
use ris_core::ids::{Actor, AgentName, ItemId};

use super::{bring_in, claim, release, supersede};
use crate::cmd::own::{self, run};

/// `ris phase open <goal>` in `p`.
fn open(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    );
}

/// `ris item add <goal>` in `p`, in the open phase.
fn add(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: None,
        },
    );
}

#[test]
fn superseding_says_which_item_replaced_which() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("item-supersede");
    open(&p, "supersede");
    add(&p, "the old goal");
    add(&p, "the new goal");
    let out = supersede(&mut p, &Actor::Person, ItemId(1), ItemId(2)).unwrap();
    assert_eq!(out.text, "I-1 superseded by I-2");
}

/// The brief `ris claim` prints names the project's rules file while it
/// is there and the built-in rules once it is not, and gives the seat
/// the role the configuration gives it.
#[test]
fn a_claim_s_brief_names_the_rules_file_that_is_there_and_the_seat_s_role() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("item-claim");
    open(&p, "the phase goal");
    add(&p, "the base");
    let heron = Actor::Agent(AgentName("heron".to_owned()));
    let out = claim(&mut p, &heron, ItemId(1)).unwrap();
    assert!(out.text.starts_with("claimed I-1\n"), "{}", out.text);
    assert_eq!(out.json["rules"]["path"], "OSIRIS.md");
    assert_eq!(out.json["project"]["role"], "lead");

    release(&mut p, &heron, ItemId(1)).unwrap();
    std::fs::remove_file(p.root.join("OSIRIS.md")).unwrap();
    let out = claim(&mut p, &heron, ItemId(1)).unwrap();
    assert!(out.text.contains("rules:   `ris rules`"), "{}", out.text);
    assert!(!out.text.contains("OSIRIS.md"), "{}", out.text);
}

/// I-1 is left unmerged by P-1 and has no phase; brought in, it is in
/// the open P-2, and the command's data says so.
#[test]
fn bringing_in_names_the_item_and_the_phase_it_is_now_in() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("item-bring-in");
    open(&p, "first");
    add(&p, "old work");
    run(&p, &Command::PhaseClose);
    open(&p, "second");
    let out = bring_in(&mut p, &Actor::Person, ItemId(1)).unwrap();
    assert_eq!(out.json["item"], "I-1");
    assert_eq!(out.json["phase"], "P-2");
}
