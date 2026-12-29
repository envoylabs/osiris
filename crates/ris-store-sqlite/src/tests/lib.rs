#[path = "../../../ris-core/src/tests/clock.rs"]
mod clock;
#[path = "../../../ris-core/src/tests/command_inputs.rs"]
mod command_inputs;
#[path = "../../../ris/src/tests/scratch.rs"]
mod scratch;
use super::*;
use clock::AT;
use command_inputs::{salt_at, t};
use ris_core::command::{Command, apply, seal};
use ris_core::ids::{AgentName, CheckId, ItemId};
use ris_core::primitives::ItemState;
use ris_core::state::State;
use ris_core::text::{Policy, Text};
use ris_core::unknown::Unknown;
use std::path::PathBuf;

/// A store's path in a directory of its own, named for the test: each
/// test gives a name no other gives.
fn temp_db(name: &str) -> PathBuf {
    let dir = scratch::dir(&format!("store-test-{name}"));
    dir.join(format!("{name}.sqlite"))
}

/// Load, apply, seal, append: what the CLI does per command.
fn run(store: &SqliteStore, c: &Command) -> Result<(), StoreError> {
    let state = store.load()?;
    let effects = apply(&state, c).map_err(|r| StoreError::Backend(r.to_string()))?;
    store.append(&seal(&state, effects, AT, salt_at))
}

fn scripted(store: &SqliteStore) {
    [
        Command::PhaseOpen {
            goal: t("slice"),
            move_on: false,
            branch: None,
        },
        Command::ItemAdd {
            tag: ris_core::command::Tag::Open,
            goal: t("first"),
            checks: vec![CheckId("test".into())],
            depends_on: vec![],
            carries: vec![],
            reworks: ris_core::command::Rework::Unstated,
            further: false,
            by: ris_core::ids::Actor::Person,
        },
        Command::Claim {
            item: ItemId(1),
            agent: AgentName("heron".into()),
        },
    ]
    .iter()
    .for_each(|c| run(store, c).unwrap());
}

#[test]
fn appends_persist_and_reload_to_the_same_state() {
    let path = temp_db("persist");
    let live = {
        let store = SqliteStore::open(&path).unwrap();
        scripted(&store);
        store.load().unwrap()
    };
    let reopened = SqliteStore::open(&path).unwrap();
    let log = reopened.read_all().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(State::fold(&log).unwrap(), live);
    assert_eq!(reopened.load().unwrap(), live);
    assert_eq!(reopened.head().unwrap(), (3, log[2].hash));
}

#[test]
fn an_append_that_does_not_follow_the_head_is_a_conflict() {
    let store = SqliteStore::in_memory().unwrap();
    scripted(&store);
    let stale = {
        let log = store.read_all().unwrap();
        State::fold(&log[..2]).unwrap()
    };
    let effects = apply(
        &stale,
        &Command::Claim {
            item: ItemId(1),
            agent: AgentName("wren".into()),
        },
    )
    .unwrap();
    let events = seal(&stale, effects, AT, salt_at);
    let err = store.append(&events).unwrap_err();
    assert!(matches!(err, StoreError::Conflict { len: 3, .. }));
    assert_eq!(store.head().unwrap().0, 3, "nothing was appended");
}

#[test]
fn concurrent_claimers_from_separate_connections_get_one_winner() {
    let path = temp_db("concurrent");
    {
        let store = SqliteStore::open(&path).unwrap();
        run(
            &store,
            &Command::PhaseOpen {
                goal: t("slice"),
                move_on: false,
                branch: None,
            },
        )
        .unwrap();
        run(
            &store,
            &Command::ItemAdd {
                tag: ris_core::command::Tag::Open,
                goal: t("contested"),
                checks: vec![],
                depends_on: vec![],
                carries: vec![],
                reworks: ris_core::command::Rework::Unstated,
                further: false,
                by: ris_core::ids::Actor::Person,
            },
        )
        .unwrap();
    }
    let agents = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let handles: Vec<_> = agents
        .iter()
        .map(|name| {
            let path = path.clone();
            let name = (*name).to_owned();
            std::thread::spawn(move || {
                let store = SqliteStore::open(&path).unwrap();
                // Each claimer's salts differ from every other's.
                let seed = name.as_bytes()[0];
                let salt = move |seq: u64| Salt([seed.wrapping_add(seq as u8); 16]);
                // Retry on conflict, as the CLI will; stop on a refusal.
                for _ in 0..50 {
                    let state = store.load().unwrap();
                    let c = Command::Claim {
                        item: ItemId(1),
                        agent: AgentName(name.clone()),
                    };
                    let effects = match apply(&state, &c) {
                        Ok(e) => e,
                        Err(_) => return false,
                    };
                    match store.append(&seal(&state, effects, AT, salt)) {
                        Ok(()) => return true,
                        Err(StoreError::Conflict { .. }) => continue,
                        Err(e) => panic!("{e}"),
                    }
                }
                panic!("never settled");
            })
        })
        .collect();
    let wins = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|&w| w)
        .count();
    assert_eq!(wins, 1, "exactly one claim succeeds");
    let store = SqliteStore::open(&path).unwrap();
    let state = store.load().unwrap();
    assert_eq!(state.len, 3, "one claim event, no gaps, no extras");
    assert!(matches!(
        state.items[&ItemId(1)].state,
        ItemState::Claimed { .. }
    ));
    ris_core::event::verify(&store.read_all().unwrap()).unwrap();
}

#[test]
fn a_file_with_another_schema_version_is_refused() {
    let path = temp_db("schema");
    {
        let store = SqliteStore::open(&path).unwrap();
        store
            .conn
            .execute(
                "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
                [],
            )
            .unwrap();
    }
    let err = match SqliteStore::open(&path) {
        Ok(_) => panic!("a foreign schema version must be refused"),
        Err(e) => e,
    };
    assert!(matches!(err, StoreError::Backend(ref m) if m.contains("schema version 99")));
}

/// A schema-1 file, written as the first release wrote it: no `at`
/// column, format-version-1 events.
#[test]
fn a_schema_1_file_is_upgraded_in_place() {
    let path = temp_db("schema1");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta VALUES ('schema_version', '1');
                 CREATE TABLE events (
                     seq INTEGER PRIMARY KEY, version INTEGER NOT NULL, prev BLOB NOT NULL,
                     structure TEXT NOT NULL, text_hash BLOB NOT NULL, salt BLOB, text TEXT,
                     hash BLOB NOT NULL);",
        )
        .unwrap();
        // Build two v1 events by hand with v1's hash rule.
        use sha2::{Digest, Sha256};
        fn digest(domain: &str, parts: &[&[u8]]) -> [u8; 32] {
            parts
                .iter()
                .fold(Sha256::new().chain_update(domain.as_bytes()), |h, p| {
                    h.chain_update((p.len() as u64).to_be_bytes())
                        .chain_update(p)
                })
                .finalize()
                .into()
        }
        // The structure as format version 1 stored it: the old JSON
        // form, written out, since the old types no longer exist.
        let steps = [
            (
                r#"{"event":"PhaseOpened","phase":1}"#,
                r#"{"goal":"old phase"}"#,
            ),
            (
                r#"{"event":"ItemAdded","item":1,"phase":1,"checks":[],"depends_on":[]}"#,
                r#"{"goal":"old item"}"#,
            ),
        ];
        // Each event's hash is the next one's `prev`.
        steps
            .iter()
            .enumerate()
            .fold([0u8; 32], |prev, (i, (structure_json, text))| {
                let salt = [i as u8 + 1; 16];
                let text_hash = digest("ris-text-v1", &[&salt, text.as_bytes()]);
                let hash = digest(
                    "ris-event-v1",
                    &[&prev, structure_json.as_bytes(), &text_hash],
                );
                conn.execute(
                    "INSERT INTO events VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        i as i64 + 1,
                        prev.as_slice(),
                        structure_json,
                        text_hash.as_slice(),
                        salt.as_slice(),
                        text,
                        hash.as_slice()
                    ],
                )
                .unwrap();
                hash
            });
    }
    let store = SqliteStore::open(&path).unwrap();
    let log = store.read_all().unwrap();
    assert_eq!(log.len(), 2);
    assert!(log.iter().all(|e| e.version == 3 && e.at == 0));
    ris_core::event::verify(&log).unwrap();
    let state = store.load().unwrap();
    assert_eq!(state.items.size(), 1);
    let version: String = store
        .conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "3");
    // Reopening is a no-op, and new events carry their time.
    drop(store);
    let store = SqliteStore::open(&path).unwrap();
    run(&store, &Command::PhaseClose).unwrap();
    let log = store.read_all().unwrap();
    assert_eq!(log[2].at, AT);
}

#[test]
fn an_event_of_a_kind_this_build_does_not_know_is_named_as_such() {
    let store = SqliteStore::in_memory().unwrap();
    scripted(&store);
    // A newer build's event, as it would be stored: a kind this build
    // has no variant for.
    store
        .conn
        .execute(
            "UPDATE events SET structure = ?1 WHERE seq = 3",
            [r#"{"event":"a_kind_no_build_has","seat":"heron"}"#],
        )
        .unwrap();
    assert_eq!(
        store.read_all(),
        Err(StoreError::Newer {
            seq: 3,
            unknown: Unknown::Kind("a_kind_no_build_has".into())
        })
    );
    assert_eq!(store.read_from(1).unwrap_err(), store.load().unwrap_err());
}

#[test]
fn an_event_of_a_known_kind_with_a_field_this_build_does_not_know_is_named_as_such() {
    let store = SqliteStore::in_memory().unwrap();
    scripted(&store);
    // A newer build's event, as it would be stored: a kind this build
    // knows, with a key the newer build added to it.
    store
        .conn
        .execute(
            "UPDATE events SET structure = ?1 WHERE seq = 3",
            [r#"{"event":"run_stopped","seat":"heron","status":0,"a_field_no_build_has":1}"#],
        )
        .unwrap();
    assert_eq!(
        store.read_all(),
        Err(StoreError::Newer {
            seq: 3,
            unknown: Unknown::Field {
                kind: "run_stopped".into(),
                field: "a_field_no_build_has".into()
            }
        })
    );
    assert_eq!(store.read_from(1).unwrap_err(), store.load().unwrap_err());
}

#[test]
fn a_structure_that_does_not_decode_for_another_cause_is_the_engines_error() {
    let known_kind_cut_short = r#"{"event":"run_stopped"}"#;
    assert!(matches!(
        decode_structure(7, known_kind_cut_short),
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        decode_structure(7, "not json"),
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        decode_structure(7, r#"{"event":"run_stopped","seat":"heron","status":0}"#),
        Ok(Structure::RunStopped { .. })
    ));
}

#[test]
fn redacted_text_round_trips_as_null() {
    let store = SqliteStore::in_memory().unwrap();
    let state = State::default();
    let effects = apply(
        &state,
        &Command::PhaseOpen {
            goal: t("secretish"),
            move_on: false,
            branch: None,
        },
    )
    .unwrap();
    let events: Vec<Event> = seal(&state, effects, AT, salt_at)
        .into_iter()
        .map(Event::redacted)
        .collect();
    store.append(&events).unwrap();
    let back = store.read_all().unwrap();
    assert_eq!(back, events);
    assert_eq!(
        ris_core::event::verify(&back).unwrap().missing_text,
        vec![1]
    );
}

/// A second taker waits for as long as the lock is held, through many
/// turns of its wait, and takes it once it is let go.
#[test]
fn the_merge_lock_is_waited_for_while_it_is_held() {
    use std::time::Duration;
    let path = temp_db("lock");
    let held = MergeLock::acquire(&path, Duration::from_millis(0)).unwrap();
    let (taken, told) = std::sync::mpsc::channel();
    let waiter = {
        let path = path.clone();
        std::thread::spawn(move || {
            let lock = MergeLock::acquire(&path, Duration::from_millis(10));
            taken.send(lock.is_ok()).unwrap();
            lock
        })
    };
    // A fixed wait, whose length is what is checked: thirty turns of
    // the waiter's wait pass and it has neither taken the lock nor given
    // up.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        told.try_recv().is_err(),
        "the waiter is still waiting past its turn"
    );
    drop(held);
    assert_eq!(
        told.recv_timeout(crate::until::DEADLINE),
        Ok(true),
        "the waiter takes the lock once it is let go"
    );
    // Dropped, the waiter's lock is let go in turn.
    drop(waiter.join().unwrap().unwrap());
    MergeLock::acquire(&path, Duration::from_millis(0)).unwrap();
}

/// The variable that gives, to [`hold_the_merge_lock_until_killed`], the
/// lock to take.
const HOLD_LOCK_AT: &str = "RIS_TEST_HOLD_MERGE_LOCK_AT";

/// Not a test of its own: the child process of
/// [`the_merge_lock_is_let_go_when_its_holder_dies`]. It takes the lock
/// given by [`HOLD_LOCK_AT`], writes a file beside it to say so, and
/// blocks on its standard input, which is never closed, until killed.
/// Run with no such variable, as in a run of every test with the ignored
/// ones included, it is not that child, and returns at once.
#[test]
#[ignore = "run only as the child of the_merge_lock_is_let_go_when_its_holder_dies"]
fn hold_the_merge_lock_until_killed() {
    let Some(path) = std::env::var_os(HOLD_LOCK_AT).map(PathBuf::from) else {
        return;
    };
    let _held = MergeLock::acquire(&path, std::time::Duration::from_millis(10)).unwrap();
    std::fs::write(path.with_extension("held"), "").unwrap();
    let _ = std::io::stdin().lines().count();
}

/// The operating system lets the lock go when the process that holds it
/// dies, without its letting go: a held lock has a live holder, which is
/// why a merge may wait for it for as long as it is held.
#[test]
fn the_merge_lock_is_let_go_when_its_holder_dies() {
    use std::process::{Command, Stdio};
    use std::time::Duration;
    let path = temp_db("lock-holder-dies");
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "tests::hold_the_merge_lock_until_killed",
        ])
        .env(HOLD_LOCK_AT, &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Mutable by interface: `std::process::Child` is killed and waited
    // on through `&mut self`, and std offers no other way.
    let mut child = child;
    let held = path.with_extension("held");
    crate::until::until("the child took the lock", || held.exists());
    let (taken, told) = std::sync::mpsc::channel();
    let waiter = {
        let path = path.clone();
        std::thread::spawn(move || {
            let lock = MergeLock::acquire(&path, Duration::from_millis(10));
            taken.send(lock.is_ok()).unwrap();
            lock
        })
    };
    // A fixed wait, whose length is what is checked: for thirty turns of
    // the waiter's wait, the lock stays with the child.
    assert!(
        told.recv_timeout(Duration::from_millis(300)).is_err(),
        "the lock is not taken while the child holds it"
    );
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(
        told.recv_timeout(crate::until::DEADLINE),
        Ok(true),
        "the waiter takes the lock once its holder is killed"
    );
    drop(waiter.join().unwrap().unwrap());
}

/// A try at the lock takes it when it is free, and gives none at once
/// while another holds it.
#[test]
fn a_try_at_the_merge_lock_does_not_wait() {
    let path = temp_db("lock-try");
    let held = MergeLock::try_acquire(&path)
        .unwrap()
        .expect("a free lock is taken");
    assert!(
        MergeLock::try_acquire(&path).unwrap().is_none(),
        "a held lock is not taken"
    );
    drop(held);
    assert!(
        MergeLock::try_acquire(&path).unwrap().is_some(),
        "a lock let go is taken"
    );
}

/// A lock that cannot be taken for a cause other than another holder is
/// refused at once, in words that say so.
#[test]
fn the_merge_lock_says_why_it_was_not_taken() {
    let path = temp_db("lock-nowhere")
        .join("no such directory")
        .join("merge.lock");
    let err = MergeLock::acquire(&path, std::time::Duration::from_millis(10))
        .err()
        .expect("a lock in a directory that does not exist is not taken")
        .to_string();
    assert!(
        err.contains("could not be taken, for a cause other than another merge holding it"),
        "{err}"
    );
}

/// The append-path bench: at least a hundred times five agents'
/// peak, taken as ten events a second, so 1,000 events a second on
/// a file-backed store with one transaction per event.
#[test]
fn append_path_has_headroom() {
    let path = temp_db("bench");
    let store = SqliteStore::open(&path).unwrap();
    let n = 2_000u64;
    let started = std::time::Instant::now();
    let state = (0..n).fold(State::default(), |state, i| {
        let c = if i == 0 {
            Command::PhaseOpen {
                goal: t("bench"),
                move_on: false,
                branch: None,
            }
        } else {
            Command::ItemAdd {
                tag: ris_core::command::Tag::Open,
                goal: t("an item with a goal of ordinary length, say this long"),
                checks: vec![CheckId("test".into())],
                depends_on: vec![],
                carries: vec![],
                reworks: ris_core::command::Rework::Unstated,
                further: false,
                by: ris_core::ids::Actor::Person,
            }
        };
        let events = seal(&state, apply(&state, &c).unwrap(), AT, salt_at);
        store.append(&events).unwrap();
        state.after(&events).unwrap()
    });
    let secs = started.elapsed().as_secs_f64();
    let rate = n as f64 / secs;
    eprintln!("append path: {rate:.0} events/s ({n} events in {secs:.2}s)");
    assert!(rate >= 1_000.0, "append path too slow: {rate:.0} events/s");
    // The CLI loads (reads, verifies, folds) the whole log before
    // each command; report what that costs at this size.
    let started = std::time::Instant::now();
    let loaded = store.load().unwrap();
    assert_eq!(loaded, state);
    eprintln!(
        "load of {n} events: {:.1}ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
}
