//! What a page may ask the window to do, as the process reads it; the
//! acting script, run in a JavaScript engine against a stand-in for the
//! web view, whose `fetch` notes what was asked and answers from a list
//! the test fills, so no test opens a window; and the pages' own
//! source, read for anything that would make code or markup of text.

use std::path::Path;

use ris_core::ids::DecisionId;
use serde_json::{Value, json};

use super::*;
use crate::page_stand_in::Page;

#[test]
fn a_decision_taken_by_an_option_is_an_act() {
    assert_eq!(
        asked(r#"{"act":"decide","decision":"D-4","option":2}"#),
        Ok(Asked::Decide {
            decision: DecisionId(4),
            option: 2,
            reason: String::new()
        })
    );
    assert_eq!(
        asked(r#"{"act":"decide","decision":"D-4","option":2,"reason":"it lasts"}"#),
        Ok(Asked::Decide {
            decision: DecisionId(4),
            option: 2,
            reason: "it lasts".to_owned()
        })
    );
}

#[test]
fn a_decision_taken_by_an_answer_of_the_person_s_own_is_an_act() {
    assert_eq!(
        asked(r#"{"act":"decide_other","decision":"D-4","other":"neither","reason":"both cost"}"#),
        Ok(Asked::DecideOther {
            decision: DecisionId(4),
            other: "neither".to_owned(),
            reason: "both cost".to_owned()
        })
    );
    assert_eq!(
        asked(r#"{"act":"decide_other","decision":"D-4","other":"neither"}"#),
        Ok(Asked::DecideOther {
            decision: DecisionId(4),
            other: "neither".to_owned(),
            reason: String::new()
        })
    );
}

/// Anything else is refused, with why: no act, an act the window does
/// not have, a key it does not know (who acts among them), a value of
/// another type, and text that is not JSON.
#[test]
fn what_is_not_one_of_the_acts_is_refused() {
    for text in [
        "",
        "decide D-4",
        "null",
        "{}",
        r#"{"decision":"D-4","option":0}"#,
        r#"{"act":"merge","item":"I-1"}"#,
        r#"{"act":"decide","decision":"D-4"}"#,
        r#"{"act":"decide","decision":"D-4","option":-1}"#,
        r#"{"act":"decide","decision":"D-4","option":"0"}"#,
        r#"{"act":"decide","decision":4,"option":0}"#,
        r#"{"act":"decide","decision":"M-4","option":0}"#,
        r#"{"act":"decide","decision":"D-4","option":0,"other":"mine"}"#,
        r#"{"act":"decide","decision":"D-4","option":0,"by":"person"}"#,
        r#"{"act":"decide","decision":"D-4","option":0,"reason":7}"#,
        r#"{"act":"decide_other","decision":"D-4"}"#,
        r#"{"act":"decide_other","decision":"D-4","other":2}"#,
        r#"{"act":"decide_other","decision":"D-4","other":"mine","option":0}"#,
        r#"{"act":"decide_other","decision":"D-4","other":"mine","by":"person"}"#,
    ] {
        let refused = asked(text).expect_err(text);
        assert!(
            refused.starts_with("refused: the window takes no such act from a page: "),
            "{text}: {refused}"
        );
    }
}

#[test]
fn an_answer_says_whether_it_was_done_and_what_the_command_said() {
    let read = |done| serde_json::from_str::<Value>(&answer(done)).unwrap();
    assert_eq!(
        read(Ok("D-4 taken: option 0".to_owned())),
        json!({"ok": true, "said": "D-4 taken: option 0"})
    );
    assert_eq!(
        read(Err("refused: D-4 is taken".to_owned())),
        json!({"ok": false, "said": "refused: D-4 is taken"})
    );
}

/// The web view's stand-in. An answer is the text the window sends, or
/// the string `"fail"` for a request that fails; with none left, a
/// request fails.
const STAND_IN: &str = r#"
var __asked = [], __answers = [], __done = [];
function fetch(url, options) {
  __asked.push({ url: url, method: options.method, cache: options.cache, headers: options.headers });
  var a = __answers.shift();
  if (a === undefined || a === "fail") return Promise.reject(new Error("no answer"));
  return Promise.resolve({ text: function () { return Promise.resolve(a.text); } });
}
function __state() { return JSON.stringify({ asked: __asked, done: __done }); }
"#;

/// The page after it has asked the window for `asked`, a JavaScript
/// value, with `answers` waiting for its requests.
fn having_asked(asked: &str, answers: &Value) -> Value {
    let page = Page::of(&[STAND_IN, SCRIPT]).expect("the stand-in and the script load");
    page.act(&format!("__answers = {answers};"));
    page.act(&format!(
        "act({asked}, function (answer) {{ __done.push(answer); }});"
    ));
    page.state()
}

/// The page asks at the acts' path, under its own address, by `POST`,
/// with what is asked as JSON in the header the window reads, and hands
/// on the window's answer. What it sends is an act the process takes.
#[test]
fn the_page_asks_by_post_with_what_is_asked_in_the_header() {
    let taken = json!({"ok": true, "said": "D-4 taken: option 1"});
    let s = having_asked(
        r#"{ act: "decide", decision: "D-4", option: 1 }"#,
        &json!([{ "text": taken.to_string() }]),
    );
    let sent = &s["asked"][0];
    assert_eq!(s["asked"].as_array().unwrap().len(), 1);
    assert_eq!(sent["url"], ASKS);
    assert_eq!(sent["method"], "POST");
    assert_eq!(sent["cache"], "no-store");
    let headers = sent["headers"].as_object().unwrap();
    assert_eq!(headers.keys().collect::<Vec<_>>(), [ASKED_IN]);
    assert_eq!(
        asked(headers[ASKED_IN].as_str().unwrap()),
        Ok(Asked::Decide {
            decision: DecisionId(4),
            option: 1,
            reason: String::new()
        })
    );
    assert_eq!(s["done"], json!([taken]));
}

/// What is asked goes in a header, which carries visible ASCII: any
/// other character is sent as its JSON escape and reads back as it was.
#[test]
fn what_is_asked_is_sent_as_visible_ascii_and_reads_back_the_same() {
    let text = "caf\u{e9} \u{2192} \u{1f980} \u{7f} \"quoted\" \\ \n";
    let s = having_asked(
        &json!({ "words": text }).to_string(),
        &json!([{ "text": "{\"ok\":true,\"said\":\"\"}" }]),
    );
    let sent = s["asked"][0]["headers"][ASKED_IN].as_str().unwrap();
    assert!(
        sent.bytes().all(|b| (0x20..0x7f).contains(&b)),
        "not visible ASCII: {sent}"
    );
    let read: Value = serde_json::from_str(sent).unwrap();
    assert_eq!(read, json!({ "words": text }));
}

/// A request that fails, and an answer that is not the window's, are
/// handed on as an answer that is not ok and says none came, once.
#[test]
fn a_request_with_no_answer_of_the_window_s_is_handed_on_as_not_ok() {
    for answers in [
        json!(["fail"]),
        json!([{ "text": "not found" }]),
        json!([{ "text": "<!doctype html>" }]),
        json!([{ "text": "{\"n\":1}" }]),
        json!([{ "text": "null" }]),
    ] {
        let s = having_asked("{ act: \"decide\" }", &answers);
        assert_eq!(
            s["done"],
            json!([{
                "ok": false,
                "said": "the window did not answer: what is shown here says whether it was done"
            }]),
            "{answers}"
        );
    }
}

/// The header the page's script sends in is the one the window reads.
#[cfg(feature = "window")]
#[test]
fn the_page_sends_in_the_header_the_window_reads() {
    assert_eq!(ASKED_IN, ris_window::ASKED);
}

/// What in a page's source would run text as code or read it as markup:
/// each is a name a script reaches it by. A page that can act puts
/// everything it shows in as text (`textContent`), so text from the log
/// is never run and never asks the window for anything.
const MAKES_CODE_OR_MARKUP: &[&str] = &[
    "innerHTML",
    "outerHTML",
    "insertAdjacentHTML",
    "createContextualFragment",
    "DOMParser",
    "document.write",
    "srcdoc",
    ".html(",
    "eval(",
    "Function(",
    "setTimeout(\"",
    "setTimeout('",
    "setInterval(\"",
    "setInterval('",
    "javascript:",
    "setAttribute(\"on",
    "setAttribute('on",
    ".attr(\"on",
    ".attr('on",
];

/// The pages' own source: every page and script kept beside them, by
/// its file's name. The library kept in a directory of its own is not a
/// page's source and is not read here.
fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    std::fs::read_dir(&dir)
        .expect("the pages' directory")
        .map(|entry| entry.expect("an entry of the pages' directory").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|kind| kind == "html" || kind == "js")
        })
        .map(|path| {
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&path).expect("a page's source"),
            )
        })
        .collect()
}

/// No page's source reaches anything that makes code or markup of text,
/// and every page is read: the six views', the shell's, the two scripts
/// that ask the window, the two the views share and the records' pane.
#[test]
fn no_page_makes_code_or_markup_of_text() {
    let sources = sources();
    let names: Vec<&str> =
        itertools::Itertools::sorted(sources.iter().map(|(n, _)| n.as_str())).collect();
    assert_eq!(
        names,
        [
            "act.js",
            "backlog.html",
            "code.js",
            "decisions.html",
            "follow.js",
            "leap.html",
            "map.html",
            "metrics.html",
            "progress.html",
            "records.js",
            "view.js",
            "work.html"
        ]
    );
    for (name, source) in &sources {
        for reached in MAKES_CODE_OR_MARKUP {
            assert!(
                !source.contains(reached),
                "{name} reaches `{reached}`: a page puts what it shows in as text"
            );
        }
    }
}

/// The check above finds each thing it looks for in a page that has it.
#[test]
fn a_page_that_builds_markup_from_a_document_is_found() {
    let found = |source: &str| MAKES_CODE_OR_MARKUP.iter().any(|r| source.contains(r));
    for source in [
        "row.innerHTML = d.question;",
        "box.insertAdjacentHTML('beforeend', doc.line);",
        "d3.select(box).html(item.goal);",
        "eval(doc.line);",
        "new Function(doc.line)();",
        "setTimeout(\"draw()\", 10);",
        "frame.srcdoc = doc.line;",
        "a.href = 'javascript:' + doc.line;",
        "el.setAttribute('onclick', doc.line);",
    ] {
        assert!(found(source), "{source}");
    }
    assert!(!found("row.textContent = d.question;"));
}
