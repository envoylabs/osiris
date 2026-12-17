use super::*;

fn args(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

#[test]
fn a_command_is_handed_to_the_installed_program_with_its_own_arguments() {
    let program = Path::new("bin").join("ris");
    assert_eq!(
        after_unknown_kind(
            "spot_picked",
            42,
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
    let Next::Say(text) = after_unknown_kind(
        "spot_picked",
        42,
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
        after_unknown_kind("spot_picked", 42, false, None, &args(&["status"])),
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
    let Next::Say(text) = after_unknown_kind(
        "spot_picked",
        42,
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
fn a_failed_hand_over_names_the_program_and_the_cause() {
    let program = Path::new("bin").join("ris");
    let text = hand_over_failed("spot_picked", 42, &program, "not found", &args(&["status"]));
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
