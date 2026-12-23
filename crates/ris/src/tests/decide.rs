use super::*;

#[test]
fn a_digit_picks_only_an_option_that_exists() {
    assert_eq!(key('0', 2), Some(Key::Pick(0)));
    assert_eq!(key('1', 2), Some(Key::Pick(1)));
    assert_eq!(key('2', 2), None);
    assert_eq!(key('s', 2), Some(Key::Skip));
    assert_eq!(key('o', 2), Some(Key::Own));
    assert_eq!(key('O', 0), Some(Key::Own));
    assert_eq!(key('q', 2), Some(Key::Quit));
    assert_eq!(key('x', 2), None);
    assert_eq!(key('\n', 2), None);
}

/// Enough lines that a read nested in the last for each would overflow
/// a test thread's stack.
const MANY: usize = 1_000_000;

#[test]
fn keys_that_are_no_answer_are_read_past_however_many_there_are() {
    let picked = format!("{}1\n", "\n".repeat(MANY));
    let (_, k) = next_key(Lines(picked.as_bytes()), 2).unwrap();
    assert_eq!(k, Key::Pick(1));
    let blank = "\n".repeat(MANY);
    let (_, k) = next_key(Lines(blank.as_bytes()), 2).unwrap();
    assert_eq!(k, Key::Quit);
}

#[test]
fn an_own_answer_left_empty_asks_again_however_often_it_is() {
    let id = DecisionId(1);
    let empties = format!("{}o\n  mine \n", "o\n\n".repeat(MANY / 2));
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    let (_, asked) = ask(Lines(empties.as_bytes()), &mut io::sink(), id, 2).unwrap();
    assert_eq!(asked, Asked::Own("mine".to_owned()));
    let ended = "o\n\n".repeat(MANY / 2);
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    let (_, asked) = ask(Lines(ended.as_bytes()), &mut io::sink(), id, 2).unwrap();
    assert_eq!(asked, Asked::Quit);
}

#[test]
fn lines_give_a_key_per_line_and_a_rationale_line() {
    let (input, k) = Lines("1\nbecause it is cheap\n\n".as_bytes())
        .key()
        .unwrap();
    assert_eq!(k, Some('1'));
    let (input, line) = input.line().unwrap();
    assert_eq!(line, "because it is cheap");
    let (input, k) = input.key().unwrap();
    assert_eq!(k, Some(' '));
    let (input, k) = input.key().unwrap();
    assert_eq!(k, None);
    let (_, line) = input.line().unwrap();
    assert_eq!(line, "");
}
