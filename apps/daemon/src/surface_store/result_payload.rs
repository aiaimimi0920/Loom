//! A committed output is read, forwarded or replaced, never edited in place.
//! Keep mutable JSON maps out of that long-lived snapshot; preserve their iteration
//! order and serialize the immutable entries directly, including for the durable digest.
use std::sync::Arc;

use loom_protocol::{SurfacePortValue, SurfaceResultCommit, SurfaceResultEnvelope};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{value::RawValue, Number, Value};

use super::{
    disk_json,
    lazy_state::{ColdValue, LazyState},
};

#[derive(Clone, Debug, Default)]
pub(crate) struct ResultJson(Arc<Node>);

#[derive(Debug, Default, PartialEq)]
enum Node {
    #[default]
    Null,
    Bool(bool),
    Number(Number),
    Text(Box<str>),
    Array(Box<[Node]>),
    Object(Box<[(Box<str>, Node)]>),
    Disk(ColdValue),
}

impl From<Value> for Node {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(v) => Self::Bool(v),
            Value::Number(v) => Self::Number(v),
            Value::String(v) => Self::Text(v.into_boxed_str()),
            Value::Array(values) => Self::Array(values.into_iter().map(Self::from).collect()),
            Value::Object(entries) => Self::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key.into_boxed_str(), Self::from(value)))
                    .collect(),
            ),
        }
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(v) => serializer.serialize_bool(*v),
            Self::Number(v) => v.serialize(serializer),
            Self::Text(v) => serializer.serialize_str(v),
            Self::Array(v) => v.serialize(serializer),
            Self::Object(entries) => serializer.collect_map(entries.iter().map(|(k, v)| (k, v))),
            Self::Disk(value) => value.serialize(serializer),
        }
    }
}

impl PartialEq for ResultJson {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || match (&*self.0, &*other.0) {
                (Node::Disk(a), Node::Disk(b)) => a == b,
                (Node::Disk(disk), node) | (node, Node::Disk(disk)) => {
                    disk.read().is_ok_and(|value| Node::from(value) == *node)
                }
                (a, b) => a == b,
            }
    }
}

impl From<Value> for ResultJson {
    fn from(value: Value) -> Self {
        Self(Arc::new(Node::from(value)))
    }
}

impl Serialize for ResultJson {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ResultJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match LazyState::deserialize(deserializer)? {
            LazyState::Hot(value) => Self::from(value),
            LazyState::Disk(value) => Self(Arc::new(Node::Disk(value))),
        })
    }
}

pub(crate) type StoredResult = SurfaceResultEnvelope<ResultPort, ResultJson>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ResultPort {
    Json(ResultJson),
    Descriptor(SurfacePortValue),
}

impl<'de> Deserialize<'de> for ResultPort {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !disk_json::is_active() {
            return SurfacePortValue::deserialize(deserializer).map(Self::from);
        }
        // Internally tagged enums buffer the payload as serde Content. Inspect the tag
        // on the source slice instead, including when "kind" appears after "value".
        use serde::de::Error as _;
        #[derive(Deserialize)]
        struct Tag<'a> {
            #[serde(borrow)]
            kind: std::borrow::Cow<'a, str>,
        }
        #[derive(Deserialize)]
        struct ValuePort {
            value: ResultJson,
        }
        let raw = <&RawValue>::deserialize(deserializer)?.get();
        let tag: Tag<'_> = serde_json::from_str(raw).map_err(D::Error::custom)?;
        if tag.kind == "value" {
            let port: ValuePort = serde_json::from_str(raw).map_err(D::Error::custom)?;
            Ok(Self::Json(port.value))
        } else {
            serde_json::from_str::<SurfacePortValue>(raw)
                .map(Self::from)
                .map_err(D::Error::custom)
        }
    }
}

impl From<SurfacePortValue> for ResultPort {
    fn from(port: SurfacePortValue) -> Self {
        match port {
            SurfacePortValue::Value { value } => Self::Json(value.into()),
            descriptor @ (SurfacePortValue::Resource { .. } | SurfacePortValue::Stream { .. }) => {
                Self::Descriptor(descriptor)
            }
        }
    }
}

impl ResultPort {
    pub(crate) fn descriptor(&self) -> Option<&SurfacePortValue> {
        match self {
            Self::Json(_) => None,
            Self::Descriptor(port) => Some(port),
        }
    }
}

impl Serialize for ResultPort {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum JsonPort<'a> {
            Value { value: &'a ResultJson },
        }
        match self {
            Self::Json(value) => JsonPort::Value { value }.serialize(serializer),
            Self::Descriptor(port) => port.serialize(serializer),
        }
    }
}

pub(super) fn freeze_result(commit: SurfaceResultCommit) -> StoredResult {
    let SurfaceResultCommit {
        protocol_version,
        instance_id,
        request_id,
        generation,
        result_revision,
        outputs,
        state_patch,
    } = commit;
    let outputs = outputs
        .into_iter()
        .map(|(key, port)| (key, ResultPort::from(port)))
        .collect();
    SurfaceResultEnvelope {
        protocol_version,
        instance_id,
        request_id,
        generation,
        result_revision,
        outputs,
        state_patch: state_patch.into(),
    }
}
