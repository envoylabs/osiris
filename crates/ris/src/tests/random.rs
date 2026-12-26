use super::*;

/// The text is 32 characters, each a lowercase hex digit.
#[test]
fn hex128_is_32_hex_digits() {
    let text = hex128().expect("the random source gives a value");
    assert_eq!(text.len(), 32, "{text}");
    assert!(
        text.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
        "{text}"
    );
}

/// Two draws differ: 128 bits repeat by chance with odds no run meets.
#[test]
fn two_draws_of_hex128_differ() {
    let first = hex128().expect("the random source gives a value");
    let second = hex128().expect("the random source gives a value");
    assert_ne!(first, second);
}
