use super::{Guard, Kept, hold, kept, of_system};
use crate::config::RunnerConfig;

/// A runner table with the two keys of the guard as given, and the rest
/// as a configuration that says nothing has it.
fn runner(keep_awake: bool, keep_awake_with: Option<&str>) -> RunnerConfig {
    RunnerConfig {
        keep_awake,
        keep_awake_with: keep_awake_with.map(str::to_owned),
        ..RunnerConfig::default()
    }
}

/// macOS's guard, as ris runs it.
fn caffeinate(program: &str) -> Guard {
    Guard {
        program: program.to_owned(),
        args: vec!["-i".to_owned(), "-w".to_owned()],
    }
}

/// A directory of the test's own that holds a file named `caffeinate`,
/// as a PATH: the system's tool is looked for and not run.
fn path_with_caffeinate(test: &str) -> String {
    let dir = crate::scratch::dir(&format!("awake-{test}"));
    std::fs::write(dir.join("caffeinate"), "").unwrap();
    dir.to_str().unwrap().to_owned()
}

#[test]
fn macos_has_a_guard_and_a_system_ris_has_no_adapter_for_has_none() {
    assert_eq!(of_system("macos"), Some(caffeinate("caffeinate")));
    assert_eq!(of_system("linux"), None);
    assert_eq!(of_system("windows"), None);
}

#[test]
fn a_configuration_that_says_nothing_keeps_the_machine_awake() {
    assert!(RunnerConfig::default().keep_awake);
    assert_eq!(RunnerConfig::default().keep_awake_with, None);
    let path = path_with_caffeinate("default");
    assert_eq!(
        kept(&RunnerConfig::default(), "macos", Some(&path)),
        Kept::By(caffeinate("caffeinate"))
    );
}

#[test]
fn the_key_turns_the_guard_off_whatever_else_is_there() {
    let path = path_with_caffeinate("off");
    assert_eq!(kept(&runner(false, None), "macos", Some(&path)), Kept::Off);
    assert_eq!(
        kept(&runner(false, Some("/bin/sh")), "linux", None),
        Kept::Off
    );
}

#[test]
fn a_system_with_no_adapter_is_not_kept_awake_unless_a_program_is_named() {
    assert_eq!(kept(&runner(true, None), "linux", None), Kept::NoGuard);
    // A named program is run as caffeinate is, on any system.
    assert_eq!(
        kept(&runner(true, Some("/bin/sh")), "linux", None),
        Kept::By(caffeinate("/bin/sh"))
    );
    assert_eq!(
        kept(&runner(true, Some("/bin/sh")), "macos", None),
        Kept::By(caffeinate("/bin/sh"))
    );
}

#[test]
fn a_guard_whose_program_is_not_found_is_named_as_missing() {
    let empty = crate::scratch::dir("awake-missing");
    assert_eq!(
        kept(&runner(true, None), "macos", empty.to_str()),
        Kept::Missing("caffeinate".to_owned())
    );
    assert_eq!(
        kept(&runner(true, None), "macos", None),
        Kept::Missing("caffeinate".to_owned())
    );
    let nowhere = empty.join("no-such-guard");
    assert_eq!(
        kept(&runner(true, nowhere.to_str()), "linux", None),
        Kept::Missing(nowhere.to_str().unwrap().to_owned())
    );
}

/// The guard is started with its arguments and then the process's id.
/// The stand-in is the shell, which writes the arguments it was given
/// after its own to the file the test names.
#[test]
fn the_guard_is_started_with_its_arguments_and_the_id_of_the_process() {
    let dir = crate::scratch::dir("awake-hold");
    let given = dir.join("given");
    let guard = Guard {
        program: "/bin/sh".to_owned(),
        args: vec![
            "-c".to_owned(),
            "printf '%s\\n' \"$*\" > \"$0.part\" && mv \"$0.part\" \"$0\"".to_owned(),
            given.to_str().unwrap().to_owned(),
            "-i".to_owned(),
            "-w".to_owned(),
        ],
    };
    hold(&guard, 4321).unwrap();
    let said = crate::until::until_some("the stand-in guard to write its arguments", || {
        std::fs::read_to_string(&given).ok()
    });
    assert_eq!(said, "-i -w 4321\n");
}

#[test]
fn a_guard_that_cannot_be_run_is_an_error_and_starts_nothing() {
    let nowhere = crate::scratch::dir("awake-unrun").join("no-such-guard");
    let guard = caffeinate(nowhere.to_str().unwrap());
    assert!(hold(&guard, 4321).is_err());
}
