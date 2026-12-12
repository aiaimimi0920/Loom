//! Build the Gateway's images[] JSON schema only from bounded, re-encoded PNGs.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;

use super::{
    png::Budget, GatewayImageOperation, GatewayImageRequest, MAX_INPUT_BYTES, MAX_REFERENCES,
};
use crate::{GatewayError::InvalidImageRequest, GatewayResult};

pub(super) struct Expected {
    pub model: String,
    pub operation: GatewayImageOperation,
    pub canvas: (u32, u32),
    pub digests: Vec<[u8; 32]>,
}

#[derive(Serialize)]
struct Upload {
    mime_type: &'static str,
    base64: String,
}

impl Upload {
    fn png(png: &[u8]) -> Self {
        Self {
            mime_type: "image/png",
            base64: STANDARD.encode(png),
        }
    }
}

#[derive(Serialize)]
struct Payload<'a> {
    model: &'a str,
    prompt: &'a str,
    image_operation: GatewayImageOperation,
    response_format: &'static str,
    images: Vec<Upload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask: Option<Upload>,
}

pub(super) fn prepare(request: GatewayImageRequest) -> GatewayResult<(Vec<u8>, Expected)> {
    use GatewayImageOperation::*;

    let GatewayImageRequest {
        model,
        operation,
        prompt,
        image,
        references,
        mask,
    } = request;
    if model.is_empty()
        || model.len() > 256
        || model.trim() != model
        || model.chars().any(char::is_control)
        || prompt.trim().is_empty()
        || prompt.len() > 4096
        || prompt.contains('\0')
    {
        return Err(InvalidImageRequest("invalid image model or prompt"));
    }
    let valid_refs = match operation {
        Reference => !references.is_empty(),
        MaskedEdit => true,
        _ => references.is_empty(),
    };
    if !valid_refs
        || references.len() > MAX_REFERENCES
        || mask.is_some() != (operation == MaskedEdit)
    {
        return Err(InvalidImageRequest(
            "operation does not match the supplied images",
        ));
    }
    let mut budget = Budget::new(MAX_INPUT_BYTES);
    let mut images = Vec::with_capacity(1 + references.len());
    let mut digests = Vec::with_capacity(1 + references.len());
    let mut canvas = None;
    for data in std::iter::once(image).chain(references) {
        let raster = budget
            .normalize(&data, false)
            .map_err(InvalidImageRequest)?;
        canvas.get_or_insert(raster.dimensions);
        digests.push(raster.digest);
        images.push(Upload::png(&raster.png));
    }
    let canvas = canvas.expect("the first upload is always the main image");
    let mask = if let Some(data) = mask {
        let raster = budget.normalize(&data, true).map_err(InvalidImageRequest)?;
        if raster.dimensions != canvas {
            return Err(InvalidImageRequest("mask must match the main canvas"));
        }
        Some(Upload::png(&raster.png))
    } else {
        None
    };
    let payload = serde_json::to_vec(&Payload {
        model: &model,
        prompt: &prompt,
        image_operation: operation,
        response_format: "b64_json",
        images,
        mask,
    })?;
    Ok((
        payload,
        Expected {
            model,
            operation,
            canvas,
            digests,
        },
    ))
}
