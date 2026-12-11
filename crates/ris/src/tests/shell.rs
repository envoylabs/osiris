use super::*;

fn read(command: &str) -> Vec<String> {
    words(command).unwrap_or_else(|why| panic!("{command:?} is read: {why:?}"))
}

#[test]
fn a_plain_command_is_its_words() {
    assert_eq!(read("ris claim I-7"), ["ris", "claim", "I-7"]);
    assert_eq!(read("  git   status\t"), ["git", "status"]);
}

/// Every commit has brackets, a colon and a line break inside a quoted
/// argument: what is inside quotes is one word, whatever it holds.
#[test]
fn what_is_inside_quotes_is_one_word() {
    assert_eq!(
        read("git commit -m \"feat(scope): a | b; c > d\" -m \"Item: I-7\nAgent: rook\""),
        [
            "git",
            "commit",
            "-m",
            "feat(scope): a | b; c > d",
            "-m",
            "Item: I-7\nAgent: rook"
        ]
    );
    assert_eq!(
        read("git commit -m 'costs $5 and `more` # no comment'"),
        ["git", "commit", "-m", "costs $5 and `more` # no comment"]
    );
}

#[test]
fn quotes_and_backslashes_join_into_one_word() {
    assert_eq!(read(r#"a'b c'"d e"\ f"#), ["ab cd e f"]);
    assert_eq!(read("ris send rook ''"), ["ris", "send", "rook", ""]);
    assert_eq!(read(r"git log \|"), ["git", "log", "|"]);
    // Inside double quotes a backslash escapes only what a shell would
    // otherwise act on there.
    assert_eq!(read(r#"x "a \"b\" \$c \\ \n""#), ["x", r#"a "b" $c \ \n"#]);
}

/// What only makes more arguments is kept as written.
#[test]
fn a_pattern_is_an_argument() {
    assert_eq!(
        read("git add src/*.rs ~/x {a,b}"),
        ["git", "add", "src/*.rs", "~/x", "{a,b}"]
    );
    assert_eq!(read("git show HEAD#1"), ["git", "show", "HEAD#1"]);
}

#[test]
fn an_operator_outside_quotes_is_refused() {
    for (command, operator) in [
        ("ris ready | cat", '|'),
        ("ris ready && rm -r x", '&'),
        ("ris ready; rm -r x", ';'),
        ("ris ready > out", '>'),
        ("ris send rook < file", '<'),
        ("(ris ready)", '('),
        ("ris ready &", '&'),
    ] {
        assert_eq!(
            words(command),
            Err(Unreadable::Operator(operator)),
            "{command}"
        );
    }
}

#[test]
fn a_substitution_is_refused_wherever_a_shell_expands_it() {
    for command in [
        "ris send rook $(cat secret)",
        "ris send rook `cat secret`",
        "ris send rook $HOME",
        "ris send rook \"$(cat secret)\"",
        "ris send rook \"`cat secret`\"",
        "git commit -m \"costs $5\"",
    ] {
        assert_eq!(words(command), Err(Unreadable::Substitution), "{command}");
    }
}

#[test]
fn a_variable_set_in_front_is_refused() {
    assert_eq!(
        words("RIS_AGENT=person ris decide D-1 0"),
        Err(Unreadable::Assignment("RIS_AGENT".into()))
    );
    assert_eq!(
        words("_x1=2 git status"),
        Err(Unreadable::Assignment("_x1".into()))
    );
    // Not in front, it is an argument.
    assert_eq!(
        read("git -c user.name=x status"),
        ["git", "-c", "user.name=x", "status"]
    );
    // A first word that is not a name set is a program, allowed or not.
    assert_eq!(read("./a=b"), ["./a=b"]);
}

#[test]
fn a_line_break_or_a_comment_outside_quotes_is_refused() {
    assert_eq!(words("ris ready\nrm -r x"), Err(Unreadable::LineBreak));
    assert_eq!(words("ris ready \\\n --all"), Err(Unreadable::LineBreak));
    assert_eq!(words("ris ready # then"), Err(Unreadable::Comment));
}

#[test]
fn what_is_left_open_or_empty_is_refused() {
    assert_eq!(words("git commit -m 'open"), Err(Unreadable::Unclosed));
    assert_eq!(words("git commit -m \"open"), Err(Unreadable::Unclosed));
    assert_eq!(words("git log \\"), Err(Unreadable::Unclosed));
    assert_eq!(words(""), Err(Unreadable::Empty));
    assert_eq!(words("   "), Err(Unreadable::Empty));
}
