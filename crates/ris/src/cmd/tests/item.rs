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
            reworks: ris_core::command::Rework::Unstated,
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

/// `ris item add <goal>` as the person, with `--reworks` and
/// `--no-rework` as given.
fn add_saying(goal: &str, reworks: Option<ItemId>, no_rework: bool) -> crate::ItemAdd {
    crate::ItemAdd {
        goal: goal.to_owned(),
        checks: Vec::new(),
        no_checks: true,
        depends_on: Vec::new(),
        carries: Vec::new(),
        reworks,
        no_rework,
        phase: None,
    }
}

/// With I-1 merged and M-1 a finding about it, an item naming M-1 is
/// refused with neither flag, and each flag reaches the core as what it
/// says: `--reworks I-1` links the item, `--no-rework` adds it with no
/// link.
#[test]
fn an_item_naming_a_finding_about_merged_work_is_added_with_either_flag() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("item-rework");
    open(&p, "rework");
    add(&p, "the merged work");
    let heron = AgentName("heron".to_owned());
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: heron.clone(),
        },
    );
    let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
    run(
        &p,
        &Command::Done {
            item: ItemId(1),
            by: heron.clone(),
            evidence: vec![evidence],
        },
    );
    run(
        &p,
        &Command::Merge {
            item: ItemId(1),
            commit: ris_core::ids::CommitHash("abc".to_owned()),
        },
    );
    let body = p.text("body", "what was seen").unwrap();
    run(
        &p,
        &Command::MessageSend {
            from: Actor::Agent(AgentName("wren".to_owned())),
            to: heron,
            kind: ris_core::primitives::MessageKind::Finding,
            about: Some(ItemId(1)),
            body,
        },
    );
    let goal = "Fix what M-1 found.";
    let refused = super::add(&mut p, &Actor::Person, &add_saying(goal, None, false)).err();
    assert!(
        matches!(
            refused,
            Some(ris::project::CliError::Refused(
                ris_core::refusal::Refusal::FindingNotReworked { .. }
            ))
        ),
        "{refused:?}"
    );
    super::add(
        &mut p,
        &Actor::Person,
        &add_saying(goal, Some(ItemId(1)), false),
    )
    .unwrap();
    super::add(&mut p, &Actor::Person, &add_saying(goal, None, true)).unwrap();
    let items = p.load().unwrap().state.items;
    assert_eq!(items[&ItemId(2)].reworks, Some(ItemId(1)));
    assert_eq!(items[&ItemId(3)].reworks, None);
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
