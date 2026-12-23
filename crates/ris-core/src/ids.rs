//! Identifiers.
//!
//! Short, typed and assigned in sequence per kind, so a person can type
//! them: `I-1`, `D-1`, `C-1`. Evidence is addressed by the hash of its
//! content. One store per project means no namespace is needed.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! sequential_id {
    ($name:ident, $prefix:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, derive_more::Display,
        )]
        #[display("{}-{}", $prefix, _0)]
        pub struct $name(pub u32);

        /// Stored and shown in its display form, `I-1`.
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                s.parse().map_err(serde::de::Error::custom)
            }
        }

        impl std::str::FromStr for $name {
            type Err = IdParseError;

            /// The hyphen is for reading, so input may leave it out:
            /// `D-5`, `D5`, `d-5` and `d5` are the same id. Output is
            /// always `D-5`.
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let rest = s
                    .get(..$prefix.len())
                    .filter(|p| p.eq_ignore_ascii_case($prefix))
                    .map(|_| &s[$prefix.len()..])
                    .map(|r| r.strip_prefix('-').unwrap_or(r))
                    .ok_or(IdParseError::WrongPrefix { expected: $prefix })?;
                // Digits only: `u32` parsing alone would take `+7`.
                if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(IdParseError::NotANumber);
                }
                rest.parse::<u32>()
                    .map(Self)
                    .map_err(|_| IdParseError::NotANumber)
            }
        }
    };
}

sequential_id!(PhaseId, "P", "A phase: a set of items with an exit review.");
sequential_id!(ItemId, "I", "An item: one unit of work and one commit.");
sequential_id!(
    DecisionId,
    "D",
    "A decision: a question with options, mechanical or substantive."
);
sequential_id!(
    ClaimId,
    "C",
    "A claim: a statement the harness holds, with provenance and a falsifier."
);
sequential_id!(
    MessageId,
    "M",
    "A message: a typed, targeted note between agents."
);
sequential_id!(
    ActionId,
    "A",
    "A person action: something only the person can do, linked to the work it blocks or informs."
);

/// Why an id failed to parse.
#[derive(Clone, Debug, PartialEq, Eq, derive_more::Display)]
pub enum IdParseError {
    /// The text did not start with the kind's prefix and a dash.
    #[display("expected an id like {expected}-1")]
    WrongPrefix {
        /// The prefix that was expected.
        expected: &'static str,
    },
    /// The part after the dash was not a number.
    #[display("the part after the dash must be a number")]
    NotANumber,
}

impl std::error::Error for IdParseError {}

/// The ids of one kind that `text` names, in the order named: each word
/// of the text, letters, digits and dashes, that is an id written in its
/// display form (`M-3`). The forms an id typed at the command line may
/// take (`m3`) are not read here, since in prose they are as often
/// other words.
pub fn named_in<T>(text: &str) -> impl Iterator<Item = T> + '_
where
    T: std::str::FromStr + fmt::Display,
{
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter_map(|word| word.parse::<T>().ok().filter(|id| id.to_string() == word))
}

/// A check's name, as declared in the project's checks file.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(
    Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, derive_more::Display,
)]
pub struct CheckId(pub String);

/// A 32-byte hash, hex-encoded when displayed and when stored. The
/// default is all zeros: the `prev` of a log's first event.
#[derive(
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    derive_more::Display,
    derive_more::Debug,
)]
#[display("{}", self.to_hex())]
#[debug("Hash({})", &self.to_hex()[..12])]
pub struct Hash(pub [u8; 32]);

impl Hash {
    /// The hex encoding, 64 characters.
    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// From 64 hex characters, either case.
    pub fn from_hex(s: &str) -> Option<Self> {
        let bytes = decode_hex(s)?;
        Some(Self(bytes.try_into().ok()?))
    }
}

/// Bytes from hex, either case; `None` on anything else.
pub fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

impl Serialize for Hash {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Hash {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::from_hex(&s).ok_or_else(|| serde::de::Error::custom("expected 64 hex characters"))
    }
}

/// Evidence is addressed by the hash of its content. Stored and shown
/// as `E-<hex>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, derive_more::Display)]
#[display("E-{_0}")]
pub struct EvidenceId(pub Hash);

impl std::str::FromStr for EvidenceId {
    type Err = IdParseError;

    /// `E-<hex>` or `E<hex>`, either case, the full 64 characters.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let rest = s
            .strip_prefix(['E', 'e'])
            .map(|r| r.strip_prefix('-').unwrap_or(r))
            .ok_or(IdParseError::WrongPrefix { expected: "E" })?;
        Hash::from_hex(rest)
            .map(Self)
            .ok_or(IdParseError::NotANumber)
    }
}

impl Serialize for EvidenceId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for EvidenceId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A git commit, by its full hash as git prints it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, derive_more::Display)]
pub struct CommitHash(pub String);

/// An agent's configured name: a durable pseudonym for a seat, never a
/// real person's name. The configuration that declares it is scanned
/// like any other free text.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(
    Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, derive_more::Display,
)]
pub struct AgentName(pub String);

/// Who did something: the person, or an agent under its name. Stored
/// as `{"kind": "person"}` or `{"kind": "agent", "seat": "heron"}`.
/// Its schema is the schema of that stored form, which carries no
/// description: the derive takes the stored form's schema from the
/// `serde` attributes, and the empty description keeps this comment out
/// of it (schemars inserts a description only where it is not empty).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(description = ""))]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, derive_more::Display)]
#[serde(into = "ActorRepr", from = "ActorRepr")]
pub enum Actor {
    /// The one person directing the work.
    #[display("the person")]
    Person,
    /// An agent, by its configured name.
    #[display("agent {_0}")]
    Agent(AgentName),
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ActorRepr {
    Person,
    Agent { seat: AgentName },
}

impl From<Actor> for ActorRepr {
    fn from(a: Actor) -> Self {
        match a {
            Actor::Person => Self::Person,
            Actor::Agent(seat) => Self::Agent { seat },
        }
    }
}

impl From<ActorRepr> for Actor {
    fn from(a: ActorRepr) -> Self {
        match a {
            ActorRepr::Person => Self::Person,
            ActorRepr::Agent { seat } => Self::Agent(seat),
        }
    }
}

#[cfg(test)]
#[path = "tests/ids.rs"]
mod tests;
