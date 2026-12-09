//! The page's side of a window that shows a page that changes.
//!
//! A page shown by the window's `show_live` (`crates/ris-window`) is
//! served, beside itself, its data as it is at each request. A page
//! that is to follow it carries [`SCRIPT`] and calls its one function,
//! `follow(draw, every)`: the data is asked for at [`ASKS`], `draw` is
//! given each document that differs from the last one drawn, and the
//! next request is made `every` milliseconds after each answer.
//!
//! The page stays self-contained: the script is written into it, as the
//! map page's library is, and asks for nothing but the data, under the
//! page's own address. Opened anywhere but in the window, the requests
//! fail and the page stays as it was first drawn.

/// The script, defining `follow(draw, every)`.
pub const SCRIPT: &str = include_str!("../assets/follow.js");

/// What the script asks for, relative to the page's address: the
/// window's data path without its leading slash.
pub const ASKS: &str = "data";

#[cfg(test)]
#[path = "tests/follow.rs"]
mod tests;
