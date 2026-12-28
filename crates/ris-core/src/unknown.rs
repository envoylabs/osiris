//! What a stored event holds that this build does not know, which a
//! newer build wrote: a kind of event it has no variant for, or, on a
//! kind it has, a field or a value that one of its types does not have.
//! A new kind of event, a new field on one and a new value of one of its
//! types are each an addition the log's format allows at any time, so a
//! build that still runs meets what a newer one wrote.
//!
//! The answer comes from serde's own derive, and no error text is read:
//! the stored JSON is offered to [`Structure`]'s deserializer with an
//! error type of this module's, [`Probe`], whose `unknown_variant` and
//! `unknown_field` calls are the derive's report of a name its type does
//! not have. No list of kinds or fields is kept beside the types.

use serde::Deserialize;
use serde::de::value::{MapDeserializer, SeqDeserializer};
use serde::de::{self, IntoDeserializer, Visitor};

use crate::event::Structure;

/// What a stored event holds that this build does not know: a newer
/// build wrote it.
#[derive(Debug, Clone, PartialEq, Eq, derive_more::Display)]
pub enum Unknown {
    /// The event is of a kind this build has no variant for.
    #[display("of a kind this ris does not know (`{_0}`)")]
    Kind(String),
    /// The event is of a kind this build knows, and holds a field that
    /// the kind, or a type inside it, does not have here.
    #[display("of a kind this ris knows (`{kind}`), with a field it does not know (`{field}`)")]
    Field { kind: String, field: String },
    /// The event is of a kind this build knows, and holds a value of one
    /// of its types (a variant of an enum) that the type does not have
    /// here.
    #[display("of a kind this ris knows (`{kind}`), with a value it does not know (`{value}`)")]
    Value { kind: String, value: String },
}

/// Whether `kind` is the `event` tag of one of [`Structure`]'s
/// variants: a kind of event this build knows. A stored event of a kind
/// it does not know was written by a newer build.
///
/// The tag alone is offered to [`Structure`]'s deserializer, whose
/// rejection of a tag it does not have is the `unknown_variant` call of
/// the error type.
pub fn known_kind(kind: &str) -> bool {
    let tag_alone = MapDeserializer::<_, Probe>::new(std::iter::once(("event", kind)));
    !matches!(Structure::deserialize(tag_alone), Err(Probe::Variant(_)))
}

/// What the stored structure `json` holds that this build does not know,
/// where it is a kind it does not know, or a known kind that does not
/// decode for a field or a value it does not know. `None` for a
/// structure that decodes, and for one that fails for another cause (a
/// field missing, a value of the wrong type, no `event` tag), which no
/// newer build wrote.
pub fn unknown_in(json: &serde_json::Value) -> Option<Unknown> {
    let kind = json.get("event")?.as_str()?.to_owned();
    if !known_kind(&kind) {
        return Some(Unknown::Kind(kind));
    }
    match Structure::deserialize(Json(json)) {
        Err(Probe::Field(field)) => Some(Unknown::Field { kind, field }),
        Err(Probe::Variant(value)) => Some(Unknown::Value { kind, value }),
        Ok(_) | Err(Probe::Other) => None,
    }
}

/// What [`Structure`]'s deserializer was refused for: a variant's name
/// or a field's name that its type does not have, or anything else.
#[derive(Debug, derive_more::Display)]
enum Probe {
    #[display("a variant this build does not have (`{_0}`)")]
    Variant(String),
    #[display("a field this build does not have (`{_0}`)")]
    Field(String),
    #[display("not an event this build can read")]
    Other,
}

impl std::error::Error for Probe {}

impl de::Error for Probe {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Self::Other
    }

    fn unknown_variant(variant: &str, _: &'static [&'static str]) -> Self {
        Self::Variant(variant.to_owned())
    }

    fn unknown_field(field: &str, _: &'static [&'static str]) -> Self {
        Self::Field(field.to_owned())
    }
}

/// A stored structure's JSON as a deserializer whose error is [`Probe`]:
/// `serde_json`'s own deserializers give only `serde_json`'s error, which
/// says what was refused in its text alone. Each value is offered as it
/// is, by its JSON type; [`Structure`] is tagged inside its content, so
/// serde takes the whole event this way and decodes its variant from
/// what it took, with [`Probe`] as the error throughout.
struct Json<'a>(&'a serde_json::Value);

impl<'de> de::Deserializer<'de> for Json<'_> {
    type Error = Probe;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Probe> {
        use serde_json::Value as J;
        match self.0 {
            J::Null => visitor.visit_unit(),
            J::Bool(b) => visitor.visit_bool(*b),
            J::Number(n) => number(n, visitor),
            J::String(s) => visitor.visit_str(s),
            J::Array(values) => visitor.visit_seq(SeqDeserializer::new(values.iter().map(Json))),
            J::Object(fields) => visitor.visit_map(MapDeserializer::new(
                fields
                    .iter()
                    .map(|(name, value)| (name.as_str(), Json(value))),
            )),
        }
    }

    /// A null is no value and any other is one, as `serde_json` reads an
    /// option.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Probe> {
        match self.0 {
            serde_json::Value::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

impl<'de, 'a> IntoDeserializer<'de, Probe> for Json<'a> {
    type Deserializer = Json<'a>;

    fn into_deserializer(self) -> Json<'a> {
        self
    }
}

/// A JSON number offered as the widest of serde's numbers that holds it.
fn number<'de, V: Visitor<'de>>(n: &serde_json::Number, visitor: V) -> Result<V::Value, Probe> {
    match (n.as_u64(), n.as_i64(), n.as_f64()) {
        (Some(u), _, _) => visitor.visit_u64(u),
        (None, Some(i), _) => visitor.visit_i64(i),
        (None, None, Some(f)) => visitor.visit_f64(f),
        (None, None, None) => Err(Probe::Other),
    }
}

#[cfg(test)]
#[path = "tests/unknown.rs"]
mod tests;
