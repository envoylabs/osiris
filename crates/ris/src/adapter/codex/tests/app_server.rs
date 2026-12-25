use super::*;

/// The answer to the request for the rate limits, in the shape of the
/// page's example: both windows, the second with no length given.
const ANSWER: &str = r#"{"id":1,"result":{"rateLimits":{"primary":{"usedPercent":42,"windowDurationMins":300,"resetsAt":1798143000},"secondary":{"usedPercent":7.5,"windowDurationMins":null,"resetsAt":1798700000}}}}"#;

/// What the shell's stand-in for the app server is given to run: read
/// the three lines ris writes, then print `answer` (a constant, quoted
/// for the shell by the caller).
fn answering(answer: &str) -> String {
    format!("read a; read b; read c; printf '%s\\n' '{answer}'")
}

/// The stand-in for the tool's app server: `/bin/sh` running `script`.
fn stand_in(script: &str, bound: Duration) -> Result<Vec<Window>, String> {
    exchange("/bin/sh", &["-c", script], &requests(), bound, answer)
}

/// The bound of an exchange with a stand-in that answers or ends: the
/// tests' one deadline, which bounds a hang.
use crate::until::DEADLINE as BOUND;

#[test]
fn the_lines_written_are_initialize_initialized_and_the_read_with_no_jsonrpc_member() {
    let lines: Vec<Value> = requests()
        .iter()
        .map(|l| serde_json::from_str(l).expect("each line is JSON"))
        .collect();
    assert_eq!(lines[0]["method"], "initialize");
    assert_eq!(lines[0]["id"], 0);
    assert_eq!(lines[0]["params"]["clientInfo"]["name"], "ris");
    assert!(lines[0]["params"]["clientInfo"]["version"].is_string());
    assert_eq!(lines[1], json!({ "method": "initialized" }));
    assert_eq!(
        lines[2],
        json!({ "method": "account/rateLimits/read", "id": 1 })
    );
    assert!(
        requests().iter().all(|l| !l.contains("jsonrpc")),
        "{:?}",
        requests()
    );
}

#[test]
fn the_answer_gives_both_windows_by_the_tools_names_with_their_lengths() {
    assert_eq!(
        answer(ANSWER),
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
    let read = r#"{"id":1,"error":{"code":-32600,"message":"not logged in"}}"#;
    let Some(Err(words)) = answer(read) else {
        panic!("an error is no report: {:?}", answer(read));
    };
    assert!(words.contains("not logged in"), "{words}");
    let init = r#"{"id":0,"error":{"code":-32600,"message":"Not initialized"}}"#;
    assert!(matches!(answer(init), Some(Err(w)) if w.contains("Not initialized")));
}

#[test]
fn an_answer_with_no_window_is_no_report() {
    let none = r#"{"id":1,"result":{"rateLimits":{"primary":null,"secondary":null}}}"#;
    assert!(matches!(answer(none), Some(Err(w)) if w.contains("no usage window")));
}

#[test]
fn other_lines_answer_nothing() {
    for line in [
        r#"{"id":0,"result":{"userAgent":"codex"}}"#,
        r#"{"method":"account/rateLimits/updated","params":{}}"#,
        "not json",
        "",
    ] {
        assert_eq!(answer(line), None, "{line}");
    }
}

#[test]
fn a_stand_in_that_answers_gives_its_windows() {
    let got = stand_in(&answering(ANSWER), BOUND).expect("the stand-in answered");
    assert_eq!(Some(Ok(got)), answer(ANSWER));
}

#[test]
fn a_stand_in_that_answers_with_an_error_gives_its_words() {
    let script = answering(r#"{"id":1,"error":{"message":"rate limits unavailable"}}"#);
    let words = stand_in(&script, BOUND).expect_err("an error is no report");
    assert!(words.contains("rate limits unavailable"), "{words}");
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
