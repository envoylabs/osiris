//! How much of each usage window a seat's account has used, as the
//! seat's agent tool last reported it. The process that follows a run
//! (`ris seat start`) keeps the latest report of each seat in a file of
//! its own, the latest alone, and `ris status` reads it; the log records
//! none of them, since a long run reports a few hundred times. The
//! report comes from the run's output where the tool writes one there
//! (`crate::adapter::Adapter::usage_windows`), and otherwise from asking
//! the tool apart from the run (`crate::usage_ask`).
//!
//! A report is a seat's own: ris does not know which seats share an
//! account, and seats on one tool may report different windows (a
//! window some models have and others do not). ris holds no list of
//! window names: a window is whatever the tool reported, under the
//! tool's own name for it.
//!
//! The files are kept in a directory of their own under `.osiris/`, and
//! not beside the run files, whose directory a wait follows
//! (`crate::wake::paths`): a report kept there would wake every wait in
//! the project each time a run reported its usage.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::project::DIR;

/// One usage window of an account, as the agent tool reported it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "UsageWindow")]
pub struct Window {
    /// The window, by the agent tool's own name for it.
    pub name: String,
    /// The share of the window used, as a fraction: 0.37 is 37%. It
    /// may pass 1 where the tool lets a run go past its limit.
    pub used: f64,
    /// When the window resets, in milliseconds since the Unix epoch;
    /// null where the tool gave no time.
    pub resets_at: Option<u64>,
    /// How long the window is, in minutes, where the tool says; absent
    /// where it does not (Claude Code's report names its windows by
    /// their length and gives none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mins: Option<u64>,
}

/// A seat's latest report of its account's usage windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "UsageReport")]
pub struct Report {
    /// When the process that followed the seat's run read the report,
    /// from the run's output or from the tool's answer when asked
    /// (`crate::usage_ask`), in milliseconds since the Unix epoch: the
    /// figures are the tool's at that time, not a reading taken now.
    pub read_at: u64,
    /// The windows, in the order their adapter gives them.
    pub windows: Vec<Window>,
}

/// The directory of the reports in the project at `root`.
pub fn dir(root: &Path) -> PathBuf {
    root.join(DIR).join("usage")
}

/// The file of `seat`'s report in the project at `root`.
pub fn file(root: &Path, seat: &str) -> PathBuf {
    dir(root).join(format!("{seat}.json"))
}

/// Keep `report` as `seat`'s latest, in place of the one before. A
/// failure is passed over: the report is extra to the run, which goes
/// on whatever happens to it, and the next report is kept in its turn.
pub fn keep(root: &Path, seat: &str, report: &Report) {
    let _ = std::fs::create_dir_all(dir(root))
        .and_then(|()| serde_json::to_vec(report).map_err(std::io::Error::other))
        .and_then(|bytes| crate::whole::put(&file(root, seat), &bytes));
}

/// Remove `seat`'s report, so that it has none: for a seat whose tool
/// was asked and gave no report, whose report before is no longer the
/// latest the tool would give. A failure is passed over, as by [`keep`].
pub fn forget(root: &Path, seat: &str) {
    let _ = std::fs::remove_file(file(root, seat));
}

/// `seat`'s latest report; `None` where its tool has reported none, or
/// its file cannot be read as one.
pub fn latest(root: &Path, seat: &str) -> Option<Report> {
    let text = std::fs::read_to_string(file(root, seat)).ok()?;
    serde_json::from_str(&text).ok()
}

/// A share as a fraction (0.37) as a whole percentage (37), rounded
/// half away from zero (0.125 is 13); a share below nothing is nothing.
/// Every place that says or compares a share in whole percent goes by
/// this one, so that a window `ris status` prints and the hold it causes
/// give the same figure.
pub fn whole_percent(share: f64) -> u32 {
    let percent = (share * 100.0).round();
    if percent <= 0.0 {
        0
    } else {
        // Shares are fractions near 1, so the percentage is far inside
        // u32; `as` saturates in any case.
        percent as u32
    }
}

/// A report as `ris status` says it, on one line: when it was read,
/// then each window by its name, with its length where the tool gave
/// one, the share used and its reset.
pub fn said(report: &Report) -> String {
    let windows = report
        .windows
        .iter()
        .map(|w| {
            let resets = w.resets_at.map_or_else(
                || "no reset given".to_owned(),
                |at| format!("resets {}", crate::status::clock(at)),
            );
            let length = w
                .length_mins
                .map_or_else(String::new, |mins| format!(" ({mins}-minute window)"));
            format!(
                "{}{length} {}% used, {resets}",
                w.name,
                whole_percent(w.used)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "usage as its tool said at {}: {windows}",
        crate::status::clock(report.read_at)
    )
}

#[cfg(test)]
#[path = "tests/usage_windows.rs"]
mod tests;
