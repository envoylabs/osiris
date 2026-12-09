//! What the window serves, asked for as the web view asks, with no
//! window opened.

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

/// A page that changes is answered, at the data's path, with what the
/// caller's function gives at that moment: asked again, it is asked
/// again, and the web view is told not to keep the answer.
#[test]
fn a_page_that_changes_is_given_its_data_as_it_is_at_each_request() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asked = AtomicUsize::new(0);
    let data = || format!("{{\"n\":{}}}", asked.fetch_add(1, Ordering::SeqCst) + 1);
    let at = get("ris://localhost/data");
    let first = respond_live("the page", &data, &at);
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(first.headers()[CACHE_CONTROL], "no-store");
    assert_eq!(first.body().as_ref(), b"{\"n\":1}");
    let second = respond_live("the page", &data, &at);
    assert_eq!(second.body().as_ref(), b"{\"n\":2}");
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

/// Beside its data, a page that changes is served as a fixed page is:
/// the page at the root, nothing anywhere else, and the caller's
/// function is not called for either.
#[test]
fn a_page_that_changes_is_otherwise_served_as_a_fixed_page_is() {
    let data = || -> String { panic!("asked for the data by a request for something else") };
    let page = respond_live("the page", &data, &get(URL));
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(page.body().as_ref(), b"the page");
    for uri in ["ris://localhost/data/more", "ris://localhost/d3.js"] {
        let response = respond_live("the page", &data, &get(uri));
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

/// The data's path is beside the page's, under the scheme the window
/// registers, and a fixed page is not served it.
#[test]
fn the_data_is_beside_the_page_and_only_for_a_page_that_changes() {
    let uri: wry::http::Uri = format!("{}{}", URL.trim_end_matches('/'), DATA_PATH)
        .parse()
        .unwrap();
    assert_eq!(uri.scheme_str(), Some(SCHEME));
    assert_eq!(uri.path(), DATA_PATH);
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
