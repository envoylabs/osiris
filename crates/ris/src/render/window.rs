//! What a command says when it shows its result on a view of the window
//! on the work (`ris ui`): that the window was open already, that it was
//! opened, or why it did not open. `ris map` and `ris leap` say it, each
//! in the words of its own view.

use crate::ui::View;

/// How showing a command's result on a view of the window went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A window was open already; its view takes the result in as it
    /// follows the log.
    AlreadyOpen,
    /// The window was opened on the view.
    Opened,
    /// No window opened, and why.
    NotOpened(String),
}

/// The words that differ by the view a result is shown on.
pub struct Words<'a> {
    /// What the view does with the result where the window was open
    /// already, after "its <view> view".
    pub open: &'a str,
    /// What the view does with the result where the window was opened,
    /// after "which".
    pub opened: &'a str,
    /// What follows the line that says why no window opened.
    pub not_opened: &'a str,
}

/// The line that says how showing a result on `view` went, in `words`;
/// where no window opened, the first line of why and under it what
/// `words` puts there.
pub fn line(view: View, words: &Words, shown: &Shown) -> String {
    let title = view.title();
    match shown {
        Shown::AlreadyOpen => format!(
            "the window on the work is already open: its {title} view {}",
            words.open
        ),
        Shown::Opened => format!(
            "opened the window on the work on its {title} view, which {}; \
             it stays until you close it",
            words.opened
        ),
        Shown::NotOpened(why) => format!(
            "the window on the work did not open: {}\n{}",
            why.lines().next().unwrap_or(""),
            words.not_opened
        ),
    }
}

#[cfg(test)]
#[path = "tests/window.rs"]
mod tests;
