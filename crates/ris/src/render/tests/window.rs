use super::*;

fn words() -> Words<'static> {
    Words {
        open: "shows this thing",
        opened: "keeps this thing current",
        not_opened: "  next: another way",
    }
}

/// A window open already: the view's title and what it does with the
/// result.
#[test]
fn a_window_open_already_is_said_with_the_view_and_its_words() {
    assert_eq!(
        line(View::Map, &words(), &Shown::AlreadyOpen),
        "the window on the work is already open: its Map view shows this thing"
    );
}

/// A window opened: the view's title, what it does with the result, and
/// that it stays.
#[test]
fn a_window_opened_is_said_with_the_view_and_that_it_stays() {
    assert_eq!(
        line(View::Leap, &words(), &Shown::Opened),
        "opened the window on the work on its Leap view, which keeps this thing current; \
         it stays until you close it"
    );
}

/// No window: the first line of why, and under it what the words put
/// there.
#[test]
fn no_window_is_said_with_the_first_line_of_why_and_what_follows() {
    assert_eq!(
        line(
            View::Map,
            &words(),
            &Shown::NotOpened("no display\nmore of why".to_owned())
        ),
        "the window on the work did not open: no display\n  next: another way"
    );
}
