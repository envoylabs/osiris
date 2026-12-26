//! What the window serves, asked for as the web view asks, with no
//! window opened.

use std::path::{Path, PathBuf};

use super::*;

fn get(uri: &str) -> Request<Vec<u8>> {
    Request::builder().uri(uri).body(Vec::new()).unwrap()
}

#[test]
fn the_address_the_web_view_opens_is_served_the_page_whole() {
    let page = "<!doctype html><title>the map</title><p>caf\u{e9}</p>";
    let response = respond(page, &get(URL));
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "text/html; charset=utf-8",
        "the page is read as a page, in the encoding it is written in"
    );
    assert_eq!(response.body().as_ref(), page.as_bytes());
}

#[test]
fn the_address_is_under_the_scheme_the_window_registers() {
    // `show` registers SCHEME and opens URL: were they to part, the web
    // view would ask something else for the page.
    let uri: wry::http::Uri = URL.parse().unwrap();
    assert_eq!(uri.scheme_str(), Some(SCHEME));
    assert_eq!(uri.path(), "/");
}

/// An empty directory of the test's own, named in its canonical form.
/// `name` is the test's, and no other test's in this program.
fn dir(name: &str) -> PathBuf {
    scratch::dir(&format!("window-{name}"))
}

/// The directory of a test's own, from the file the tests of `ris` use,
/// so that it is stated once.
#[path = "../../../ris/src/tests/scratch.rs"]
mod scratch;

/// The times the document that notes them in the file `asked` was asked
/// for: a line for each, and none where the file is not there.
fn times(asked: &Path) -> usize {
    std::fs::read_to_string(asked).map_or(0, |noted| noted.lines().count())
}

/// A document at `path` that notes each time it is asked for as a line
/// of the file `asked`, and answers with `name` and the number of them.
/// The count is kept in a file, outside the program, so the function
/// holds nothing that changes.
fn counted(path: &str, name: &'static str, asked: &Path) -> Live {
    let asked = asked.to_owned();
    Live::new(path, move || {
        let noted = format!(
            "{}asked\n",
            std::fs::read_to_string(&asked).unwrap_or_default()
        );
        std::fs::write(&asked, &noted).unwrap();
        format!("{{\"{name}\":{}}}", times(&asked))
    })
}

/// The nonce of the tests' page.
const NONCE: &str = "0123456789abcdef";

/// A page that changes, `the page`, as it is served with `live` as its
/// documents and `acts` as its acts.
fn served(live: Vec<Live>, acts: Vec<Act>) -> Served {
    Served {
        page: "the page".to_owned(),
        nonce: NONCE.to_owned(),
        live,
        lookups: vec![],
        acts,
    }
}

/// Documents looked up by a key are answered, under their path, with
/// what the caller's function gives for the rest of the path, as a
/// document is answered; the path alone, a path beside it, and a
/// document's path are not looked up.
#[test]
fn a_document_looked_up_by_a_key_is_given_for_the_rest_of_the_path() {
    let live = Served {
        lookups: vec![Lookup::new("/record", |key| {
            format!("{{\"key\":\"{key}\"}}")
        })],
        ..served(
            vec![Live::new("/records", || "{\"all\":1}".to_owned())],
            vec![],
        )
    };
    let ask = |uri: &str| respond_live(&live, &get(uri));
    let one = ask("ris://localhost/record/E-1a2b3c4d");
    assert_eq!(one.status(), StatusCode::OK);
    assert_eq!(
        one.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(one.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(one.body().as_ref(), b"{\"key\":\"E-1a2b3c4d\"}");
    assert_eq!(
        ask("ris://localhost/record/").body().as_ref(),
        b"{\"key\":\"\"}"
    );
    assert_eq!(
        ask("ris://localhost/records").body().as_ref(),
        b"{\"all\":1}"
    );
    for beside in ["ris://localhost/record", "ris://localhost/recordI-7"] {
        assert_eq!(ask(beside).status(), StatusCode::NOT_FOUND, "{beside}");
    }
}

/// A page that changes is answered, at a document's path, with what the
/// caller's function gives at that moment: asked again, it is asked
/// again, and the web view is told not to keep the answer.
#[test]
fn a_page_that_changes_is_given_its_data_as_it_is_at_each_request() {
    let dir = dir("data-at-each-request");
    let asked = dir.join("asked");
    let live = served(vec![counted("/data", "n", &asked)], vec![]);
    let at = get("ris://localhost/data");
    let first = respond_live(&live, &at);
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(first.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(first.body().as_ref(), b"{\"n\":1}");
    let second = respond_live(&live, &at);
    assert_eq!(second.body().as_ref(), b"{\"n\":2}");
    assert_eq!(times(&asked), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A page may follow more than one document: each path of the set is
/// answered by its own function, called once for each request for that
/// path and for no other.
#[test]
fn each_path_is_answered_by_its_own_function_and_no_other() {
    let dir = dir("each-path-its-own");
    let (progress, map) = (dir.join("progress"), dir.join("map"));
    let live = served(
        vec![
            counted("/progress", "progress", &progress),
            counted("/map", "map", &map),
        ],
        vec![],
    );
    let ask = |uri: &str| respond_live(&live, &get(uri));

    let first = ask("ris://localhost/map");
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(first.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(first.body().as_ref(), b"{\"map\":1}");
    assert_eq!(times(&progress), 0, "only the map was asked");

    assert_eq!(
        ask("ris://localhost/progress").body().as_ref(),
        b"{\"progress\":1}"
    );
    assert_eq!(ask("ris://localhost/map").body().as_ref(), b"{\"map\":2}");
    assert_eq!(
        ask("ris://localhost/progress").body().as_ref(),
        b"{\"progress\":2}"
    );

    // The page and a path not in the set call neither.
    assert_eq!(ask(URL).body().as_ref(), b"the page");
    assert_eq!(
        ask("ris://localhost/data").status(),
        StatusCode::NOT_FOUND,
        "a path of another set is not in this one"
    );
    assert_eq!(times(&progress), 2);
    assert_eq!(times(&map), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Beside its data, a page that changes is served as a fixed page is:
/// the page at the root, nothing anywhere else, and no document's
/// function is called for either.
#[test]
fn a_page_that_changes_is_otherwise_served_as_a_fixed_page_is() {
    let never = |path: &str| {
        Live::new(path, || -> String {
            panic!("asked for the data by a request for something else")
        })
    };
    // A document cannot take the page's own path.
    let live = served(vec![never("/data"), never("/")], vec![]);
    let page = respond_live(&live, &get(URL));
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(page.body().as_ref(), b"the page");
    for uri in [
        "ris://localhost/data/more",
        "ris://localhost/dat",
        "ris://localhost/d3.js",
    ] {
        let response = respond_live(&live, &get(uri));
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
    // With no document at all, a page that changes is a fixed page.
    assert_eq!(
        respond_live(&served(vec![], vec![]), &get("ris://localhost/data")).status(),
        StatusCode::NOT_FOUND
    );
}

/// A page that changes is served with the policy of its nonce, which
/// has the web view run the script elements that carry the nonce and
/// nothing else: no source lets a script in by being written in the
/// page (`'unsafe-inline'`) or made from text (`'unsafe-eval'`). A
/// document and a refusal are not pages and carry none.
#[test]
fn a_page_that_changes_is_held_to_running_the_scripts_that_carry_its_nonce() {
    let live = served(vec![Live::new("/data", String::new)], vec![]);
    let page = respond_live(&live, &get(URL));
    let held = page.headers()[CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert_eq!(held, policy(NONCE));
    let directives: Vec<&str> = held.split("; ").collect();
    assert_eq!(
        directives,
        [
            "default-src 'none'",
            "script-src 'nonce-0123456789abcdef'",
            "style-src 'unsafe-inline'",
            "connect-src 'self' ris:",
            "base-uri 'none'",
            "form-action 'none'",
        ]
    );
    for uri in ["ris://localhost/data", "ris://localhost/nothing"] {
        let other = respond_live(&live, &get(uri));
        assert!(
            !other.headers().contains_key(CONTENT_SECURITY_POLICY),
            "{uri}"
        );
    }
}

/// A request by `method` for `uri`, carrying `asked` in the header an
/// act is asked in where there is one.
fn request(method: Method, uri: &str, asked: Option<&[u8]>) -> Request<Vec<u8>> {
    let builder = Request::builder().method(method).uri(uri);
    asked
        .iter()
        .fold(builder, |b, asked| b.header(ASKED, *asked))
        .body(Vec::new())
        .unwrap()
}

/// An act at `path` that notes what it was asked as a line of the file
/// `asked`, and answers with what it was asked, as a JSON string.
fn noted(path: &str, asked: &Path) -> Act {
    let file = asked.to_owned();
    Act::new(path, move |asked| {
        let noted = format!(
            "{}{asked}\n",
            std::fs::read_to_string(&file).unwrap_or_default()
        );
        std::fs::write(&file, noted).unwrap();
        format!("{asked:?}")
    })
}

/// An act is done for a `POST` at its path that says what is asked in
/// the header, with what is asked handed over as it was sent, and the
/// answer is JSON the web view does not keep.
#[test]
fn an_act_is_done_for_a_post_that_says_what_is_asked() {
    let dir = dir("act-done");
    let asked = dir.join("asked");
    let live = served(vec![], vec![noted("/act", &asked)]);
    let said = "{\"act\":\"decide\",\"decision\":\"D-4\",\"option\":0}";
    let done = respond_live(
        &live,
        &request(Method::POST, "ris://localhost/act", Some(said.as_bytes())),
    );
    assert_eq!(done.status(), StatusCode::OK);
    assert_eq!(
        done.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(done.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(done.body().as_ref(), format!("{said:?}").as_bytes());
    assert_eq!(
        std::fs::read_to_string(&asked).unwrap(),
        format!("{said}\n")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Nothing but such a request has an act done: not a request a page
/// makes by an address alone, which is a `GET`, whatever it carries;
/// not a `POST` that does not say what is asked, or says it in bytes
/// that are not text; and not a `POST` anywhere else, the page's own
/// path and a document's included. The act's path is never a
/// document's, though one is served at it.
#[test]
fn nothing_but_a_post_that_says_what_is_asked_has_an_act_done() {
    let never = Act::new("/act", |asked| -> String {
        panic!("the act was done for a request that does not ask for it: {asked}")
    });
    let live = served(
        vec![
            Live::new("/act", || "a document".to_owned()),
            Live::new("/data", || "{}".to_owned()),
        ],
        vec![never],
    );
    let said: &[u8] = b"{}";
    for (method, uri, asked, status) in [
        (
            Method::GET,
            "ris://localhost/act",
            None,
            StatusCode::METHOD_NOT_ALLOWED,
        ),
        (
            Method::GET,
            "ris://localhost/act",
            Some(said),
            StatusCode::METHOD_NOT_ALLOWED,
        ),
        (
            Method::PUT,
            "ris://localhost/act",
            Some(said),
            StatusCode::METHOD_NOT_ALLOWED,
        ),
        (
            Method::POST,
            "ris://localhost/act",
            None,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::POST,
            "ris://localhost/act",
            Some(&[0xff, 0xfe][..]),
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::POST,
            "ris://localhost/act/more",
            Some(said),
            StatusCode::NOT_FOUND,
        ),
        (Method::POST, URL, Some(said), StatusCode::OK),
        (
            Method::POST,
            "ris://localhost/data",
            Some(said),
            StatusCode::OK,
        ),
    ] {
        let response = respond_live(&live, &request(method.clone(), uri, asked));
        assert_eq!(response.status(), status, "{method} {uri} {asked:?}");
        assert_ne!(response.body().as_ref(), b"a document", "{method} {uri}");
    }
}

/// An act's path is beside the page's, under the scheme the window
/// registers, and a fixed page is not served it.
#[test]
fn an_act_is_beside_the_page_and_only_for_a_page_that_changes() {
    let act = Act::new("/act", str::to_owned);
    let uri = format!("{}{}", URL.trim_end_matches('/'), act.path());
    assert_eq!(
        respond(
            "the page",
            &request(Method::POST, &uri, Some(b"{}".as_slice()))
        )
        .status(),
        StatusCode::NOT_FOUND
    );
}

/// A document's path is beside the page's, under the scheme the window
/// registers, and a fixed page is not served it.
#[test]
fn the_data_is_beside_the_page_and_only_for_a_page_that_changes() {
    let live = Live::new("/data", String::new);
    let uri: wry::http::Uri = format!("{}{}", URL.trim_end_matches('/'), live.path())
        .parse()
        .unwrap();
    assert_eq!(uri.scheme_str(), Some(SCHEME));
    assert_eq!(uri.path(), live.path());
    assert_eq!(
        respond("the page", &get(&uri.to_string())).status(),
        StatusCode::NOT_FOUND
    );
}

#[test]
fn nothing_else_is_served() {
    for uri in ["ris://localhost/map.html", "ris://localhost/d3.js"] {
        let response = respond("the page", &get(uri));
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        assert_ne!(response.body().as_ref(), b"the page", "{uri}");
    }
}
