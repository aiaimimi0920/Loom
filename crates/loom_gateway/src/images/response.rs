//! Validate and normalize the entire ordered result before exposing any image.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::borrow::Cow;

use super::{
    input::Expected, png::Budget, GatewayImageOutput, GatewayImageResponse, MAX_OUTPUT_BYTES,
    MAX_PNG_BYTES,
};
use crate::{GatewayError, GatewayResult};

#[derive(Deserialize)]
struct Envelope<'a> {
    model: Option<&'a str>,
    #[serde(borrow, deserialize_with = "read_images")]
    data: Vec<Output<'a>>,
}

#[derive(Deserialize)]
struct Output<'a> {
    #[serde(borrow)]
    b64_json: Cow<'a, str>,
    mime_type: Option<&'a str>,
    order: Option<u32>,
}

// Bound the array while parsing, not after allocating every descriptor.
fn read_images<'de: 'a, 'a, D: Deserializer<'de>>(d: D) -> Result<Vec<Output<'a>>, D::Error> {
    struct Outputs;
    impl<'de> Visitor<'de> for Outputs {
        type Value = Vec<Output<'de>>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("at most six images")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut images = Vec::new();
            while let Some(item) = seq.next_element()? {
                if images.len() == 6 {
                    return Err(A::Error::custom("too many images"));
                }
                images.push(item);
            }
            Ok(images)
        }
    }
    d.deserialize_seq(Outputs)
}

fn malformed(message: &'static str) -> GatewayError {
    GatewayError::MalformedResponse(message.into())
}

pub(super) fn parse(
    body: &[u8],
    mut expected: Expected,
    request_id: Option<String>,
) -> GatewayResult<GatewayImageResponse> {
    let envelope: Envelope =
        serde_json::from_slice(body).map_err(|_| malformed("invalid image result envelope"))?;
    if envelope
        .model
        .is_some_and(|m| m.trim().is_empty() || m.len() > 256 || m.chars().any(char::is_control))
    {
        return Err(malformed("invalid image result model"));
    }
    let count = envelope.data.len();
    if !(1..=6).contains(&count) {
        return Err(malformed("wrong number of image results"));
    }
    let mut budget = Budget::new(MAX_OUTPUT_BYTES);
    let mut images = Vec::with_capacity(count);
    for (index, item) in envelope.data.into_iter().enumerate() {
        if item.order.is_some_and(|order| order != index as u32)
            || !matches!(
                item.mime_type,
                None | Some("image/png" | "image/jpeg" | "image/webp")
            )
            || item.b64_json.len() > MAX_PNG_BYTES.div_ceil(3) * 4
        {
            return Err(malformed("invalid image metadata or order"));
        }
        let bytes = STANDARD
            .decode(item.b64_json.as_bytes())
            .map_err(|_| malformed("invalid image base64"))?;
        let raster = budget
            .normalize_output(&bytes, item.mime_type)
            .map_err(malformed)?;
        if expected.transparent_background && !raster.has_clear {
            return Err(malformed("image lacks transparent pixels"));
        }
        if expected.digests.contains(&raster.digest) {
            return Err(malformed(
                "image result echoes an input or duplicates an output",
            ));
        }
        expected.digests.push(raster.digest);
        images.push(GatewayImageOutput {
            png: raster.png,
            width: raster.dimensions.0,
            height: raster.dimensions.1,
            has_alpha: raster.has_clear,
            opaque: raster.opaque,
            order: index as u32,
        });
    }
    Ok(GatewayImageResponse {
        // A provider may omit or remap the ID; only the requested model was authorized.
        model: expected.model,
        request_id,
        images,
    })
}
