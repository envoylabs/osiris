use super::*;

/// A project directory of the test's own, in canonical form, with the
/// state directory the lock lives under; removed when dropped.
struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("ris-merge-lock-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join(DIR)).unwrap();
        Self(base)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn holder_of(of: &str, seat: &str) -> Holder {
    Holder {
        of: of.into(),
        seat: seat.into(),
    }
}

#[test]
fn a_record_reads_back_as_the_holder_it_names() {
    let h = holder_of("I-379", "heron");
    assert_eq!(parse(&record_text(&h)), Some(h));
    assert_eq!(parse(""), None);
    assert_eq!(parse("I-379"), None);
    assert_eq!(parse("I-379 heron more"), None);
}

#[test]
fn the_waiting_line_names_the_holder_or_says_none_is_known() {
    assert_eq!(
        waiting_line(Some(&holder_of("I-379", "heron"))),
        "waiting for the merge lock: I-379 (heron) is merging; this merge goes on when it ends"
    );
    assert_eq!(
        waiting_line(None),
        "waiting for the merge lock: another merge holds it; this merge goes on when it ends"
    );
}

/// The merge that takes the lock is named while it holds it, and no
/// longer once it lets it go; a merge that finds it free says nothing.
#[test]
fn the_holder_is_named_while_it_holds_the_lock() {
    let root = Root::new("named");
    assert_eq!(holder(&root.0), None, "no record, no holder");
    let me = holder_of("I-7", "rook");
    let held = take(&root.0, &me, |line| {
        panic!("a free lock is waited for: {line}")
    })
    .unwrap();
    assert_eq!(holder(&root.0), Some(me));
    drop(held);
    assert_eq!(holder(&root.0), None);
    assert!(
        !holder_file(&root.0).exists(),
        "the record goes with the lock"
    );
}

/// A record whose holder is gone names no one: its file is there, but
/// nothing holds its lock.
#[test]
fn a_record_left_by_a_holder_that_is_gone_names_no_one() {
    let root = Root::new("stale");
    fs::write(
        holder_file(&root.0),
        record_text(&holder_of("I-3", "finch")),
    )
    .unwrap();
    assert_eq!(holder(&root.0), None);
}

/// A merge that finds the lock held says once which merge holds it,
/// waits, and takes the lock, naming itself, once the holder lets it go.
#[test]
fn a_merge_that_waits_names_the_holder_and_takes_the_lock_after_it() {
    let root = Root::new("waits");
    let first = holder_of("I-1", "heron");
    let held = take(&root.0, &first, |line| panic!("waited: {line}")).unwrap();
    let (said, heard) = std::sync::mpsc::channel();
    let waiter = {
        let dir = root.0.clone();
        std::thread::spawn(move || {
            let second = holder_of("I-2", "rook");
            take(&dir, &second, |line| said.send(line.to_owned()).unwrap()).map(|held| {
                let named = holder(&dir);
                drop(held);
                named
            })
        })
    };
    assert_eq!(
        heard.recv().unwrap(),
        "waiting for the merge lock: I-1 (heron) is merging; this merge goes on when it ends"
    );
    assert_eq!(holder(&root.0), Some(first), "the first still holds it");
    drop(held);
    assert_eq!(
        waiter.join().unwrap().unwrap(),
        Some(holder_of("I-2", "rook")),
        "the waiter takes the lock and is named"
    );
    assert!(heard.try_recv().is_err(), "the line is said once");
}
