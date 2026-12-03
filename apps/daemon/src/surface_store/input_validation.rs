// RawValue and ignored fields are intentionally not decoded by the field indexer.
// Validate the full input once without retaining object maps, array elements or decoded strings.
fn validate_store_input(bytes: &[u8]) -> Result<(), SurfaceStoreError> {
    validate_store_depth(bytes)?;
    serde_json::from_slice::<CheckedJson>(bytes)?;
    Ok(())
}

fn validate_store_depth(bytes: &[u8]) -> Result<(), SurfaceStoreError> {
    if !json_nesting_is_within_parse_limit(bytes, MAX_SURFACE_STORE_JSON_DEPTH) {
        return Err(invalid_persisted_store(format!(
            "document exceeds the nesting limit of {MAX_SURFACE_STORE_JSON_DEPTH} levels"
        )));
    }
    Ok(())
}

struct CheckedJson(bool);

impl<'de> Deserialize<'de> for CheckedJson {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(CheckedJson(false))
    }
}

impl<'de> serde::de::Visitor<'de> for CheckedJson {
    type Value = Self;

    fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str("valid JSON")
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, text: &str) -> Result<Self, E> {
        Ok(Self(text == "$serde_json::private::RawValue"))
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        if let Some(first) = map.next_key::<Self>()? {
            if first.0 {
                // Value's private serde representation decodes another JSON document from a
                // string. That would bypass the nesting limit checked on the actual input.
                return Err(serde::de::Error::custom("reserved JSON representation key"));
            }
            map.next_value::<Self>()?;
            while map.next_entry::<Self, Self>()?.is_some() {}
        }
        Ok(self)
    }
}

#[cfg(test)]
mod store_input_tests {
    use super::*;

    #[test]
    fn empty_container_exact_depth_and_unknown_field_syntax_are_checked() {
        let nested = |n: usize, leaf: &str| format!("{}{}{}", "[".repeat(n), leaf, "]".repeat(n));
        let n = MAX_SURFACE_STORE_JSON_DEPTH;
        assert!(validate_store_input(nested(n, "null").as_bytes()).is_ok());
        assert!(validate_store_input(nested(n + 1, "").as_bytes()).is_ok());
        assert!(validate_store_input(nested(n + 1, "null").as_bytes()).is_err());
        assert!(validate_store_input(br#"{"unknown":{"x":1e999}}"#).is_err());
        assert!(validate_store_input(br#"{"unknown":"\uD800"}"#).is_err());
        assert!(validate_store_input(br#"{"$serde_json::private::RawValue":"[]"}"#).is_err());
    }
}
