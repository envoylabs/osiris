use super::*;

/// A store in a directory of the test's own, which `test` names: each
/// test gives a name no other test of this file gives.
fn temp_store(test: &str) -> EvidenceStore {
    EvidenceStore::open(crate::scratch::dir(&format!("evidence-test-{test}"))).unwrap()
}

/// An id names evidence by `E-` or `E`, in either case, and at least
/// eight hex digits, which come back in lower case; anything shorter,
/// or not hex, or of another kind, names none.
#[test]
fn an_id_names_evidence_by_the_start_of_its_hash() {
    for (id, hex) in [
        ("E-1a2b3c4d", "1a2b3c4d"),
        ("E1A2B3C4D", "1a2b3c4d"),
        ("e-1A2b3c4d5e", "1a2b3c4d5e"),
    ] {
        assert_eq!(named_start(id).as_deref(), Some(hex), "{id}");
    }
    for id in ["E-1a2b3c4", "E-1a2b3c4g", "I-12345678", "E-", "D-1"] {
        assert_eq!(named_start(id), None, "{id}");
    }
}

/// A start names the one id whose hash begins with it; with none or
/// several, it names none and says how many.
#[test]
fn a_start_names_one_of_some_ids_only_where_one_has_it() {
    let id = |hex: &str| EvidenceId(Hash::from_hex(&hex.repeat(32)).unwrap());
    let ids = [id("ab"), id("ac"), id("b1")];
    assert_eq!(starting(ids, "ab"), Starting::One(id("ab")));
    assert_eq!(starting(ids, "b1b1b1b1"), Starting::One(id("b1")));
    assert_eq!(starting(ids, "a"), Starting::Many(2));
    assert_eq!(starting(ids, ""), Starting::Many(3));
    assert_eq!(starting(ids, "c"), Starting::None);
    assert_eq!(starting([], "ab"), Starting::None);
}

#[test]
fn a_blob_round_trips_and_is_named_by_its_hash() {
    let store = temp_store("round-trip");
    let id = store.put(b"test output\nok\n").unwrap();
    assert_eq!(id, EvidenceStore::id_of(b"test output\nok\n"));
    assert_eq!(store.get(id).unwrap().unwrap(), b"test output\nok\n");
    assert!(store.has(id));
    // The known SHA-256 of the empty string pins the hash function.
    assert_eq!(
        EvidenceStore::id_of(b"").0.to_hex(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn putting_the_same_content_twice_is_one_blob() {
    let store = temp_store("same-twice");
    let a = store.put(b"same").unwrap();
    let b = store.put(b"same").unwrap();
    assert_eq!(a, b);
    assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 1);
}

#[test]
fn a_missing_blob_is_none_and_a_tampered_one_is_an_error() {
    let store = temp_store("missing-or-tampered");
    let absent = EvidenceId(Hash([9; 32]));
    assert!(store.get(absent).unwrap().is_none());
    let id = store.put(b"original").unwrap();
    fs::write(store.path_of(id), b"tampered").unwrap();
    assert_eq!(
        store.get(id).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn a_prefix_finds_one_blob_none_many_or_a_changed_one() {
    let store = temp_store("find");
    let id = store.put(b"original").unwrap();
    let hex = id.0.to_hex();
    assert_eq!(
        store.find(&hex[..8]).unwrap(),
        Found::One(id, b"original".to_vec())
    );
    assert_eq!(
        store.find(&hex).unwrap(),
        Found::One(id, b"original".to_vec())
    );
    // A prefix no stored id has: a first digit other than the one blob's.
    let other = if hex.starts_with('0') { "1" } else { "0" };
    assert_eq!(store.find(other).unwrap(), Found::None);
    // The empty prefix begins every id.
    store.put(b"another").unwrap();
    assert_eq!(store.find("").unwrap(), Found::Many(2));
    fs::write(store.path_of(id), b"tampered").unwrap();
    assert_eq!(store.find(&hex).unwrap(), Found::Changed(id));
}
