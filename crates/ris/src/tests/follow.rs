//! The following script, run in a JavaScript engine against a stand-in
//! for the web view: `fetch` answers from a list the test fills and
//! notes what was asked, and `setTimeout` keeps what it is given for
//! the test to run, so no test waits and none opens a window.

use super::*;
use crate::page_stand_in::Page;

/// The web view's stand-in. An answer is `{ok, text}`, or the string
/// `"fail"` for a request that fails; with none left, a request fails.
const STAND_IN: &str = r#"
var __asked = [], __answers = [], __timers = [], __drawn = [];
function fetch(url, options) {
  __asked.push({ url: url, cache: options && options.cache });
  var a = __answers.shift();
  if (a === undefined || a === "fail") return Promise.reject(new Error("no answer"));
  return Promise.resolve({ ok: a.ok, text: function () { return Promise.resolve(a.text); } });
}
function setTimeout(f, ms) { __timers.push({ f: f, ms: ms }); }
function __state() {
  return JSON.stringify({
    asked: __asked,
    drawn: __drawn,
    waits: __timers.map(function (t) { return t.ms; }),
  });
}
"#;

/// What the page of these tests asks for.
const ASKS: &str = "data";

/// The page with the stand-in and the following script loaded, and
/// nothing asked for yet.
fn loaded() -> Page {
    Page::of(&[STAND_IN, SCRIPT]).expect("the stand-in and the script load")
}

/// The page following its data, every two seconds, noting the `n` of
/// each document it is given to draw, with `answers` waiting for its
/// requests, after its first request has been answered.
fn following(answers: &str) -> Page {
    let page = loaded();
    page.act(&format!("__answers = {answers};"));
    page.act(&format!(
        "follow(\"{ASKS}\", function (d) {{ __drawn.push(d.n); }}, 2000);"
    ));
    page
}

/// Let the wait the script asked for pass: there is exactly one.
fn wait_passes(page: &Page) {
    assert_eq!(page.state()["waits"].as_array().unwrap().len(), 1);
    page.act("__timers.shift().f();");
}

fn answers(texts: &[&str]) -> String {
    let list: Vec<serde_json::Value> = texts
        .iter()
        .map(|t| serde_json::json!({ "ok": true, "text": t }))
        .collect();
    serde_json::Value::Array(list).to_string()
}

/// The first answer is drawn at once; the next request waits for the
/// time the page gave, counted from the answer; and it asks for the
/// data under its own address, not to be kept, and for nothing else.
#[test]
fn the_page_asks_for_its_data_draws_it_and_asks_again_after_the_wait() {
    let page = following(&answers(&[r#"{"n":1}"#, r#"{"n":2}"#]));
    let s = page.state();
    assert_eq!(s["drawn"], serde_json::json!([1]));
    assert_eq!(s["waits"], serde_json::json!([2000]), "one wait, as given");
    assert_eq!(
        s["asked"].as_array().unwrap().len(),
        1,
        "no request before it"
    );
    wait_passes(&page);
    let s = page.state();
    assert_eq!(s["drawn"], serde_json::json!([1, 2]));
    for asked in s["asked"].as_array().unwrap() {
        assert_eq!(asked["url"], ASKS);
        assert_eq!(asked["cache"], "no-store");
    }
    assert_eq!(s["asked"].as_array().unwrap().len(), 2);
}

/// Data that has not changed is not drawn again, and data that has is.
#[test]
fn unchanged_data_is_not_drawn_again() {
    let same = r#"{"n":1}"#;
    let page = following(&answers(&[same, same, r#"{"n":3}"#, same]));
    for _ in 0..3 {
        wait_passes(&page);
    }
    // The first document returning after another is a change.
    assert_eq!(page.state()["drawn"], serde_json::json!([1, 3, 1]));
}

/// A request that fails, an answer that is refused and one that is not
/// the data draw nothing, and the page goes on asking: the data that
/// follows is drawn.
#[test]
fn a_failed_request_or_an_answer_that_is_not_the_data_is_passed_over() {
    let list = serde_json::json!([
        "fail",
        { "ok": false, "text": "not found" },
        { "ok": true, "text": "<!doctype html>" },
        { "ok": true, "text": "{\"n\":4}" },
    ])
    .to_string();
    let page = following(&list);
    for drawn_so_far in 0..3 {
        assert_eq!(
            page.state()["drawn"],
            serde_json::json!([]),
            "{drawn_so_far}"
        );
        wait_passes(&page);
    }
    assert_eq!(page.state()["drawn"], serde_json::json!([4]));
    // With nothing left to answer, it still asks.
    wait_passes(&page);
    assert_eq!(page.state()["waits"], serde_json::json!([2000]));
}

/// A page whose drawing throws is still asked for the next data: one
/// bad document does not stop it following.
#[test]
fn a_draw_that_throws_does_not_stop_the_page_following() {
    let page = loaded();
    page.act(&format!(
        "__answers = {};",
        answers(&[r#"{"n":1}"#, r#"{"n":2}"#])
    ));
    page.act(
        "follow('data', function (d) { if (d.n === 1) throw new Error('drawing'); __drawn.push(d.n); }, 50);",
    );
    wait_passes(&page);
    assert_eq!(page.state()["drawn"], serde_json::json!([2]));
}

/// A page following two documents asks for each at its own address and
/// draws each with its own function: the same text arriving as both is
/// drawn by both, and a change in one is drawn by that one alone.
#[test]
fn a_page_follows_two_documents_each_at_its_own_address() {
    let page = loaded();
    page.act("var __maps = [];");
    // Answers are taken in the order the requests are made: the
    // progress first, then the map, at each round.
    page.act(&format!(
        "__answers = {};",
        answers(&[r#"{"n":1}"#, r#"{"n":1}"#, r#"{"n":1}"#, r#"{"n":2}"#])
    ));
    page.act("follow('progress', function (d) { __drawn.push(d.n); }, 1000);");
    page.act("follow('map', function (d) { __maps.push(d.n); }, 1000);");
    page.act("__timers.splice(0).forEach(function (t) { t.f(); });");
    let s = page.state();
    let asked: Vec<&str> = s["asked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["url"].as_str().unwrap())
        .collect();
    assert_eq!(asked, ["progress", "map", "progress", "map"]);
    assert_eq!(
        s["drawn"],
        serde_json::json!([1]),
        "the progress did not change"
    );
    let maps = page
        .eval("JSON.stringify(__maps)")
        .expect("the stand-in reads back");
    assert_eq!(maps, "[1,2]");
}
