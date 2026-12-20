//! What `ris claim`, `ris item supersede`, `retire`, `bring-in` and
//! `changed` give back, against a real store (`cmd::own`). Who may run
//! each, and on which items, is the core's and is tested there.

use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName, ItemId, PhaseId};

use super::{
    blamed_commit, bring_in, changed_in, claim, file_line, item_of_commit, release, retire,
    supersede,
};
use crate::cmd::own::{self, add, merged, open, run};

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

/// `ris item add` with `args` after it, as typed.
fn item_add(args: &[&str]) -> crate::ItemAdd {
    match crate::tests::parsed(&[&["item", "add"][..], args].concat()) {
        crate::Cmd::Item {
            action: crate::ItemCmd::Add(a),
        } => a,
        _ => panic!("ris item add parses to Add"),
    }
}

/// `ris item add` and `ris item phase` say where the item is: in the
/// open phase, tagged for a later one, or in the backlog. A writing seat
/// or an auditor adds to the open phase or the backlog and is refused a
/// later phase, which the advisor and the person may name.
#[test]
fn an_item_is_added_and_tagged_saying_where_it_is_and_only_a_planner_names_a_later_phase() {
    use ris::project::CliError;
    let seat = |name: &str| Actor::Agent(AgentName(name.to_owned()));
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::seated(
        &own::project("item-tag"),
        "[agents.heron]\nrole = \"lead\"\n\
         [agents.wren]\nrole = \"auditor\"\n\
         [agents.kite]\nrole = \"advisor\"\n",
    );
    let out = super::add(&mut p, &Actor::Person, &item_add(&["someday"])).unwrap();
    assert_eq!(
        out.text,
        "added I-1 with no phase (the backlog)\n  \
         next: tag it for a phase with `ris item phase I-1 <P-n>`"
    );
    assert!(out.json["phase"].is_null(), "{}", out.json);
    let out = super::add(
        &mut p,
        &Actor::Person,
        &item_add(&["first", "--phase", "P-1"]),
    )
    .unwrap();
    assert_eq!(
        out.text,
        "added I-2, tagged for P-1, which has it when it opens"
    );
    assert_eq!(
        (&out.json["item"], &out.json["phase"]),
        (&"I-2".into(), &"P-1".into())
    );
    super::add(
        &mut p,
        &seat("kite"),
        &item_add(&["second", "--phase", "P-2"]),
    )
    .unwrap();

    for name in ["heron", "wren"] {
        let refused = super::add(&mut p, &seat(name), &item_add(&["mine", "--phase", "P-1"])).err();
        assert!(
            matches!(&refused, Some(CliError::RoleForbids { what, .. }) if *what == ris::project::PLANS_PHASES),
            "{name}: {refused:?}"
        );
        for args in [&["found on the way"][..], &["a gap", "--phase", "none"]] {
            let out = super::add(&mut p, &seat(name), &item_add(args)).unwrap();
            assert!(out.json["phase"].is_null(), "{name}: {}", out.json);
        }
    }

    let out = super::tag(&mut p, &seat("kite"), ItemId(1), Some(PhaseId(2))).unwrap();
    assert_eq!(out.text, "I-1 tagged for P-2, which has it when it opens");
    assert_eq!(
        (&out.json["item"], &out.json["phase"]),
        (&"I-1".into(), &"P-2".into())
    );
    let out = super::tag(&mut p, &seat("kite"), ItemId(1), None).unwrap();
    assert_eq!(out.text, "I-1 has no phase (the backlog)");
    assert!(out.json["phase"].is_null(), "{}", out.json);

    // With P-1 open, a writing seat names it, and still no later one.
    open(&p, "the first");
    let out = super::add(
        &mut p,
        &seat("heron"),
        &item_add(&["here", "--phase", "P-1"]),
    )
    .unwrap();
    assert_eq!(out.text, "added I-8");
    assert!(
        super::add(
            &mut p,
            &seat("heron"),
            &item_add(&["there", "--phase", "P-2"])
        )
        .is_err()
    );
    let out = super::tag(&mut p, &Actor::Person, ItemId(1), Some(PhaseId(1))).unwrap();
    assert_eq!(out.text, "I-1 is in P-1, the open phase");
    std::fs::remove_dir_all(&p.root).unwrap();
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

/// `ris item add` with no `--check` holds the item to every declared
/// check, with `--check` to those named, and with `--no-checks` to none.
#[test]
fn an_item_added_naming_no_checks_gets_every_declared_check_and_no_checks_none() {
    let made = own::project("item-checks");
    std::fs::write(
        made.root.join(".osiris/checks.toml"),
        "[checks.build]\ncommand = \"true\"\n\n[checks.test]\ncommand = \"true\"\n",
    )
    .unwrap();
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = ris::project::Project::open(&made.root).unwrap();
    open(&p, "checks");
    let adding = |goal: &str, checks: &[&str], no_checks: bool| crate::ItemAdd {
        checks: checks.iter().map(|c| (*c).to_owned()).collect(),
        no_checks,
        ..add_saying(goal, None, false)
    };
    for a in [
        adding("by hand", &[], false),
        adding("one", &["test"], false),
        adding("by hand, none", &[], true),
    ] {
        super::add(&mut p, &Actor::Person, &a).unwrap();
    }
    let checks: Vec<Vec<String>> = p
        .load()
        .unwrap()
        .state
        .items
        .values()
        .map(|i| i.checks.iter().map(|c| c.0.clone()).collect())
        .collect();
    assert_eq!(
        checks,
        [
            vec!["build".to_owned(), "test".to_owned()],
            vec!["test".to_owned()],
            vec![]
        ]
    );
}

/// Items retired in one command are named once each, in the order they
/// were given.
#[test]
fn retiring_names_each_item_once_in_the_order_given() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("item-retire");
    open(&p, "retire");
    add(&p, "base");
    add(&p, "built on base");
    let items = [ItemId(1), ItemId(2), ItemId(1)];
    let out = retire(&mut p, &Actor::Person, &items, "the client dropped it").unwrap();
    assert_eq!(out.text, "retired I-1, I-2");
    assert_eq!(out.json["items"], serde_json::json!(["I-1", "I-2"]));
}

/// In a repository of the test's own, `ris item changed` names the
/// merged item whose commit last changed a line, and no item for a line
/// of a commit that is no item's, nor for one whose trailer names an
/// item that has not merged. I-1's commit carries no trailer, as with
/// trailers off, so it is found by the merge the log records at its
/// hash alone.
#[test]
fn a_line_names_the_merged_item_whose_commit_last_changed_it() {
    let p = own::project("item-changed");
    own::git_repo(&p);
    let notes = p.root.join("notes.txt");
    std::fs::write(&notes, "base line\n").unwrap();
    let base = own::commit(&p, &["notes.txt"], "base");
    open(&p, "rework");
    add(&p, "first");
    add(&p, "second");
    std::fs::write(&notes, "base line\nfirst's line\n").unwrap();
    let first = own::commit(&p, &["notes.txt"], "feat: first");
    merged(&p, 1, &first);
    std::fs::write(&notes, "base line\nfirst's line\nsecond's line\n").unwrap();
    own::commit(
        &p,
        &["notes.txt"],
        "feat: second\n\nItem: I-2\nAgent: heron",
    );

    let out = changed_in(&p, &p.root, "notes.txt:2").unwrap();
    assert_eq!(
        out.text,
        format!("notes.txt:2 was last changed by I-1, at commit {first}")
    );
    assert_eq!(out.json["item"], "I-1");
    assert_eq!(out.json["line"], 2);

    let out = changed_in(&p, &p.root, "notes.txt:1").unwrap();
    assert!(out.text.ends_with("which is no item's"), "{}", out.text);
    assert_eq!(out.json["item"], serde_json::Value::Null);
    assert_eq!(out.json["commit"], base.as_str());

    let out = changed_in(&p, &p.root, "notes.txt:3").unwrap();
    assert_eq!(out.json["item"], serde_json::Value::Null, "{}", out.json);

    match changed_in(&p, &p.root, "notes.txt").err() {
        Some(ris::project::CliError::Other(why)) => {
            assert!(why.contains("<path>:<line>"), "{why}")
        }
        other => panic!("expected a file and a line to be asked for, got {other:?}"),
    }
}

/// A commit's item is the one merged at it, or else the merged item its
/// trailer names; a trailer naming an item not merged names none.
#[test]
fn a_commit_s_item_is_the_one_merged_at_it_or_the_merged_one_its_trailer_names() {
    let p = own::project("item-of-commit");
    open(&p, "rework");
    add(&p, "first");
    add(&p, "second");
    merged(&p, 1, "abc");
    let l = p.load().unwrap();
    assert_eq!(item_of_commit(&l, "abc", None), Some(ItemId(1)));
    assert_eq!(item_of_commit(&l, "def", Some("I-1\n")), Some(ItemId(1)));
    assert_eq!(item_of_commit(&l, "def", Some("I-2\n")), None);
    assert_eq!(item_of_commit(&l, "def", None), None);
}

/// Blame's commit is the first word of its output, and none where the
/// line is not committed; a place is a path and a line counted from 1.
#[test]
fn blame_names_a_commit_and_a_place_is_a_path_and_a_line() {
    assert_eq!(blamed_commit("abc123 2 2 1\nauthor ris\n"), Some("abc123"));
    assert_eq!(blamed_commit(&format!("{} 1 1 1\n", "0".repeat(40))), None);
    assert_eq!(file_line("src/main.rs:12").unwrap(), ("src/main.rs", 12));
    for bad in ["notes.txt", "notes.txt:0", ":3", "notes.txt:x"] {
        assert!(file_line(bad).is_err(), "{bad}");
    }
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
