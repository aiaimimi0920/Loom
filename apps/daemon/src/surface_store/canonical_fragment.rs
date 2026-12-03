//! Emit cold JSON through the caller's serializer without building a nested `Value`.
//! Raw insertion would retain arbitrary input whitespace, escapes and duplicates in the digest.
use std::fmt;

use serde::{
    de::{Error as _, MapAccess, SeqAccess, Visitor},
    ser::{Error as _, SerializeMap, SerializeSeq},
    Deserializer as _, Serialize, Serializer,
};
use serde_json::{value::RawValue, Map, Value};

struct Fragment<'a>(&'a RawValue);

pub(super) fn serialize<S: Serializer>(raw: &RawValue, s: S) -> Result<S::Ok, S::Error> {
    let text = raw.get();
    let mut de = serde_json::Deserializer::from_str(text);
    match text.as_bytes().first() {
        Some(b'[') => de
            .deserialize_seq(Array(s.serialize_seq(None)?))
            .map_err(S::Error::custom),
        Some(b'{') => de.deserialize_map(Object(s)).map_err(S::Error::custom),
        _ => serde_json::from_str::<Value>(text)
            .map_err(S::Error::custom)?
            .serialize(s),
    }
}

impl Serialize for Fragment<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize(self.0, serializer)
    }
}

struct Array<S>(S);

impl<'de, S: SerializeSeq> Visitor<'de> for Array<S> {
    type Value = S::Ok;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a JSON array")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self::Value, A::Error> {
        while let Some(element) = seq.next_element::<&RawValue>()? {
            self.0
                .serialize_element(&Fragment(element))
                .map_err(A::Error::custom)?;
        }
        self.0.end().map_err(A::Error::custom)
    }
}

struct Object<S>(S);

impl<'de, S: Serializer> Visitor<'de> for Object<S> {
    type Value = S::Ok;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        // Use the active serde_json::Map implementation for the exact ordering of `Value`,
        // including feature-unified preserve_order builds. Only index this level's raw spans.
        let mut keys = Map::new();
        let mut spans = Vec::new();
        while let Some((key, raw)) = map.next_entry::<String, &RawValue>()? {
            if let Some(slot) = keys.get(&key) {
                spans[slot.as_u64().expect("fragment slot") as usize] = raw;
            } else {
                keys.insert(key, Value::from(spans.len()));
                spans.push(raw);
            }
        }
        let mut out = self
            .0
            .serialize_map(Some(keys.len()))
            .map_err(A::Error::custom)?;
        for (key, slot) in keys {
            let raw = spans[slot.as_u64().expect("fragment slot") as usize];
            out.serialize_entry(&key, &Fragment(raw))
                .map_err(A::Error::custom)?;
        }
        out.end().map_err(A::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_value_canonical_bytes_at_any_embedding_depth() {
        let input = r#"{ "b": [ -0, 1.0e2, "\u0061", {"z":0,"a":[]} ], "a":5,"a":6 }"#;
        let raw: &RawValue = serde_json::from_str(input).unwrap();
        let parsed: Value = serde_json::from_str(input).unwrap();
        assert_eq!(
            serde_json::to_vec_pretty(&[vec![Fragment(raw)]]).unwrap(),
            serde_json::to_vec_pretty(&[vec![parsed]]).unwrap(),
        );
    }
}
