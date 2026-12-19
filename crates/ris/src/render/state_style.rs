//! The colour of each state a row of the window is drawn in.
//!
//! The pages that draw a row with a state (the progress page and the
//! backlog page) mark the state's element with the classes `state` and
//! the state's own word, and state no colour for it. The colours are in
//! one style sheet, which each page built holds once: the progress page
//! on its own at its `/*STATES*/`, and the page of five views
//! (`super::work`) at its shell's `/*STATES_STYLE*/`.

/// The style sheet: one rule for each state, and the values it names
/// that the pages do not.
pub(super) const STATES: &str = include_str!("../../assets/states.css");

#[cfg(test)]
#[path = "tests/state_style.rs"]
mod tests;
