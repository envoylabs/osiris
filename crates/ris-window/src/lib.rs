//! A native window holding the system's web view, showing one page that
//! the program serves itself (D-138).
//!
//! The page reaches the web view through a scheme of the program's own:
//! the web view asks for [`URL`] and [`respond`] answers with the page,
//! so nothing listens on a port and nothing leaves the machine. Only
//! [`show`] opens a window; [`respond`] is the whole of what is served
//! and opens nothing, so a test can ask it for the page.
//!
//! A page that changes while it is open asks for what is new: beside
//! the page, [`show_live`] serves a set of paths under the same scheme,
//! each a [`Live`] document answered each time by a function the caller
//! gives, and the page fetches each on a timer ([`respond_live`] is the
//! whole of that, as [`respond`] is for a fixed page). A page may
//! follow more than one document, each at its own path. The web view
//! library documents
//! requests by `fetch` to a scheme registered this way, from a page
//! served under it. The other way, the program handing the page new
//! data through the web view, was not taken: what sends is the web view
//! itself, which no test can hold without a window.
//!
//! A page that changes may also ask the program to do something: beside
//! its documents, [`show_live`] serves a set of paths, each an [`Act`],
//! and a request by `POST` for one, carrying what is asked in the header
//! [`ASKED`], is answered with what the caller's function gives for it.
//! Nothing else a page sends reaches the program. What is asked is in a
//! header and not in the request's body because the library hands a
//! body over on macOS and, as this crate builds it, not on Linux: wry
//! 0.57.3, `src/webkitgtk/web_context.rs`, sets `body = Vec::new();`
//! under `#[cfg(not(feature = "linux-body"))]`, and its `README.md`
//! says of that feature "Enables body support of custom protocol
//! request on Linux. Requires WebKit2GTK v2.40 or above." The method and
//! the headers reach the handler on both: the same file copies
//! `request.http_headers()` and `request.http_method()` into the
//! request, and `src/wkwebview/class/url_scheme_handler.rs` does the
//! same from `HTTPMethod` and `allHTTPHeaderFields` (all read
//! 2026-12-26, in the library's source).
//!
//! Such a page is served with a content security policy ([`policy`]):
//! the web view runs only the script elements that carry the nonce the
//! caller made for this one showing of the page, so text a page puts
//! into its markup is never run as code, and with it never asks for an
//! act. No test opens a window, so what is tested is that the policy is
//! sent and what it says; that the web view keeps to it is the web
//! view's.
//!
//! The web view is the system's: WebKit on macOS, which is part of the
//! system, and WebKitGTK on Linux, where building this crate needs the
//! package `libwebkit2gtk-4.1-dev`.

use std::borrow::Cow;
use std::convert::Infallible;
use std::sync::Arc;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;
use wry::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderName};
use wry::http::{Method, Request, Response, StatusCode};

/// The scheme the page is served under.
pub const SCHEME: &str = "ris";

/// Where the web view finds the page.
pub const URL: &str = "ris://localhost/";

/// The header in which a request for an [`Act`] carries what is asked.
pub const ASKED: &str = "ris-asked";

/// What the web view is answered with.
type Answer = Response<Cow<'static, [u8]>>;

/// An answer with `status`, each of `headers` and `body`.
fn answer(status: StatusCode, headers: &[(HeaderName, &str)], body: Vec<u8>) -> Answer {
    headers
        .iter()
        .fold(
            Response::builder().status(status),
            |builder, (name, value)| builder.header(name, *value),
        )
        .body(Cow::Owned(body))
        .expect("a status and headers of visible text make a response")
}

/// An answer in words, for a request that is given nothing else.
fn refusal(status: StatusCode, why: &str) -> Answer {
    answer(
        status,
        &[(CONTENT_TYPE, "text/plain; charset=utf-8")],
        why.as_bytes().to_vec(),
    )
}

/// An answer that is JSON, never to be kept by the web view.
fn json(text: String) -> Answer {
    answer(
        StatusCode::OK,
        &[
            (CONTENT_TYPE, "application/json; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        text.into_bytes(),
    )
}

/// One document a page shown by [`show_live`] finds beside itself, as
/// it is at each request: the path it is served at, and the function
/// that gives it.
pub struct Live {
    path: String,
    data: Box<dyn Fn() -> String + Send + Sync>,
}

impl Live {
    /// A document served at `path`, which begins with `/` as a request's
    /// path does (`/data` for a page that fetches `data`), answered with
    /// what `data` gives at that moment.
    ///
    /// `data` is called while the window answers the web view, so it
    /// gives what the program already holds (a document another thread
    /// keeps current, say) and does not work it out there.
    pub fn new(path: &str, data: impl Fn() -> String + Send + Sync + 'static) -> Self {
        Self {
            path: path.to_owned(),
            data: Box::new(data),
        }
    }

    /// The path the document is served at.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Documents a page shown by [`show_live`] finds beside itself, one for
/// each key, as each is at each request: the path they are served
/// under, and the function that gives the one for a key.
pub struct Lookup {
    under: String,
    data: Box<dyn Fn(&str) -> String + Send + Sync>,
}

impl Lookup {
    /// Documents served at `under`, a slash and a key (`/record/I-7`
    /// for `/record`), each answered with what `data` gives for the key
    /// at that moment: the rest of the request's path after that slash,
    /// as the request has it.
    ///
    /// `data` is called while the window answers the web view, so it
    /// looks up what the program already holds, as a [`Live`] document's
    /// function does.
    pub fn new(under: &str, data: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        Self {
            under: format!("{under}/"),
            data: Box::new(data),
        }
    }

    /// The key a request's `path` asks for under this, if it is one.
    fn key<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(self.under.as_str())
    }
}

/// One thing a page shown by [`show_live`] may ask the program to do:
/// the path it is asked for at, and the function that does it.
pub struct Act {
    path: String,
    act: Box<dyn Fn(&str) -> String + Send + Sync>,
}

impl Act {
    /// An act asked for at `path`, which begins with `/` as a request's
    /// path does. `act` is given what the request asks, the text of its
    /// header [`ASKED`], and gives the answer, which is sent as JSON.
    ///
    /// The function is the whole of what a page can have done: it reads
    /// what is asked as the caller's own fixed set of acts and refuses
    /// anything else in its answer.
    pub fn new(path: &str, act: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        Self {
            path: path.to_owned(),
            act: Box::new(act),
        }
    }

    /// The path the act is asked for at.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// What [`show_live`] serves: the page, the nonce its script elements
/// carry, the documents it follows, those it looks up by a key and the
/// acts it may ask for.
pub struct Served {
    /// The page, self-contained.
    pub page: String,
    /// The nonce of this showing of the page, letters and digits that
    /// nothing but the page's own script elements carries: made new for
    /// each showing, from a source nothing that writes the page's text
    /// can know.
    pub nonce: String,
    pub live: Vec<Live>,
    pub lookups: Vec<Lookup>,
    pub acts: Vec<Act>,
}

/// The content security policy a page served with `nonce` is held by.
/// Only a script element that carries the nonce is run: not one put
/// into the page's markup later, not a handler written as an attribute,
/// and no text made into code (`eval`), since nothing allows them. The
/// page asks for nothing but what is served under its own scheme, loads
/// nothing from anywhere, and sends no form. Its styles are its own,
/// written in the page and set by its scripts.
pub fn policy(nonce: &str) -> String {
    format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; \
         connect-src 'self' {SCHEME}:; base-uri 'none'; form-action 'none'"
    )
}

/// The answer to one request from the web view: the page for the root
/// path, and nothing for any other, since the page is self-contained.
pub fn respond<T>(page: &str, request: &Request<T>) -> Answer {
    if request.uri().path() == "/" {
        answer(
            StatusCode::OK,
            &[(CONTENT_TYPE, "text/html; charset=utf-8")],
            page.as_bytes().to_vec(),
        )
    } else {
        refusal(StatusCode::NOT_FOUND, "not found")
    }
}

/// The answer to a request at the path of `act`: what its function
/// gives for what the request asks, where the request is a `POST` that
/// carries it in the header [`ASKED`]; and a refusal for any other, for
/// which the function is not called. A request a page makes by naming
/// an address alone (a link, an image, a document it follows) is a
/// `GET` with no such header, so none of those is an act.
fn acted<T>(act: &Act, request: &Request<T>) -> Answer {
    if request.method() != Method::POST {
        return refusal(
            StatusCode::METHOD_NOT_ALLOWED,
            "an act is asked for by POST",
        );
    }
    match request.headers().get(ASKED).map(|asked| asked.to_str()) {
        Some(Ok(asked)) => json((act.act)(asked)),
        _ => refusal(
            StatusCode::BAD_REQUEST,
            &format!("an act is asked for in the request's {ASKED} header, as visible text"),
        ),
    }
}

/// The answer to one request from the web view of a page that changes:
/// for the page's own path, the page, held by the [`policy`] of its
/// nonce; for the path of one of `served.acts`, what that act answers
/// (a `POST` that says what is asked; anything else is refused); for
/// the path of one of `served.live`, what that document's function
/// gives at that moment, as JSON and never to be kept by the web view;
/// for a path under one of `served.lookups`, what its function gives
/// for the key the path asks for, as a document is answered; for
/// anything else, what [`respond`] answers. A function is called once
/// for each request for its path and for no other. The page's own path
/// is always the page's, a path that is an act's is never a document's,
/// a path that is a document's is never looked up, and of two at one
/// path the first answers.
pub fn respond_live<T>(served: &Served, request: &Request<T>) -> Answer {
    let path = request.uri().path();
    if path == "/" {
        return answer(
            StatusCode::OK,
            &[
                (CONTENT_TYPE, "text/html; charset=utf-8"),
                (CONTENT_SECURITY_POLICY, &policy(&served.nonce)),
            ],
            served.page.as_bytes().to_vec(),
        );
    }
    if let Some(act) = served.acts.iter().find(|a| a.path == path) {
        return acted(act, request);
    }
    if let Some(asked) = served.live.iter().find(|l| l.path == path) {
        return json((asked.data)());
    }
    match served
        .lookups
        .iter()
        .find_map(|l| l.key(path).map(|key| (l, key)))
    {
        Some((lookup, key)) => json((lookup.data)(key)),
        None => respond(&served.page, request),
    }
}

/// Open a window titled `title` showing `page`, and stay until it is
/// closed, which ends the process: this returns only when the window or
/// its web view could not be made, with the reason. `shown` is called
/// once both exist, before the first event is handled.
///
/// Call it on the main thread, which is where macOS takes its events.
pub fn show(title: &str, page: String, shown: impl FnOnce()) -> Result<Infallible, String> {
    let page: Arc<str> = page.into();
    open(title, move |request| respond(&page, request), shown)
}

/// As [`show`], for a page that changes while it is open: the page is
/// held by the policy of its nonce, is also answered at the path of
/// each of its documents with what that document is at that moment,
/// each time it asks, and has each of its acts done when it asks for it
/// ([`respond_live`]).
pub fn show_live(title: &str, served: Served, shown: impl FnOnce()) -> Result<Infallible, String> {
    open(title, move |request| respond_live(&served, request), shown)
}

/// Open the window and its web view, with `answer` answering every
/// request the web view makes under [`SCHEME`], and run until the
/// window is closed.
fn open(
    title: &str,
    answer: impl Fn(&Request<Vec<u8>>) -> Answer + Send + Sync + 'static,
    shown: impl FnOnce(),
) -> Result<Infallible, String> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(LogicalSize::new(1400.0, 900.0))
        .build(&event_loop)
        .map_err(|e| format!("the window could not be made: {e}"))?;
    let builder = WebViewBuilder::new()
        .with_custom_protocol(SCHEME.to_owned(), move |_id, request| answer(&request))
        .with_url(URL);
    #[cfg(any(target_os = "macos", windows))]
    let webview = builder.build(&window);
    // Elsewhere (Linux) the web view is a GTK widget, placed in the
    // window's box.
    #[cfg(not(any(target_os = "macos", windows)))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => builder.build_gtk(vbox),
            None => return Err("the window has no box to hold the web view".to_owned()),
        }
    };
    let webview = webview.map_err(|e| format!("the web view could not be made: {e}"))?;
    shown();
    event_loop.run(move |event, _, control_flow| {
        // Both live as long as the loop, which owns them from here.
        let _ = (&window, &webview);
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    })
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;
