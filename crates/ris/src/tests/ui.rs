use ris_core::ids::AgentName;
use std::time::{Duration, Instant};

use super::*;

/// A lock file's path in a directory of the test's own, named in its
/// canonical form, with no file there yet.
fn lock_in(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap().join("inner/ui.lock")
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

// A child spawned by another test can inherit the descriptor until it execs.
fn wait_to_take(file: &Path) -> std::fs::File {
    const LOCK_DEADLINE: Duration = Duration::from_secs(10);
    let started = Instant::now();
    loop {
        if let Some(lock) = take(file).unwrap() {
            return lock;
        }
        assert!(
            started.elapsed() < LOCK_DEADLINE,
            "the first gone, the lock is still held after {:?}: last seen held at {:?}",
            LOCK_DEADLINE,
            started.elapsed()
        );
        std::thread::yield_now();
    }
}

#[test]
fn the_window_s_process_is_ris_run_again_to_hold_it_on_a_view() {
    let holder = holder(Path::new("somewhere/ris"), View::Map);
    assert_eq!(holder.program, "somewhere/ris");
    assert_eq!(holder.args, ["ui", "--hold", "--view", "map"]);
    assert!(holder.stays, "it is left running, not waited for");
}
