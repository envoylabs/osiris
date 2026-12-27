//! The supervisor's output file: what is kept of it when it is cut, which
//! lines are a given supervisor's, and that a start appends to what an
//! earlier one printed.

use super::{KEPT, LAST, kept, open, said, start_line, start_of};

#[test]
fn a_start_line_gives_back_its_start_and_no_other_line_does() {
    let line = start_line(16752, 0);
    assert_eq!(
        line,
        "supervisor: start recorded at event 16752, 1970-01-01 00:00 UTC"
    );
    assert_eq!(start_of(&line), Some(16752));
    assert_eq!(start_of("supervisor: started"), None);
    assert_eq!(start_of("rook: started (brought up by the person)"), None);
}

#[test]
fn text_that_fits_is_kept_whole() {
    assert_eq!(kept("one\ntwo\n", 8), "one\ntwo\n");
    assert_eq!(kept("one\ntwo\n", 100), "one\ntwo\n");
    assert_eq!(kept("", 0), "");
}

#[test]
fn cutting_keeps_the_newest_lines_whole() {
    let text = "first\nsecond\nthird\n";
    // The place 6 bytes from the end is just after a line break.
    assert_eq!(kept(text, 6), "third\n");
    // One byte more would cut into the end of "second", which goes whole.
    assert_eq!(kept(text, 7), "third\n");
    assert_eq!(kept(text, 13), "second\nthird\n");
    // A newest line longer than the limit is not kept in part.
    assert_eq!(kept("first\nsecond-and-long", 5), "");
    assert!(kept(text, 12).len() <= 12);
}

#[test]
fn a_supervisor_s_lines_are_those_after_its_start_line_up_to_the_next() {
    let text = [
        start_line(3, 0).as_str(),
        "earlier",
        start_line(9, 0).as_str(),
        "supervisor: started",
        "supervisor: could not record exit",
        start_line(12, 0).as_str(),
        "later",
    ]
    .join("\n");
    assert_eq!(
        said(&text, 9),
        ["supervisor: started", "supervisor: could not record exit"]
    );
    assert_eq!(said(&text, 3), ["earlier"]);
    assert_eq!(said(&text, 12), ["later"]);
    assert!(said(&text, 5).is_empty(), "no start line for event 5");
    assert!(said("", 9).is_empty());
}

#[test]
fn only_the_last_lines_of_a_supervisor_are_given() {
    let lines: Vec<String> = (0..LAST + 3).map(|n| format!("line {n}")).collect();
    let text = std::iter::once(start_line(1, 0))
        .chain(lines.iter().cloned())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(said(&text, 1), lines[3..]);
}

#[test]
fn a_start_after_an_earlier_one_leaves_the_earlier_lines_in_the_file() {
    use std::io::Write as _;
    let out = crate::scratch::dir("supervisor-out-append").join("runs/supervisor.out");
    writeln!(open(&out).unwrap(), "the first supervisor's line").unwrap();
    writeln!(open(&out).unwrap(), "the second supervisor's line").unwrap();
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "the first supervisor's line\nthe second supervisor's line\n"
    );
}

#[test]
fn a_file_grown_past_its_size_is_cut_from_its_oldest_end_when_opened() {
    let out = crate::scratch::dir("supervisor-out-cut").join("supervisor.out");
    let line = "a line the supervisor printed\n";
    let grown = line.repeat(KEPT / line.len() + 10);
    std::fs::write(&out, format!("the oldest line\n{grown}")).unwrap();
    drop(open(&out).unwrap());
    let left = std::fs::read_to_string(&out).unwrap();
    assert!(left.len() <= KEPT);
    assert!(!left.contains("the oldest line"));
    assert!(left.starts_with(line) && left.ends_with(line));
}
