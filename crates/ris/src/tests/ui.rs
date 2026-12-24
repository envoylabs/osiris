use ris_core::ids::AgentName;

use super::*;

/// A lock file's path in a directory of the test's own, named in its
/// canonical form, with no file there yet.
fn lock_in(name: &str) -> PathBuf {
    crate::scratch::dir(&format!("ui-{name}")).join("inner/ui.lock")
}

#[test]
fn a_view_is_named_as_the_command_and_the_page_name_it() {
    for view in View::ALL {
        assert_eq!(View::parse(view.as_str()), Some(*view));
    }
    assert_eq!(View::Progress.as_str(), "progress");
    assert_eq!(View::Map.as_str(), "map");
    assert_eq!(View::Backlog.as_str(), "backlog");
    assert_eq!(View::Decisions.as_str(), "decisions");
    assert_eq!(View::Metrics.as_str(), "metrics");
    assert_eq!(View::parse("elsewhere"), None);
    // The page asks for each view's document at a path of the same name.
    assert_eq!(View::Progress.as_str(), crate::progress::ASKS);
    assert_eq!(View::Map.as_str(), crate::map_live::ASKS);
    assert_eq!(View::Backlog.as_str(), crate::backlog::ASKS);
    assert_eq!(View::Decisions.as_str(), crate::decisions::ASKS);
    assert_eq!(View::Metrics.as_str(), crate::metrics_view::ASKS);
}

/// A window is the person's, a project has one, and it needs a ris
/// built with one: each refusal says which, and what to do.
#[test]
fn a_window_is_started_only_by_the_person_when_none_is_open() {
    let person = Actor::Person;
    assert_eq!(may_start(&person, false, true), Ok(()));

    for name in ["heron", "rook", "wren"] {
        let seat = Actor::Agent(AgentName(name.to_owned()));
        // Whatever else holds, and before anything else is said.
        for (open, window) in [(false, true), (true, true), (false, false)] {
            let refused = may_start(&seat, open, window).unwrap_err();
            assert!(
                refused.starts_with("refused: a window is the person's; a seat never opens one"),
                "{refused}"
            );
        }
    }

    // One is open: no second, in a ris with a window or without.
    for window in [true, false] {
        let refused = may_start(&person, true, window).unwrap_err();
        assert!(refused.starts_with("refused: "), "{refused}");
        assert!(refused.contains(ALREADY_OPEN), "{refused}");
        assert!(refused.contains("next: use that one"), "{refused}");
    }

    let refused = may_start(&person, false, false).unwrap_err();
    assert!(refused.contains("built without a window"), "{refused}");
    assert!(refused.contains("--features window"), "{refused}");
    assert!(refused.contains("`ris summary`"), "{refused}");
}

/// The window's process holds the lock for as long as it lives: a
/// second is refused it meanwhile, and once the first has gone the lock
/// is free again with nothing to clear, the file still being there.
#[test]
fn the_lock_is_held_while_its_holder_lives_and_free_once_it_has_gone() {
    let file = lock_in("held");
    assert!(!held(&file), "no window was ever open");

    let first = take(&file).unwrap().expect("the lock is free");
    assert!(held(&file));
    assert!(take(&file).unwrap().is_none(), "there is one window");
    // Asking whether it is held does not take it.
    assert!(held(&file));

    drop(first);
    assert!(file.exists(), "the file stays");
    let second = wait_to_take(&file);
    assert!(held(&file));
    drop(second);
    drop(wait_to_take(&file));
}

/// The window's lock is owned as every process's lock is
/// (`crate::lock::own`): a path that cannot be opened as a file is an
/// error, said as one; where there is no lock file, no window is open;
/// and the owner names its process in the file.
///
/// What the window answers when the lock is opened and cannot be tried
/// (`try_lock` failing with an error other than `WouldBlock`) is not
/// checked here: no file a test can make gives that error on every
/// system. Decisions D-333 and D-334 record that answer, the one
/// `crate::lock` gives.
#[test]
fn the_window_s_lock_errs_on_a_non_file_and_names_its_owner() {
    let file = lock_in("answers");
    std::fs::create_dir_all(&file).unwrap();
    // A directory is no file to own a lock through.
    assert!(take(&file).is_err(), "an error is said as one");

    let missing = lock_in("answers-missing");
    assert!(!held(&missing), "no lock file, no window");
    let owner = take(&missing).unwrap().expect("the lock is free");
    assert_eq!(
        std::fs::read_to_string(&missing).unwrap(),
        format!("{}\n", std::process::id())
    );
    drop(owner);
}

/// Take the lock in `file` once its holder has gone. The test closes
/// the holder's file to stand for the window's process ending, which
/// cannot unlock as `crate::lock::let_go` does, so another test's child
/// process can keep the lock held for a moment (`crate::until`), and
/// the test waits for it.
fn wait_to_take(file: &Path) -> std::fs::File {
    crate::until::until_some("the first gone, the lock is free to take", &|| {
        take(file).unwrap()
    })
}

#[test]
fn the_window_s_process_is_ris_run_again_to_hold_it_on_a_view() {
    let holder = holder(Path::new("somewhere/ris"), View::Map);
    assert_eq!(holder.program, "somewhere/ris");
    assert_eq!(holder.args, ["ui", "--hold", "--view", "map"]);
    assert!(holder.stays, "it is left running, not waited for");
}
