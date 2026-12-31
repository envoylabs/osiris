//! Identifiers.
//!
//! Short, typed and assigned in sequence per kind, so a person can type
//! them: `I-1`, `D-1`, `C-1`. Evidence is addressed by the hash of its
//! content. One store per project means no namespace is needed.

use std::fmt;

use serde::{Deserialize, Serialize};

/// An id of one kind, numbered in sequence and written `<prefix>-<n>`.
/// `$about` is the id's description in the JSON Schema; `$doc` is the
/// thing's, for the Rust documentation.
///
/// The schema is derived from the stored form, a string, with the
/// pattern and description added by schemars' container attributes
/// `with`, `description` and `extend`, which schemars_derive 1.2.3 reads
/// in `src/attr/mod.rs` (lines 98, 124 and 359) and applies in
/// `src/schema_exprs.rs` (`expr_for_container_with`, line 165, then
/// `add_mutators`), read 2026-12-23. The derive writes the impl; the
/// core writes none.
macro_rules! sequential_id {
    ($name:ident, $prefix:literal, $doc:literal, $about:literal) => {
        #[doc = $doc]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        #[cfg_attr(feature = "schema", schemars(with = "String", description = $about))]
        #[cfg_attr(feature = "schema", schemars(extend("pattern" = concat!("^", $prefix, "-[0-9]+$"))))]
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, derive_more::Display,
        )]
        #[display("{}-{}", $prefix, _0)]
        pub struct $name(pub u32);

        impl $name {
            /// The letters an id of this kind begins with, before its dash.
            pub const PREFIX: &'static str = $prefix;
        }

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

sequential_id!(
    PhaseId,
    "P",
    "A phase: a set of items with an exit review.",
    "A phase's id, such as P-3."
);
sequential_id!(
    ItemId,
    "I",
    "An item: one unit of work and one commit.",
    "An item's id, such as I-7."
);
sequential_id!(
    DecisionId,
    "D",
    "A decision: a question with options, mechanical or substantive.",
    "A decision's id, such as D-4."
);
sequential_id!(
    ClaimId,
    "C",
    "A claim: a statement the harness holds, with provenance and a falsifier.",
    "A claim's id, such as C-1."
);
sequential_id!(
    MessageId,
    "M",
    "A message: a typed, targeted note between agents.",
    "A message's id, such as M-2."
);
sequential_id!(
    ActionId,
    "A",
    "A person action: something only the person can do, linked to the work it blocks or informs.",
    "A person action's id, such as A-2."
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

/// The ids of one kind that `text` cites, in the order cited: each word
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
/// default is all zeros: the `prev` of a log's first event. Its schema
/// is the stored string's, as for the sequential ids.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schema",
    schemars(
        with = "String",
        description = "A SHA-256 hash: 64 lowercase hex characters.",
        extend("pattern" = "^[0-9a-f]{64}$")
    )
)]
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
        encode_hex(&self.0)
    }

    /// From 64 hex characters, either case.
    pub fn from_hex(s: &str) -> Option<Self> {
        let bytes = decode_hex(s)?;
        Some(Self(bytes.try_into().ok()?))
    }
}

/// Lowercase hex, two digits per byte.
pub fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
/// as `E-<hex>`. Its schema is the stored string's, as for the
/// sequential ids.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schema",
    schemars(
        with = "String",
        description = "A piece of evidence, addressed by the hash of its content.",
        extend("pattern" = "^E-[0-9a-f]{64}$")
    )
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, derive_more::Display)]
#[display("{}-{_0}", Self::PREFIX)]
pub struct EvidenceId(pub Hash);

impl EvidenceId {
    /// The letter an evidence id begins with, before its dash.
    pub const PREFIX: &'static str = "E";

    /// The fewest hex digits of a hash that cite evidence by its start.
    pub const SHORTEST_START: usize = 8;

    /// `hex` as the start of a hash that cites evidence, in lower case,
    /// as the store names its blobs: at least [`Self::SHORTEST_START`]
    /// hex digits and nothing else. None for any other text.
    pub fn start(hex: &str) -> Option<String> {
        (hex.len() >= Self::SHORTEST_START && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hex.to_ascii_lowercase())
    }
}

impl std::str::FromStr for EvidenceId {
    type Err = IdParseError;

    /// `E-<hex>` or `E<hex>`, either case, the full 64 characters.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let rest = s
            .get(..Self::PREFIX.len())
            .filter(|p| p.eq_ignore_ascii_case(Self::PREFIX))
            .map(|_| &s[Self::PREFIX.len()..])
            .map(|r| r.strip_prefix('-').unwrap_or(r))
            .ok_or(IdParseError::WrongPrefix {
                expected: Self::PREFIX,
            })?;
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
