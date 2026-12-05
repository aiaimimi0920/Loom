use serde::{Deserialize, Serialize};

pub(super) const PROTOCOL: &str = "neuro.otter.watermark.v1";
pub(crate) const MAX_BODY: usize = 8 * 1024;
pub(super) const TTL: u64 = 15_000;
pub(super) const KEEP: u64 = 60_000;
pub(super) type Failure = (u16, &'static str);
pub(super) type Checked<T> = Result<T, Failure>;
pub(super) const INVALID: Failure = (400, "watermark_input_invalid");

pub(super) fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}

fn revision(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mark {
    enabled: bool,
    pattern: String,
    position: u8,
    angle: i16,
    step: [u32; 2],
    size: u8,
    rgb: u32,
    opacity: u8,
}

impl Mark {
    fn valid(&self) -> bool {
        let mut tail = self.pattern.as_str();
        if tail.trim().is_empty()
            || tail.encode_utf16().count() > 256
            || tail.chars().any(char::is_control)
            || self.position > 5
            || !(-45..=45).contains(&self.angle)
            || !self.step.iter().all(|n| (48..=1_000_000).contains(n))
            || !(8..=96).contains(&self.size)
            || self.rgb > 0xffffff
            || !(5..=80).contains(&self.opacity)
        {
            return false;
        }
        while let Some(index) = tail.find(['{', '}']) {
            let Some((key, rest)) = tail[index..]
                .strip_prefix('{')
                .and_then(|s| s.split_once('}'))
            else {
                return false;
            };
            if !matches!(
                key,
                "date" | "time" | "timestamp" | "width" | "height" | "sourceApp"
            ) {
                return false;
            }
            tail = rest;
        }
        true
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub revision: String,
    pub mark: Mark,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Intent {
    pub request_id: String,
    pub receiver_generation: String,
    pub expected_revision: String,
    pub mark: Mark,
}

impl Intent {
    pub fn valid(&self) -> bool {
        identifier(&self.request_id)
            && identifier(&self.receiver_generation)
            && revision(&self.expected_revision)
            && self.mark.valid()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Outcome {
    pub request_id: String,
    pub status: Status,
    pub applied_revision: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Status {
    Applied,
    Conflict,
    Rejected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Report {
    protocol: String,
    pub receiver_id: String,
    pub receiver_generation: Option<String>,
    pub snapshot: Option<Snapshot>,
    pub result: Option<Outcome>,
}

impl Report {
    pub fn valid(&self) -> bool {
        self.protocol == PROTOCOL
            && identifier(&self.receiver_id)
            && self.receiver_generation.as_deref().is_none_or(identifier)
            && self
                .snapshot
                .as_ref()
                .is_none_or(|s| revision(&s.revision) && s.mark.valid())
            && self.result.as_ref().is_none_or(|result| {
                self.receiver_generation.is_some()
                    && identifier(&result.request_id)
                    && match result.status {
                        Status::Applied => self
                            .snapshot
                            .as_ref()
                            .is_some_and(|s| result.applied_revision.as_ref() == Some(&s.revision)),
                        _ => result.applied_revision.is_none(),
                    }
            })
    }
}
