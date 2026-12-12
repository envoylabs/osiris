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
use wry::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use wry::http::{Request, Response, StatusCode};

/// The scheme the page is served under.
pub const SCHEME: &str = "ris";

/// Where the web view finds the page.
pub const URL: &str = "ris://localhost/";

/// What the web view is answered with.
type Answer = Response<Cow<'static, [u8]>>;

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

/// The answer to one request from the web view: the page for the root
/// path, and nothing for any other, since the page is self-contained.
pub fn respond<T>(page: &str, request: &Request<T>) -> Answer {
    let (status, kind, body) = if request.uri().path() == "/" {
        (
            StatusCode::OK,
            "text/html; charset=utf-8",
            page.as_bytes().to_vec(),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            b"not found".to_vec(),
        )
    };
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, kind)
        .body(Cow::Owned(body))
        .expect("a status and one fixed header make a response")
}

/// The answer to one request from the web view of a page that changes:
/// for the path of one of `live`, what that document's function gives
/// at that moment, as JSON and never to be kept by the web view; for
/// anything else, what [`respond`] answers. A document's function is
/// called once for each request for its path and for no other. The
/// page's own path is always the page's, and of two documents at one
/// path the first answers.
pub fn respond_live<T>(page: &str, live: &[Live], request: &Request<T>) -> Answer {
    let path = request.uri().path();
    let Some(asked) = live.iter().find(|l| path != "/" && l.path == path) else {
        return respond(page, request);
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Cow::Owned((asked.data)().into_bytes()))
        .expect("a status and two fixed headers make a response")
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
/// also answered at the path of each of `live` with what that document
/// is at that moment, each time it asks.
pub fn show_live(
    title: &str,
    page: String,
    live: Vec<Live>,
    shown: impl FnOnce(),
) -> Result<Infallible, String> {
    let page: Arc<str> = page.into();
    open(
        title,
        move |request| respond_live(&page, &live, request),
        shown,
    )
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
