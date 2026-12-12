//! Validate the entire result before exposing any PNG. A sequence of unlabelled
//! OpenAI candidates is not a layer stack, regardless of its length.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::de::{Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

use super::{
    input::Expected, png::Budget, GatewayImageOperation, GatewayImageOutput, GatewayImageResponse,
    GatewayImageRole, MAX_OUTPUT_BYTES, MAX_PNG_BYTES,
};
use crate::{GatewayError, GatewayResult};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    model: &'a str,
    image_operation: GatewayImageOperation,
    #[serde(borrow, deserialize_with = "read_images")]
    data: Vec<Output<'a>>,
    #[serde(rename = "created")]
    _created: Option<IgnoredAny>,
    #[serde(rename = "usage")]
    _usage: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output<'a> {
    b64_json: &'a str,
    mime_type: &'a str,
    role: GatewayImageRole,
    order: u32,
    offset_x: i32,
    offset_y: i32,
    #[serde(rename = "revised_prompt")]
    _revised_prompt: Option<IgnoredAny>,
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
    use GatewayImageOperation::*;
    use GatewayImageRole::*;

    let envelope: Envelope =
        serde_json::from_slice(body).map_err(|_| malformed("invalid image result envelope"))?;
    if envelope.model != expected.model || envelope.image_operation != expected.operation {
        return Err(malformed("image result model or operation mismatch"));
    }
    let count = envelope.data.len();
    let complete = match expected.operation {
        Split => (3..=6).contains(&count),
        ExtractAndFill => count == 2,
        _ => count == 1,
    };
    if !complete {
        return Err(malformed("wrong number of image results"));
    }
    let mut budget = Budget::new(MAX_OUTPUT_BYTES);
    let mut images = Vec::with_capacity(count);
    for (index, item) in envelope.data.into_iter().enumerate() {
        let role = match (expected.operation, index) {
            (Split | ExtractAndFill, 0) => Background,
            (Split, _) => Foreground,
            (Extract | ExtractAndFill, _) => Object,
            _ => Edited,
        };
        if item.order != index as u32
            || item.role != role
            || (item.offset_x, item.offset_y) != (0, 0)
            || item.mime_type != "image/png"
            || item.b64_json.len() > MAX_PNG_BYTES.div_ceil(3) * 4
        {
            return Err(malformed("invalid image metadata, layer order or offset"));
        }
        let bytes = STANDARD
            .decode(item.b64_json)
            .map_err(|_| malformed("invalid image base64"))?;
        let raster = budget.normalize(&bytes, false).map_err(malformed)?;
        if !matches!(expected.operation, Edit | Reference) && raster.dimensions != expected.canvas {
            return Err(malformed("image canvas mismatch"));
        }
        if (matches!(role, Object | Foreground) && !raster.has_clear)
            || (role == Background && !raster.opaque)
        {
            return Err(malformed("invalid image transparency for layer role"));
        }
        if expected.digests.contains(&raster.digest) {
            return Err(malformed(
                "image result echoes an input or duplicates a layer",
            ));
        }
        expected.digests.push(raster.digest);
        images.push(GatewayImageOutput {
            png: raster.png,
            width: raster.dimensions.0,
            height: raster.dimensions.1,
            role,
            order: item.order,
        });
    }
    Ok(GatewayImageResponse {
        model: envelope.model.to_owned(),
        request_id,
        images,
    })
}
