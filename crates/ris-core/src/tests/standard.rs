use super::*;

fn points(faults: &[Fault]) -> Vec<(&str, Point)> {
    faults.iter().map(|f| (f.field.as_str(), f.point)).collect()
}

const PLAIN: &str = "Does a seat stay shown as holding an item it has finished and not yet merged, \
                     in ris inbox and ris status, as a change already merged made it?";

#[test]
fn a_plain_question_and_plain_options_fail_nothing() {
    let options = [
        "It stays: a seat is shown holding an item from ris claim until its merge",
        "It goes back to how it was: a seat is shown holding an item only until ris done",
        "A new flag, ris down --now, ends the merge; ris down itself is as today",
    ];
    assert_eq!(wording(PLAIN, &options), Vec::new());
}

#[test]
fn a_question_of_two_sentences_or_two_question_marks_is_named() {
    assert_eq!(
        points(&wording("The merge was stopped. Is it started again?", &[])),
        vec![("question", Point::OneSentence)]
    );
    assert_eq!(
        points(&wording("Is it kept? Or is it stopped?", &[])),
        vec![
            ("question", Point::OneSentence),
            ("question", Point::OneQuestion)
        ]
    );
    // A full stop inside a word, and one that ends the text, end no
    // sentence before another.
    assert_eq!(wording("Is version 1.2 kept as it is.", &[]), Vec::new());
}

#[test]
fn an_id_is_found_in_the_question_and_in_each_option() {
    assert_eq!(
        points(&wording(
            "Is I-401 taken out of the work?",
            &["Yes", "No, as D-245 said", "No (I-399's fix stays)"]
        )),
        vec![
            ("question", Point::NoId),
            ("option.1", Point::NoId),
            ("option.2", Point::NoId)
        ]
    );
    // A phase is named by its id, and a word that only begins as an id
    // does is no id.
    assert_eq!(
        wording(
            "Does this wait for P-20, or for the I-beam, or for ID-3?",
            &[]
        ),
        Vec::new()
    );
}

#[test]
fn a_path_is_found_and_words_joined_by_a_slash_are_not() {
    for path in [
        "src/store.rs",
        ".osiris/config.toml",
        "crates/ris/src",
        "(tests/newer_log.rs)",
        "command.rs:59",
        "~/notes",
    ] {
        let question = format!("Is {path} kept?");
        assert!(
            points(&wording(&question, &[])).contains(&("question", Point::NoPath)),
            "{path}"
        );
    }
    assert_eq!(
        wording(
            "Is the item claimed and/or done by 19/12/2026 at 19:36, at a ratio of 1.5:1?",
            &[]
        ),
        Vec::new()
    );
}

#[test]
fn a_name_from_the_code_is_found_and_a_flag_is_not() {
    for name in ["claim_state", "next()", "Harness::run", "`check_ran`,"] {
        let option = format!("keep {name} as it is");
        assert_eq!(
            points(&wording("Which?", &[&option])),
            vec![("option.0", Point::NoCodeName)],
            "{name}"
        );
    }
    assert_eq!(
        wording(
            "Which?",
            &["ris down --at-commit, as GitHub and macOS have it (today)"]
        ),
        Vec::new()
    );
}

#[test]
fn a_case_says_today_and_gives_every_option_a_point() {
    assert_eq!(case("Today ris down stops the merge.", &[1, 2]), Vec::new());
    assert_eq!(
        case("What happens today: the merge is stopped.", &[1, 1]),
        Vec::new()
    );
    assert_eq!(
        points(&case("Where the log lives", &[1, 0, 0])),
        vec![
            ("summary", Point::Today),
            ("option.1", Point::EveryOption),
            ("option.2", Point::EveryOption)
        ]
    );
}

#[test]
fn every_point_is_said_in_its_own_words() {
    let said: Vec<&str> = Point::ALL.iter().map(|p| p.said()).collect();
    for (n, words) in said.iter().enumerate() {
        assert!(!words.is_empty());
        assert!(!said[..n].contains(words), "{words} is said twice");
    }
}

#[test]
fn a_reader_s_point_is_taken_by_its_name_and_recorded_under_it() {
    for point in ReaderPoint::ALL {
        assert_eq!(point.name().parse::<ReaderPoint>(), Ok(*point));
        // The record names it as the command does, with `_` for `-`.
        assert_eq!(
            serde_json::to_value(point).unwrap(),
            serde_json::Value::String(point.name().replace('-', "_"))
        );
    }
}

#[test]
fn a_word_that_names_no_reader_s_point_is_refused_with_every_name_and_what_it_says() {
    let refusal = "plain".parse::<ReaderPoint>().unwrap_err();
    for point in ReaderPoint::ALL {
        let line = format!("  {}: {}", point.name(), point.said());
        assert!(refusal.contains(&line), "{refusal}");
    }
}
