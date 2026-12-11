//! The page's side of a window that shows a page that changes.
//!
//! A page shown by the window's `show_live` (`crates/ris-window`) is
//! served, beside itself, each of a set of documents as it is at each
//! request. A page that is to follow one carries [`SCRIPT`] and calls
//! its one function, `follow(asks, draw, every)`: the document is asked
//! for at `asks`, the path the window serves it at without its leading
//! slash; `draw` is given each document that differs from the last one
//! drawn; and the next request is made `every` milliseconds after each
//! answer. A page that follows more than one document calls it once for
//! each.
//!
//! The page stays self-contained: the script is written into it, as the
//! map page's library is, and asks for nothing but the documents, under
//! the page's own address. Opened anywhere but in the window, the
//! requests fail and the page stays as it was first drawn.

/// The script, defining `follow(asks, draw, every)`.
pub const SCRIPT: &str = include_str!("../assets/follow.js");

#[cfg(test)]
#[path = "tests/follow.rs"]
mod tests;
