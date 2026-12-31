//! The numbered names in an event's text part: the fields an event
//! carries one of for each option of a decision, each point of its case
//! or each model of a run. Every writer and every reader of such a
//! field takes its name from here, so the form of a name is stated
//! once.

/// The side of an option a point of a decision's case is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Pro,
    Con,
}

impl Side {
    /// The side's word in a field's name.
    pub const fn name(self) -> &'static str {
        match self {
            Side::Pro => "pro",
            Side::Con => "con",
        }
    }
}

/// The field holding the text of a decision's option `n`.
pub fn option(n: usize) -> String {
    format!("option.{n}")
}

/// What the fields holding option `n`'s points on `side` begin with: the
/// name a point goes by before its place among them is known.
pub fn points(n: usize, side: Side) -> String {
    format!("{}.{}", option(n), side.name())
}

/// The field holding point `k` on `side` of a decision's option `n`.
pub fn point(n: usize, side: Side, k: usize) -> String {
    format!("{}.{k}", points(n, side))
}

/// The field holding fact `k` of a decision's case.
pub fn fact(k: usize) -> String {
    format!("fact.{k}")
}

/// The field holding how fact `k` of a decision's case was checked, or
/// why it was not.
pub fn fact_how(k: usize) -> String {
    format!("{}.how", fact(k))
}

/// The field holding why a decision's case lists no fact.
pub const NO_FACTS: &str = "no_facts";

/// The field holding the name of the `n`th model a run used.
pub fn model(n: usize) -> String {
    format!("model.{n}")
}
