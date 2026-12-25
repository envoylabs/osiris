//! Whether a seat holds back near its usage limit: it finishes what it
//! holds and takes no new work once a usage window of its account has
//! reached the share the person set for that window in the seat's
//! binding (`hold_back`, `crate::config::AgentConfig`).
//!
//! Windows and their limits differ by agent tool and by model, so a
//! threshold is a seat's own, named by the tool's name for the window as
//! the seat's report gives it (`crate::usage_windows`). A seat with no
//! threshold never holds back. ris has no measure of an item's size, so
//! a seat past its threshold takes no item at all.
//!
//! [`held`] decides it, with no effect, and every place that asks asks
//! it there: the commands by which a seat takes new work, the supervisor
//! before it starts a seat, the stop of a run, `ris up` and `ris status`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::usage_windows::Report;

/// A share of a usage window, as a whole percentage from 0 to 100.
/// Written in the configuration as a string with its sign: `"90%"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Percent(u8);

impl Percent {
    /// The percentage as a number: 90 for 90%.
    pub fn get(self) -> u8 {
        self.0
    }

    /// The percentage `text` writes (`"90%"`), or why it is none.
    pub fn parse(text: &str) -> Result<Percent, String> {
        text.strip_suffix('%')
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|n| *n <= 100)
            .map(Percent)
            .ok_or_else(|| {
                format!(
                    "`{text}` is not a percentage: write a whole number from 0 to 100 \
                     followed by %, as \"90%\""
                )
            })
    }
}

impl std::fmt::Display for Percent {
    // Mutable by interface: `std::fmt::Display::fmt` hands its
    // implementer the formatter through `&mut`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}%", self.0)
    }
}

impl Serialize for Percent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Percent {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Percent::parse(&text).map_err(serde::de::Error::custom)
    }
}

impl schemars::JsonSchema for Percent {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Percent".into()
    }

    // Mutable by interface: `schemars::JsonSchema::json_schema` hands its
    // implementer the generator through `&mut`; this one does not use it.
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "A whole percentage from 0 to 100 with its sign, as \"90%\"."
        })
    }
}

/// A threshold as `ris seat set --hold-back` gives it, `<window>=<N%>`:
/// the window by its tool's name, and the share.
pub fn threshold_arg(text: &str) -> Result<(String, Percent), String> {
    let (window, share) = text
        .split_once('=')
        .ok_or_else(|| format!("`{text}` names no share: write <window>=<N%>, as five_hour=90%"))?;
    if window.is_empty() {
        return Err(format!(
            "`{text}` names no window: write <window>=<N%>, as five_hour=90%"
        ));
    }
    Ok((window.to_owned(), Percent::parse(share)?))
}

/// One window that holds a seat back: its name, the share of it used as
/// a whole percentage (the report's share, rounded), the threshold it
/// has reached, and when it resets, in milliseconds since the Unix
/// epoch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Holding {
    pub window: String,
    pub used: u32,
    pub threshold: Percent,
    pub resets_at: u64,
}

/// Why a seat holds back: the windows that hold it, in its report's
/// order, and when the last of them resets (`until`), in milliseconds
/// since the Unix epoch, at which it no longer holds back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Held {
    pub windows: Vec<Holding>,
    pub until: u64,
}

/// Whether a seat with `thresholds` holds back at the time `now`, in
/// milliseconds since the Unix epoch, by its latest `report`: each
/// window the report gives that a threshold names, whose share used,
/// rounded to a whole percentage, is at the threshold or past it, and
/// whose reset is later than `now`. A window's share stands until its
/// reset and no longer. A window with no reset in the report holds
/// nothing back, since nothing would say when the share no longer
/// stands; a threshold whose window the report does not give, and a
/// seat with no report, likewise. `None` where no window holds it.
pub fn held(
    thresholds: &BTreeMap<String, Percent>,
    report: Option<&Report>,
    now: u64,
) -> Option<Held> {
    let windows: Vec<Holding> = report
        .into_iter()
        .flat_map(|r| &r.windows)
        .filter_map(|w| {
            let threshold = *thresholds.get(&w.name)?;
            let resets_at = w.resets_at.filter(|at| *at > now)?;
            let used = whole_percent(w.used);
            (used >= u32::from(threshold.get())).then(|| Holding {
                window: w.name.clone(),
                used,
                threshold,
                resets_at,
            })
        })
        .collect();
    let until = windows.iter().map(|h| h.resets_at).max()?;
    Some(Held { windows, until })
}

/// The windows `thresholds` names that `report` does not give, in name
/// order: a threshold with nothing to be compared with. Every one of
/// them where there is no report.
pub fn unmatched<'a>(
    thresholds: &'a BTreeMap<String, Percent>,
    report: Option<&Report>,
) -> Vec<&'a str> {
    thresholds
        .keys()
        .filter(|name| !report.is_some_and(|r| r.windows.iter().any(|w| &w.name == *name)))
        .map(String::as_str)
        .collect()
}

/// A share as a fraction (0.37) as a whole percentage (37), rounded; a
/// share below nothing is nothing.
fn whole_percent(share: f64) -> u32 {
    let percent = (share * 100.0).round();
    if percent <= 0.0 {
        0
    } else {
        // Shares are fractions near 1, so the percentage is far inside
        // u32; `as` saturates in any case.
        percent as u32
    }
}

/// Why a seat holds back, in words: each window with its share used, its
/// threshold and its reset.
pub fn said(h: &Held) -> String {
    let windows = h
        .windows
        .iter()
        .map(|w| {
            format!(
                "{} {}% used, at its threshold of {}, resets {}",
                w.window,
                w.used,
                w.threshold,
                crate::status::clock(w.resets_at)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!("held back near its usage limit: {windows}")
}

/// `seat`'s thresholds as `ris status` says them, on one line, with
/// those that have nothing to be compared with in its report; `None`
/// for a seat with none.
pub fn thresholds_said(
    thresholds: &BTreeMap<String, Percent>,
    report: Option<&Report>,
) -> Option<String> {
    if thresholds.is_empty() {
        return None;
    }
    let set = thresholds
        .iter()
        .map(|(window, share)| format!("{window} at {share}"))
        .collect::<Vec<_>>()
        .join(", ");
    let missing = unmatched(thresholds, report);
    let note = if missing.is_empty() {
        String::new()
    } else {
        format!(
            "; not in its tool's report, so nothing to be compared with: {}",
            missing.join(", ")
        )
    };
    Some(format!("holds back at {set}{note}"))
}

/// Whether `seat` of the project `p` holds back now, by its binding's
/// thresholds and its latest report ([`at`], at the clock's time).
pub fn now(p: &crate::project::Project, seat: &str) -> Option<Held> {
    at(p, seat, crate::project::now_millis())
}

/// Whether `seat` of the project `p` holds back at the time `now`, by
/// its binding's thresholds and its latest report: [`held`], read from
/// the configuration and the report's file. `None` for a seat the
/// configuration does not name.
pub fn at(p: &crate::project::Project, seat: &str, now: u64) -> Option<Held> {
    let cfg = p.config.agents.get(seat)?;
    if cfg.hold_back.is_empty() {
        return None;
    }
    let report = crate::usage_windows::latest(&p.root, seat);
    held(&cfg.hold_back, report.as_ref(), now)
}

/// Whether a seat that holds back is started all the same, in `state`:
/// it has an item in hand that waits for it (`State::to_finish`: one it
/// has claimed, or one it finished whose merge was refused), which it is
/// started to finish, so that a refused merge or a failed check of that
/// item is fixed before its window resets. An item handed over with no
/// merge refused since does not count: ris runs its checks and its merge
/// with no agent, so a start for it would find the seat nothing to do
/// but take new work, which the hold refuses it, as it does a seat with
/// nothing in hand.
pub fn finishes(state: &ris_core::state::State, seat: &ris_core::ids::AgentName) -> bool {
    state.to_finish(seat).next().is_some()
}

/// Refused where `actor` is a seat that holds back now ([`now`]): for
/// the commands by which a seat takes new work. The person, and a seat
/// that does not hold back, go on. For a seat whose tool is asked apart
/// from a run, the report is first awaited from the asking since the
/// seat last put an item down (`crate::usage_ask::awaited`); where none
/// comes within its bound (`crate::usage_ask::WAITED`), the seat goes on.
pub fn takes_new_work(
    p: &crate::project::Project,
    actor: &ris_core::ids::Actor,
) -> Result<(), crate::project::CliError> {
    takes_new_work_by(
        p,
        actor,
        std::time::Instant::now() + crate::usage_ask::WAITED,
    )
}

/// [`takes_new_work`], with the asking awaited until `deadline`.
pub fn takes_new_work_by(
    p: &crate::project::Project,
    actor: &ris_core::ids::Actor,
    deadline: std::time::Instant,
) -> Result<(), crate::project::CliError> {
    let ris_core::ids::Actor::Agent(seat) = actor else {
        return Ok(());
    };
    if crate::usage_ask::awaited(p, &seat.0, deadline)? == crate::usage_ask::Awaited::Unanswered {
        return Ok(());
    }
    match now(p, &seat.0) {
        Some(held) => Err(crate::project::CliError::HeldBack {
            seat: seat.0.clone(),
            held,
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/hold_back.rs"]
mod tests;
