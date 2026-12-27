use super::*;

fn args(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

/// A kind of event no build of this ris has.
fn spot_picked() -> Unknown {
    Unknown::Kind("spot_picked".into())
}

/// A field on a known kind, met as a kind no build has is met: the
/// command is handed over the same way, and says what it met in the
/// store's own words.
#[test]
fn a_command_meeting_a_field_it_does_not_know_is_handed_over_as_for_a_kind() {
    let program = Path::new("bin").join("ris");
    let field = Unknown::Field {
        kind: "item_added".into(),
        field: "by".into(),
    };
    assert_eq!(
        after_unknown(&field, 42, &[], false, Some(&program), &args(&["status"])),
        Next::HandOver {
            program: program.clone(),
            args: args(&[HANDED_OVER, "status"]),
        }
    );
    assert_eq!(
        after_unknown(&field, 42, &[], false, None, &args(&["status"])),
        Next::Say(
            "event 42 of the log is of a kind this ris knows (`item_added`), with a field it does \
             not know (`by`): a newer ris wrote it, and no installed ris was found to hand the \
             command to\n  \
             next: run `ris status` again with the newer ris"
                .into()
        )
    );
}

#[test]
fn a_command_is_handed_to_the_installed_program_with_its_own_arguments() {
    let program = Path::new("bin").join("ris");
    assert_eq!(
        after_unknown(
            &spot_picked(),
            42,
            &[],
            false,
            Some(&program),
            &args(&["merge", "I-7"])
        ),
        Next::HandOver {
            program: program.clone(),
            args: args(&[HANDED_OVER, "merge", "I-7"]),
        }
    );
}

#[test]
fn a_handed_over_command_is_not_handed_on_and_says_what_to_do() {
    let program = Path::new("bin").join("ris");
    let Next::Say(text) = after_unknown(
        &spot_picked(),
        42,
        &[],
        true,
        Some(&program),
        &args(&["merge", "I-7"]),
    ) else {
        panic!("handed on again");
    };
    assert_eq!(
        text,
        "event 42 of the log is of a kind this ris does not know (`spot_picked`): a newer ris wrote it, \
         and this ris, which an older one handed the command to, does not know it either\n  \
         next: install a ris that knows it, and run `ris merge I-7` again"
    );
    assert!(!text.contains("store:"), "{text}");
}

#[test]
fn with_no_program_to_hand_to_the_command_says_so() {
    assert_eq!(
        after_unknown(&spot_picked(), 42, &[], false, None, &args(&["status"])),
        Next::Say(
            "event 42 of the log is of a kind this ris does not know (`spot_picked`): a newer ris wrote it, \
             and no installed ris was found to hand the command to\n  \
             next: run `ris status` again with the newer ris"
                .into()
        )
    );
}

#[test]
fn the_command_to_run_again_leaves_out_the_flags_only_ris_gives() {
    let Next::Say(text) = after_unknown(
        &spot_picked(),
        42,
        &[],
        true,
        None,
        &args(&[HANDED_OVER, crate::work::FLAG, "work-dir", "done", "I-7"]),
    ) else {
        panic!("handed on again");
    };
    assert!(
        text.ends_with("run `ris done I-7` again with the newer ris"),
        "{text}"
    );
}

#[test]
fn a_command_whose_process_has_appended_is_not_handed_over_and_says_what_it_recorded() {
    // With a program to hand to and no hand-over before: handed over,
    // were it not for what the process recorded.
    let program = Path::new("bin").join("ris");
    let recorded = [
        "check_ran of build (event 40)".to_owned(),
        "check_ran of test (event 41)".to_owned(),
    ];
    assert_eq!(
        after_unknown(
            &spot_picked(),
            42,
            &recorded,
            false,
            Some(&program),
            &args(&[crate::work::FLAG, "work-dir", "done", "I-7"])
        ),
        Next::Say(
            "event 42 of the log is of a kind this ris does not know (`spot_picked`): a newer ris wrote it; \
             this command had recorded check_ran of build (event 40), check_ran of test (event 41) \
             and stops here: it is not handed to the installed ris, \
             which would run it from the start and record that again\n  \
             next: install a ris that knows it, and run `ris done I-7` again with it \
             to finish what this one had not recorded"
                .into()
        )
    );
}

#[test]
fn an_appended_event_is_named_by_its_kind_and_number_and_a_check_run_by_its_check() {
    use ris_core::ids::{CheckId, EvidenceId, Hash, ItemId, PhaseId};
    let event = |seq, structure| Event {
        seq,
        version: 1,
        prev: Hash::default(),
        at: 0,
        structure,
        text_hash: Hash::default(),
        salt: None,
        text: None,
        hash: Hash::default(),
    };
    assert_eq!(
        recorded(&event(7, Structure::PhaseOpened { phase: PhaseId(1) })),
        "phase_opened (event 7)"
    );
    assert_eq!(
        recorded(&event(
            8,
            Structure::CheckRan {
                item: ItemId(1),
                check: CheckId("build".into()),
                passed: true,
                evidence: EvidenceId(Hash::default()),
            }
        )),
        "check_ran of build (event 8)"
    );
}

/// A command whose events were appended, and whose read of the log after
/// them met the unknown kind, says they are recorded and is not to be
/// run again for them.
#[test]
fn a_command_whose_events_are_in_the_log_says_so_and_not_to_run_it_again() {
    assert_eq!(
        appended_unread(&spot_picked(), 42),
        "event 42 of the log is of a kind this ris does not know (`spot_picked`): a newer ris wrote it; \
         this command's events are in the log, and the state after them could not be read by this build\n  \
         next: install a ris that knows it; the events are recorded, and the command is not to be run \
         again to record them"
    );
}

#[test]
fn a_failed_hand_over_names_the_program_and_the_cause() {
    let program = Path::new("bin").join("ris");
    let text = hand_over_failed(
        &spot_picked(),
        42,
        &program,
        "not found",
        &args(&["status"]),
    );
    assert!(
        text.contains(&format!(
            "handing the command to {} failed: not found",
            program.display()
        )),
        "{text}"
    );
    assert!(
        text.ends_with("next: run `ris status` again with the newer ris"),
        "{text}"
    );
}
