//! Large JSON fields can borrow their durable byte range until requested or mutated.
use std::{cell::Cell, collections::BTreeSet, fmt, sync::Arc};

use serde::{
    de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor},
    ser::Error as _,
    Deserialize, Deserializer, Serialize, Serializer,
};
use serde_json::{value::RawValue, Value};

use super::disk_json::{self, DiskJson};

thread_local! {
    static MODE: Cell<OutputMode> = const { Cell::new(OutputMode::Normal) };
}

#[derive(Clone, Copy)]
enum OutputMode {
    Normal,
    ResourceRefs,
    DiskFragments,
}

fn with_mode<T>(mode: OutputMode, f: impl FnOnce() -> T) -> T {
    struct Restore(OutputMode);
    impl Drop for Restore {
        fn drop(&mut self) {
            MODE.set(self.0);
        }
    }
    let _restore = Restore(MODE.replace(mode));
    f()
}

pub(crate) fn with_resource_projection<T>(f: impl FnOnce() -> T) -> T {
    with_mode(OutputMode::ResourceRefs, f)
}

/// Only for store writes: stream the canonical projection at its new nesting depth.
pub(super) fn with_disk_fragments<T>(f: impl FnOnce() -> T) -> T {
    with_mode(OutputMode::DiskFragments, f)
}

#[derive(Clone, Debug)]
pub(crate) struct ColdValue(Arc<ColdData>);

#[derive(Debug)]
struct ColdData {
    disk: DiskJson,
    refs: Box<[String]>,
}

impl ColdValue {
    pub(super) fn read(&self) -> serde_json::Result<Value> {
        let bytes = self.0.disk.read().map_err(serde_json::Error::io)?;
        serde_json::from_slice(&bytes)
    }

    pub(super) fn equals_value(&self, value: &Value) -> bool {
        self.read().is_ok_and(|v| v == *value)
    }
}

impl PartialEq for ColdValue {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || matches!((self.read(), other.read()), (Ok(a), Ok(b)) if a == b)
    }
}

impl Serialize for ColdValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match MODE.get() {
            OutputMode::ResourceRefs => self.0.refs.serialize(serializer),
            OutputMode::DiskFragments => {
                let bytes = self.0.disk.read().map_err(S::Error::custom)?;
                let raw: &RawValue = serde_json::from_slice(&bytes).map_err(S::Error::custom)?;
                super::canonical_fragment::serialize(raw, serializer)
            }
            OutputMode::Normal => self.read().map_err(S::Error::custom)?.serialize(serializer),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum LazyState {
    Hot(Value),
    Disk(ColdValue),
}

impl Default for LazyState {
    fn default() -> Self {
        Self::Hot(Value::Null)
    }
}

impl From<Value> for LazyState {
    fn from(value: Value) -> Self {
        Self::Hot(value)
    }
}

impl LazyState {
    pub(crate) fn get_value(&self) -> serde_json::Result<Value> {
        match self {
            Self::Hot(value) => Ok(value.clone()),
            Self::Disk(value) => value.read(),
        }
    }

    pub(crate) fn make_mut(&mut self) -> serde_json::Result<&mut Value> {
        if let Self::Disk(value) = self {
            *self = Self::Hot(value.read()?);
        }
        let Self::Hot(value) = self else {
            unreachable!()
        };
        Ok(value)
    }
}

impl PartialEq for LazyState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Hot(a), Self::Hot(b)) => a == b,
            (Self::Disk(a), Self::Disk(b)) => a == b,
            (Self::Disk(d), Self::Hot(v)) | (Self::Hot(v), Self::Disk(d)) => d.equals_value(v),
        }
    }
}

impl Serialize for LazyState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Hot(v) => v.serialize(serializer),
            Self::Disk(v) => v.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for LazyState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !disk_json::is_active() {
            return Value::deserialize(deserializer).map(Self::Hot);
        }
        let raw = <&RawValue>::deserialize(deserializer)?;
        if raw.get().len() >= 1024 {
            if let Some(disk) = disk_json::capture_current(raw).map_err(D::Error::custom)? {
                let mut refs = BTreeSet::new();
                // Validate numbers, nesting and escaped strings under the same decoder as Value;
                // visiting only the current field avoids rebuilding even a transient JSON tree.
                RefScan(&mut refs)
                    .deserialize(&mut serde_json::Deserializer::from_str(raw.get()))
                    .map_err(D::Error::custom)?;
                let refs = refs.into_iter().collect();
                return Ok(Self::Disk(ColdValue(Arc::new(ColdData { disk, refs }))));
            }
        }
        serde_json::from_str(raw.get())
            .map(Self::Hot)
            .map_err(D::Error::custom)
    }
}

struct RefScan<'a>(&'a mut BTreeSet<String>);

impl<'de> DeserializeSeed<'de> for RefScan<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for RefScan<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, text: &str) -> Result<(), E> {
        for (start, _) in text.match_indices("sha256:") {
            if let Some(id) = text.get(start..start + 71) {
                if id.as_bytes()[7..].iter().all(u8::is_ascii_hexdigit) {
                    self.0.insert(id.to_ascii_lowercase());
                }
            }
        }
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(RefScan(self.0))?.is_some() {}
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while map.next_key_seed(RefScan(self.0))?.is_some() {
            map.next_value_seed(RefScan(self.0))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{disk_json::DiskSource, result_payload::ResultPort};
    use super::*;

    fn from_generation<T: serde::de::DeserializeOwned>(json: &str) -> serde_json::Result<T> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.json");
        std::fs::write(&path, json).unwrap();
        let (source, bytes) = DiskSource::open(&path).unwrap();
        source.with_input(&bytes, || serde_json::from_slice(&bytes))
    }

    #[test]
    fn cold_state_indexes_decoded_keys_and_values_and_restores_mutable_json() {
        let a = "A".repeat(64);
        let b = "B".repeat(64);
        let raw = format!(
            r#"{{"prefix \u0073ha256:{a}":[null,42,"sha\u003256:{b} + more"],"pad":"{}"}}"#,
            "x".repeat(1024)
        );
        let value: Value = serde_json::from_str(&raw).unwrap();
        let mut state: LazyState = from_generation(&raw).unwrap();
        assert!(matches!(state, LazyState::Disk(_)));
        let refs = with_resource_projection(|| serde_json::to_value(&state)).unwrap();
        assert_eq!(
            refs,
            serde_json::json!([
                format!("sha256:{}", a.to_ascii_lowercase()),
                format!("sha256:{}", b.to_ascii_lowercase())
            ])
        );
        assert_eq!(
            state,
            serde_json::from_value::<LazyState>(value.clone()).unwrap()
        );
        assert_eq!(
            serde_json::to_string_pretty(&state).unwrap(),
            serde_json::to_string_pretty(&value).unwrap()
        );
        state.make_mut().unwrap()["pad"] = Value::Null;
        assert!(matches!(state, LazyState::Hot(_)));
        assert_eq!(state.get_value().unwrap()["pad"], Value::Null);
    }

    #[test]
    fn cold_json_port_accepts_late_tag_and_preserves_wire_format() {
        let raw = format!(
            r#"{{"value":[{{"z":1,"a":2}},"{}"],"kind":"value"}}"#,
            "x".repeat(1024)
        );
        let cold: ResultPort = from_generation(&raw).unwrap();
        let hot: ResultPort = serde_json::from_value(serde_json::from_str(&raw).unwrap()).unwrap();
        assert_eq!(cold, hot);
        assert_eq!(
            serde_json::to_string_pretty(&cold).unwrap(),
            serde_json::to_string_pretty(&hot).unwrap()
        );
        assert_eq!(
            with_resource_projection(|| serde_json::to_value(&cold)).unwrap(),
            serde_json::json!({"kind":"value","value":[]})
        );
    }
}
