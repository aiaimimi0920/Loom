//! One-shot, explicitly authorized image edits. Discovery never uploads image data.

mod input;
mod png;
mod polish;
pub use polish::{GatewayPolishRequest, GatewayPolishResponse};
mod response;
#[cfg(test)]
mod tests;

use std::io::{Cursor, Read};
use std::time::{Duration, Instant};

use reqwest::blocking::Body;
use serde::Deserialize;
use serde_json::Value;

use crate::{GatewayClient, GatewayError, GatewayResult};

const MIB: usize = 1024 * 1024;
const MAX_REFERENCES: usize = 4;
const MAX_INPUT_BYTES: usize = 24 * MIB;
const MAX_OUTPUT_BYTES: usize = 32 * MIB;
const MAX_PNG_BYTES: usize = 12 * MIB;
const MAX_WIRE_BYTES: usize = MAX_OUTPUT_BYTES.div_ceil(3) * 4 + MIB;

/// Optional explicit inventory declaration, not a claim of tested model behavior.
#[derive(Default, Deserialize)]
pub struct GatewayImageCapabilities {
    pub max_references: usize,
}

impl GatewayImageCapabilities {
    /// Missing metadata is unknown. A duplicate model or malformed declaration is
    /// explicitly unusable, never treated as permission to try a legacy route.
    pub fn from_models(models: &Value, model: &str) -> Option<Self> {
        let target = model.trim();
        let items = models
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| models.get("models").and_then(Value::as_array))
            .or_else(|| models.as_array())?;
        let mut matches = items.iter().filter(|item| {
            item.as_str()
                .or_else(|| item.get("id").and_then(Value::as_str))
                .or_else(|| item.get("name").and_then(Value::as_str))
                .or_else(|| item.get("model").and_then(Value::as_str))
                .map(str::trim)
                == Some(target)
        });
        let entry = matches.next()?;
        if matches.next().is_some() {
            return Some(Self::default());
        }
        let declaration = entry.get("image_edit_v1")?;
        let mut caps = Self::deserialize(declaration).unwrap_or_default();
        caps.max_references = caps.max_references.min(MAX_REFERENCES);
        Some(caps)
    }
}

// Keep Debug off payloads: prompts and pixels must not end up in diagnostics.
pub struct GatewayImageRequest {
    pub model: String,
    pub prompt: String,
    pub image: Vec<u8>,
    pub references: Vec<Vec<u8>>,
    /// Same canvas as the main image. Alpha 0 edits; alpha 255 preserves.
    pub mask: Option<Vec<u8>>,
    pub background: Option<String>,
    pub image_size: Option<String>,
    pub aspect_ratio: Option<String>,
}

pub struct GatewayImageOutput {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    pub opaque: bool,
    pub order: u32,
}

pub struct GatewayImageResponse {
    pub model: String,
    pub request_id: Option<String>,
    pub images: Vec<GatewayImageOutput>,
}

impl GatewayClient {
    /// Call once on a bounded worker. Dropping a local job does not prove that
    /// the provider cancelled it. Never replay a billable request on timeout.
    pub fn edit_image(
        &self,
        request: GatewayImageRequest,
        timeout: Duration,
    ) -> GatewayResult<GatewayImageResponse> {
        self.edit_image_guarded(request, timeout, || true)
    }

    /// Recheck the caller's grant after CPU-heavy decoding and before any upload.
    pub fn edit_image_guarded(
        &self,
        request: GatewayImageRequest,
        timeout: Duration,
        keep_authorized: impl FnOnce() -> bool,
    ) -> GatewayResult<GatewayImageResponse> {
        if !(Duration::from_millis(1)..=Duration::from_secs(900)).contains(&timeout) {
            return Err(GatewayError::InvalidImageRequest("invalid image timeout"));
        }
        let deadline = Instant::now() + timeout;
        let (payload, content_type, expected) = input::prepare(request)?;
        let (body, request_id) = self.post_guarded_with_content_type(
            self.image_edits_url.clone(),
            payload,
            &content_type,
            deadline,
            MAX_WIRE_BYTES,
            keep_authorized,
        )?;
        let result = response::parse(&body, expected, request_id)?;
        remaining(deadline)?;
        Ok(result)
    }

    fn post_guarded(
        &self,
        url: reqwest::Url,
        payload: Vec<u8>,
        deadline: Instant,
        limit: usize,
        keep_authorized: impl FnOnce() -> bool,
    ) -> GatewayResult<(Vec<u8>, Option<String>)> {
        self.post_guarded_with_content_type(
            url,
            payload,
            "application/json",
            deadline,
            limit,
            keep_authorized,
        )
    }

    fn post_guarded_with_content_type(
        &self,
        url: reqwest::Url,
        payload: Vec<u8>,
        content_type: &str,
        deadline: Instant,
        limit: usize,
        keep_authorized: impl FnOnce() -> bool,
    ) -> GatewayResult<(Vec<u8>, Option<String>)> {
        let len = payload.len() as u64;
        // A streamed (non-cloneable) body prevents transport-level replays.
        // Reuse the validated client's no-redirect and origin-specific proxy policy.
        let mut builder = self
            .http
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(Body::sized(Cursor::new(payload), len));
        if let Some(token) = self.auth_token.as_deref() {
            builder = builder.bearer_auth(token);
        }
        if !keep_authorized() {
            return Err(GatewayError::InvalidImageRequest(
                "image authorization changed",
            ));
        }
        let response = builder.timeout(remaining(deadline)?).send()?;
        let status = response.status();
        if !status.is_success() {
            // A provider error may echo a full prompt, an upload, or a credential.
            return Err(GatewayError::HttpStatus {
                status: status.as_u16(),
                code: None,
                message: "Gateway rejected the image request".to_owned(),
            });
        }
        let request_id = response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic()))
            .map(str::to_owned);
        if response
            .content_length()
            .is_some_and(|len| len > limit as u64)
        {
            return Err(GatewayError::ResponseTooLarge(limit));
        }
        let mut body = Vec::new();
        let mut reader = response.take((limit + 1) as u64);
        let mut chunk = [0; 32 * 1024];
        loop {
            remaining(deadline)?;
            let count = reader.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            if body.len() + count > limit {
                return Err(GatewayError::ResponseTooLarge(limit));
            }
            body.extend_from_slice(&chunk[..count]);
        }
        Ok((body, request_id))
    }
}

fn remaining(deadline: Instant) -> GatewayResult<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut).into())
}
