//! OpenAI multipart transport. No user-controlled text is interpolated into part headers.

use sha2::{Digest, Sha256};

use super::{png::Budget, GatewayImageRequest, MAX_INPUT_BYTES, MAX_REFERENCES};
use crate::{GatewayError::InvalidImageRequest, GatewayResult};

pub(super) struct Expected {
    pub model: String,
    pub transparent_background: bool,
    pub digests: Vec<[u8; 32]>,
}

struct Part {
    name: &'static str,
    filename: Option<String>,
    data: Vec<u8>,
}

impl Part {
    fn text(name: &'static str, text: String) -> Self {
        Self {
            name,
            filename: None,
            data: text.into_bytes(),
        }
    }

    fn png(name: &'static str, filename: String, data: Vec<u8>) -> Self {
        Self {
            name,
            filename: Some(filename),
            data,
        }
    }
}

fn multipart(parts: Vec<Part>, digests: &[[u8; 32]]) -> GatewayResult<(Vec<u8>, String)> {
    let mut seed = Sha256::new();
    for part in parts.iter().filter(|part| part.filename.is_none()) {
        seed.update(&part.data);
    }
    for digest in digests {
        seed.update(digest);
    }
    // Hashing alone is not a proof of absence. Check all bodies, fail closed on collision.
    let boundary = (0u8..4)
        .map(|n| format!("{:x}", seed.clone().chain_update([n]).finalize()))
        .find(|token| {
            !parts.iter().any(|part| {
                part.data
                    .windows(token.len())
                    .any(|window| window == token.as_bytes())
            })
        })
        .ok_or(InvalidImageRequest("multipart boundary collision"))?;
    let size = parts.iter().map(|p| p.data.len()).sum::<usize>();
    let mut bytes = Vec::with_capacity(size + parts.len() * 256 + 80);
    for part in parts {
        let name = part.name;
        bytes.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes(),
        );
        if let Some(filename) = part.filename {
            bytes.extend_from_slice(
                format!("; filename=\"{filename}\"\r\nContent-Type: image/png").as_bytes(),
            );
        }
        bytes.extend_from_slice(b"\r\n\r\n");
        bytes.extend_from_slice(&part.data);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((bytes, format!("multipart/form-data; boundary={boundary}")))
}

pub(super) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 256
        && model.trim() == model
        && !model.chars().any(char::is_control)
}

impl GatewayImageRequest {
    /// Also used at daemon admission, before a job can consume an inventory request.
    pub fn valid_controls(&self) -> bool {
        matches!(
            self.background.as_deref(),
            None | Some("transparent" | "opaque")
        ) && matches!(self.image_size.as_deref(), None | Some("1K" | "2K" | "4K"))
            && matches!(
                self.aspect_ratio.as_deref(),
                None | Some(
                    "1:1"
                        | "1:4"
                        | "1:8"
                        | "2:3"
                        | "3:2"
                        | "3:4"
                        | "4:1"
                        | "4:3"
                        | "4:5"
                        | "5:4"
                        | "8:1"
                        | "9:16"
                        | "16:9"
                        | "21:9"
                )
            )
    }
}

pub(super) fn prepare(request: GatewayImageRequest) -> GatewayResult<(Vec<u8>, String, Expected)> {
    if !request.valid_controls() || request.references.len() > MAX_REFERENCES {
        return Err(InvalidImageRequest(
            "invalid image controls or reference count",
        ));
    }
    let GatewayImageRequest {
        model,
        background,
        image_size,
        aspect_ratio,
        prompt,
        image,
        references,
        mask,
    } = request;
    if !valid_model(&model)
        || prompt.trim().is_empty()
        || prompt.len() > 4096
        || prompt.contains('\0')
    {
        return Err(InvalidImageRequest("invalid image model or prompt"));
    }
    let transparent_background = background.as_deref() == Some("transparent");
    let mut budget = Budget::new(MAX_INPUT_BYTES);
    let mut parts = vec![
        Part::text("model", model.clone()),
        Part::text("prompt", prompt),
    ];
    if !model.starts_with("gpt-image") {
        parts.push(Part::text("response_format", "b64_json".into()));
    }
    for (name, value) in [
        ("background", background),
        ("image_size", image_size),
        ("aspect_ratio", aspect_ratio),
    ] {
        if let Some(value) = value {
            parts.push(Part::text(name, value));
        }
    }
    let mut digests = Vec::with_capacity(1 + references.len());
    let mut canvas = None;
    for (index, data) in std::iter::once(image).chain(references).enumerate() {
        let raster = budget
            .normalize(&data, false)
            .map_err(InvalidImageRequest)?;
        canvas.get_or_insert(raster.dimensions);
        digests.push(raster.digest);
        parts.push(Part::png("image", format!("image-{index}.png"), raster.png));
    }
    let canvas = canvas.expect("the first upload is always the main image");
    if let Some(data) = mask {
        let raster = budget.normalize(&data, true).map_err(InvalidImageRequest)?;
        if raster.dimensions != canvas {
            return Err(InvalidImageRequest("mask must match the main canvas"));
        }
        digests.push(raster.digest);
        parts.push(Part::png("mask", "mask.png".into(), raster.png));
    }
    let (payload, content_type) = multipart(parts, &digests)?;
    Ok((
        payload,
        content_type,
        Expected {
            model,
            transparent_background,
            digests,
        },
    ))
}
