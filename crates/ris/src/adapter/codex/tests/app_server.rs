use super::*;

/// The answer to the request for the rate limits, in the shape of the
/// page's example: both windows, the second with no length given.
const ANSWER: &str = r#"{"id":1,"result":{"rateLimits":{"primary":{"usedPercent":42,"windowDurationMins":300,"resetsAt":1798143000},"secondary":{"usedPercent":7.5,"windowDurationMins":null,"resetsAt":1798700000}}}}"#;

/// The answer to `initialize`.
const INITIALIZED: &str = r#"{"id":0,"result":{"userAgent":"codex"}}"#;

/// What the shell's stand-in for the app server is given to run: read
/// the `initialize` request and answer it, then read the two lines ris
/// writes after that answer and print `answer` (a constant, quoted for
/// the shell by the caller).
fn answering(answer: &str) -> String {
    format!("read a; printf '%s\\n' '{INITIALIZED}'; read b; read c; printf '%s\\n' '{answer}'")
}

/// The stand-in for the tool's app server: `/bin/sh` running `script`,
/// taken through the conversation [`ask`] has with the tool.
fn stand_in(script: &str, bound: Duration) -> Result<Vec<Window>, String> {
    converse("/bin/sh", &["-c", script], &conversation(), bound).and_then(|r| limits(&r))
}

/// The bound of an exchange with a stand-in that answers or ends: the
/// tests' one deadline, which bounds a hang.
use crate::until::DEADLINE as BOUND;

/// The answer to the request for the rate limits that `line` gives, read
/// into windows.
fn read(line: &str) -> Option<Result<Vec<Window>, String>> {
    answer_to(READ_LIMITS, line).map(|r| r.and_then(|result| limits(&result)))
}

#[test]
fn initialize_is_written_alone_and_answered_before_initialized_and_the_read() {
    let parsed = |step: &Step| -> Vec<Value> {
        step.lines
            .iter()
            .map(|l| serde_json::from_str(l).expect("each line is JSON"))
            .collect()
    };
    let [first, second] = conversation();
    let opening = parsed(&first);
    assert_eq!(opening.len(), 1, "initialize is written alone");
    assert_eq!(opening[0]["method"], "initialize");
    assert_eq!(opening[0]["id"], 0);
    assert_eq!(opening[0]["params"]["clientInfo"]["name"], "ris");
    assert!(opening[0]["params"]["clientInfo"]["version"].is_string());
    assert_eq!(
        first.awaits, 0,
        "the first step ends at initialize's answer"
    );
    assert_eq!(
        parsed(&second),
        vec![
            json!({ "method": "initialized" }),
            json!({ "method": "account/rateLimits/read", "id": 1 })
        ]
    );
    assert_eq!(
        second.awaits, 1,
        "the second step ends at the read's answer"
    );
    assert!(
        [first, second]
            .iter()
            .flat_map(|s| &s.lines)
            .all(|l| !l.contains("jsonrpc")),
        "no line has a jsonrpc member"
    );
}

#[test]
fn the_answer_gives_both_windows_by_the_tools_names_with_their_lengths() {
    assert_eq!(
        read(ANSWER),
        Some(Ok(vec![
            Window {
                name: "primary".to_owned(),
                used: 0.42,
                resets_at: Some(1_798_143_000_000),
                length_mins: Some(300),
            },
            Window {
                name: "secondary".to_owned(),
                used: 0.075,
                resets_at: Some(1_798_700_000_000),
                length_mins: None,
            },
        ]))
    );
}

#[test]
fn an_error_to_either_request_is_the_tools_words() {
    let read_error = r#"{"id":1,"error":{"code":-32600,"message":"not logged in"}}"#;
    let Some(Err(words)) = read(read_error) else {
        panic!("an error is no report: {:?}", read(read_error));
    };
    assert!(words.contains("not logged in"), "{words}");
    let init = r#"{"id":0,"error":{"code":-32600,"message":"Not initialized"}}"#;
    assert!(matches!(answer_to(INITIALIZE, init), Some(Err(w)) if w.contains("Not initialized")));
}

#[test]
fn an_answer_with_no_window_is_no_report() {
    let none = r#"{"id":1,"result":{"rateLimits":{"primary":null,"secondary":null}}}"#;
    assert!(matches!(read(none), Some(Err(w)) if w.contains("no usage window")));
}

#[test]
fn other_lines_answer_nothing() {
    for line in [
        INITIALIZED,
        r#"{"method":"account/rateLimits/updated","params":{}}"#,
        "not json",
        "",
    ] {
        assert_eq!(read(line), None, "{line}");
    }
    assert_eq!(answer_to(INITIALIZE, ANSWER), None, "the read's answer");
}

#[test]
fn a_stand_in_that_answers_gives_its_windows() {
    let got = stand_in(&answering(ANSWER), BOUND).expect("the stand-in answered");
    assert_eq!(Some(Ok(got)), read(ANSWER));
}

#[test]
fn a_stand_in_that_answers_with_an_error_gives_its_words() {
    let script = answering(r#"{"id":1,"error":{"message":"rate limits unavailable"}}"#);
    let words = stand_in(&script, BOUND).expect_err("an error is no report");
    assert!(words.contains("rate limits unavailable"), "{words}");
}

#[test]
fn an_error_to_initialize_ends_the_conversation_with_its_words() {
    let script =
        r#"read a; printf '%s\n' '{"id":0,"error":{"message":"bad client"}}'; cat > /dev/null"#;
    let words = stand_in(script, BOUND).expect_err("initialize was refused");
    assert!(words.contains("bad client"), "{words}");
}

#[test]
fn nothing_more_is_written_before_initialize_is_answered() {
    // The bound is what this test checks: the stand-in answers the read
    // only once it has two lines, and never answers initialize, so ris,
    // which writes the second line only after that answer, waits out the
    // bound; written all at once, the read would be answered.
    let script = format!("read a; read b; printf '%s\\n' '{ANSWER}'; cat > /dev/null");
    let words = stand_in(&script, Duration::from_secs(2)).expect_err("no answer to initialize");
    assert!(
        words.ends_with("gave no answer within 2 seconds"),
        "{words}"
    );
}

#[test]
fn a_stand_in_that_ends_without_answering_says_so() {
    let words = stand_in("read a", BOUND).expect_err("no answer");
    assert!(words.ends_with("ended without answering"), "{words}");
}

#[test]
fn a_stand_in_that_never_answers_is_given_up_at_the_bound() {
    // The bound is what this test checks: the stand-in reads for ever,
    // and the exchange ends it once the bound has passed.
    let words = stand_in("cat > /dev/null", Duration::from_secs(2)).expect_err("no answer");
    assert!(
        words.ends_with("gave no answer within 2 seconds"),
        "{words}"
    );
}

#[test]
fn a_program_that_cannot_be_started_says_so() {
    let root = crate::scratch::dir("app-server-missing");
    let missing = root.join("no-such-program");
    let words = ask(&missing.display().to_string(), BOUND).expect_err("nothing to ask");
    assert!(words.contains("could not be started"), "{words}");
}
