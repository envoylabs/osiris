//! The prices a project's configuration gives for a model's tokens, by
//! kind of token (`[prices."<model>"]`), and what a count of tokens costs
//! at them. ris holds no price of its own: each one is the person's,
//! read from the table, and a model the table leaves out has none.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "tests/prices.rs"]
mod tests;

/// The billionths of a US dollar in one.
pub(crate) const NANO: f64 = 1e9;

/// The tokens a price is for.
const MILLION: u128 = 1_000_000;

/// The price of a million tokens. The configuration writes it in US
/// dollars; it is held in billionths of one, a whole number, so that a
/// configuration compares exactly and a cost is worked out without a
/// fraction's error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Price(u64);

impl TryFrom<f64> for Price {
    type Error = String;

    fn try_from(usd: f64) -> Result<Self, String> {
        if usd.is_finite() && usd >= 0.0 {
            Ok(Self((usd * NANO).round() as u64))
        } else {
            Err(format!(
                "a price is US dollars for each million tokens, nought or more, and not {usd}"
            ))
        }
    }
}

impl From<Price> for f64 {
    fn from(price: Price) -> Self {
        price.0 as f64 / NANO
    }
}

impl Price {
    /// What `tokens` cost at this price, in billionths of a US dollar, to
    /// the nearest one.
    pub fn of(self, tokens: u64) -> u64 {
        ((u128::from(self.0) * u128::from(tokens) + MILLION / 2) / MILLION) as u64
    }
}

/// An amount for each kind of token: a count of tokens, or what those
/// tokens cost in billionths of a US dollar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kinds {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Kinds {
    /// These and `other` summed, kind by kind, as a new value.
    pub fn plus(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
        }
    }

    /// The four kinds added up.
    pub fn total(self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

/// One model's prices, `[prices."<model>"]`: a price for each kind of
/// token, every kind given, so that a model either has its prices whole
/// or has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KindPrices {
    pub input: Price,
    pub output: Price,
    pub cache_read: Price,
    pub cache_write: Price,
}

impl KindPrices {
    /// What `tokens` cost at these prices, kind by kind.
    pub fn of(&self, tokens: Kinds) -> Kinds {
        Kinds {
            input: self.input.of(tokens.input),
            output: self.output.of(tokens.output),
            cache_read: self.cache_read.of(tokens.cache_read),
            cache_write: self.cache_write.of(tokens.cache_write),
        }
    }
}

/// The prices of a project, by model as a run's usage report gives the
/// model. Empty where the configuration has no `[prices]` table.
pub type Prices = BTreeMap<String, KindPrices>;
