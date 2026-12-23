//! The following script, run in a JavaScript engine against a stand-in
//! for the web view: `fetch` answers from a list the test fills and
//! notes what was asked, and `setTimeout` keeps what it is given for
//! the test to run, so no test waits and none opens a window.

use std::cell::RefCell;

use super::*;
use boa_engine::{Context, JsValue, Source};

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

/// A page following its data, every two seconds, noting the `n` of each
/// document it is given to draw. A test holds the page as a value and
/// asks it through a shared reference: the engine, which changes as a
/// script runs, is borrowed mutably in `eval` and nowhere else.
// Mutable by interface: `boa_engine::Context::eval` and
// `boa_engine::Context::run_jobs` take the engine through `&mut self`,
// so the page keeps it in a cell.
struct Page(RefCell<Context>);

impl Page {
    /// The page with the stand-in and the following script loaded, and
    /// nothing asked for yet.
    fn loaded() -> Page {
        // Mutable by interface: `boa_engine::Context::eval` and
        // `boa_engine::Context::run_jobs` take the engine through
        // `&mut self`, so the page keeps it in a cell.
        let page = Page(RefCell::new(Context::default()));
        page.run(STAND_IN);
        page.run(SCRIPT);
        page
    }

    /// The page, with `answers` waiting for its requests, after its
    /// first request has been answered.
    fn following(answers: &str) -> Page {
        let page = Page::loaded();
        page.run(&format!("__answers = {answers};"));
        page.run(&format!(
            "follow(\"{ASKS}\", function (d) {{ __drawn.push(d.n); }}, 2000);"
        ));
        page
    }

    /// What `code` gives, or the error it threw, once everything it
    /// left waiting on a promise has run.
    fn eval(&self, code: &str) -> Result<JsValue, String> {
        // Mutable by interface: `boa_engine::Context::eval` and
        // `boa_engine::Context::run_jobs` take the engine through
        // `&mut self`.
        let mut engine = self.0.borrow_mut();
        let value = engine
            .eval(Source::from_bytes(code))
            .map_err(|e| e.to_string())?;
        engine.run_jobs().expect("the waiting work runs");
        Ok(value)
    }

    /// Run `code`, then everything it left waiting on a promise.
    fn run(&self, code: &str) {
        if let Err(e) = self.eval(code) {
            panic!("the script threw on `{code}`: {e}");
        }
    }

    /// The text `code` gives.
    fn text(&self, code: &str) -> String {
        self.eval(code)
            .expect("the stand-in reads back")
            .as_string()
            .expect("a text")
            .to_std_string_escaped()
    }

    /// Let the wait the script asked for pass: there is exactly one.
    fn wait_passes(&self) {
        assert_eq!(self.state()["waits"].as_array().unwrap().len(), 1);
        self.run("__timers.shift().f();");
    }

    fn state(&self) -> serde_json::Value {
        serde_json::from_str(&self.text("__state()")).unwrap()
    }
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
    let page = Page::following(&answers(&[r#"{"n":1}"#, r#"{"n":2}"#]));
    let s = page.state();
    assert_eq!(s["drawn"], serde_json::json!([1]));
    assert_eq!(s["waits"], serde_json::json!([2000]), "one wait, as given");
    assert_eq!(
        s["asked"].as_array().unwrap().len(),
        1,
        "no request before it"
    );
    page.wait_passes();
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
    let page = Page::following(&answers(&[same, same, r#"{"n":3}"#, same]));
    for _ in 0..3 {
        page.wait_passes();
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
    let page = Page::following(&list);
    for drawn_so_far in 0..3 {
        assert_eq!(
            page.state()["drawn"],
            serde_json::json!([]),
            "{drawn_so_far}"
        );
        page.wait_passes();
    }
    assert_eq!(page.state()["drawn"], serde_json::json!([4]));
    // With nothing left to answer, it still asks.
    page.wait_passes();
    assert_eq!(page.state()["waits"], serde_json::json!([2000]));
}

/// A page whose drawing throws is still asked for the next data: one
/// bad document does not stop it following.
#[test]
fn a_draw_that_throws_does_not_stop_the_page_following() {
    let page = Page::loaded();
    page.run(&format!(
        "__answers = {};",
        answers(&[r#"{"n":1}"#, r#"{"n":2}"#])
    ));
    page.run(
        "follow('data', function (d) { if (d.n === 1) throw new Error('drawing'); __drawn.push(d.n); }, 50);",
    );
    page.wait_passes();
    assert_eq!(page.state()["drawn"], serde_json::json!([2]));
}

/// A page following two documents asks for each at its own address and
/// draws each with its own function: the same text arriving as both is
/// drawn by both, and a change in one is drawn by that one alone.
#[test]
fn a_page_follows_two_documents_each_at_its_own_address() {
    let page = Page::loaded();
    page.run("var __maps = [];");
    // Answers are taken in the order the requests are made: the
    // progress first, then the map, at each round.
    page.run(&format!(
        "__answers = {};",
        answers(&[r#"{"n":1}"#, r#"{"n":1}"#, r#"{"n":1}"#, r#"{"n":2}"#])
    ));
    page.run("follow('progress', function (d) { __drawn.push(d.n); }, 1000);");
    page.run("follow('map', function (d) { __maps.push(d.n); }, 1000);");
    page.run("__timers.splice(0).forEach(function (t) { t.f(); });");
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
    let maps = page.text("JSON.stringify(__maps)");
    assert_eq!(maps, "[1,2]");
}
